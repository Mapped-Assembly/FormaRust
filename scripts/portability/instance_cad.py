"""Publish one Workbench edit and explicitly remount a pair of MuJoCo machines."""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import subprocess
import xml.etree.ElementTree as ET
from copy import deepcopy
from pathlib import Path

from instance_motion import (
    SERVICE,
    Json,
    browser_trial,
    check,
    digest,
    encode,
    expect_rejection,
    files,
    fixture,
    native,
    policy,
    prepare_browser,
    write_package,
)
from playwright.sync_api import Page, sync_playwright


def prepare(page: Page, request: Json, error: str | None = None) -> Json:
    """Require identical native and offline Workbench outputs or specific refusals."""
    raw = encode(request)
    result = subprocess.run(
        [SERVICE, "prepare-instance-cad"],
        input=raw,
        capture_output=True,
        text=True,
        timeout=20,
        check=False,
    )
    web = page.evaluate(
        """raw => {
        try { return {value:JSON.parse(cad.prepare_instance_cad(raw))}; }
        catch(e) { return {error:String(e)}; }
    }""",
        raw,
    )
    if error:
        assert result.returncode and error in result.stderr, result.stderr
        assert error in web.get("error", ""), web.get("error")
        return {}
    assert result.returncode == 0, result.stderr
    value = json.loads(result.stdout)
    assert value == web["value"], [k for k in value if value[k] != web["value"][k]]
    return value


def pin(case: Json) -> None:
    """Commit the configuration digest to both readers."""
    sha = digest(encode(case["configuration.json"]))
    case["observation.json"]["identity"]["configuration_sha256"] = sha
    case["machine-package.json"]["adapter"]["configuration_sha256"] = sha


def bind(template: Json, scene: Json, parts: list[Json], epoch: str) -> Json:
    """Bind a stopped slide or lid pair using the scene's exact design versions."""
    case = deepcopy(template)
    config = case["configuration.json"]
    controls = config["instance_controls"]
    request = case["observation.json"]
    if scene.get("dependencies") or scene["id"] != controls["scene_id"]:
        raise ValueError("Expected the unbound authored workcell")
    guards = request["scene"]["dependencies"]
    for guard in guards:
        guard["runtime_owner"]["epoch"] = epoch
    request["scene"] = dict(deepcopy(scene), dependencies=guards)
    request["identity"].update(epoch=epoch, scene_revision=scene["revision"])
    controls.update(scene_revision=scene["revision"], run_id=epoch + "-run")
    request["scope"]["control"]["run_id"] = controls["run_id"]

    model = ET.fromstring(case["model.xml"])
    assets = ET.Element("asset")
    model.insert(0, assets)
    config["artifacts"] = []

    def add(path: str, data: bytes | str) -> Json:
        """Hash exactly the bytes delivered to both loaders."""
        case[path] = data
        raw = data.encode() if isinstance(data, str) else data
        artifact = {"path": path, "sha256": hashlib.sha256(raw).hexdigest()}
        config["artifacts"].append(artifact)
        return artifact

    meshes = {}
    for part in parts:
        ref = part["asset"]
        name, version = ref["id"], ref["filesystem_version"]
        folder = f"assets/{name}/v{version}"
        assert (
            ref in scene["assets"] and ref["manifest_path"] == folder + "/manifest.json"
        )
        source = add(folder + "/design.forma.json", part["design"])
        source["editable_for"] = {"asset_id": name, "asset_version": version}
        assert source["sha256"] == ref["source_digest"]
        mesh = add(folder + "/part.stl", bytes(part["stl"]))
        assert mesh["sha256"] == part["stl_sha256"]
        step = add(folder + "/part.step", part["step"])
        add(ref["manifest_path"], encode({"asset": ref, "files": [source, mesh, step]}))
        key = f"{name}_v{version}"
        meshes[name, version] = (key, source["sha256"])
        ET.SubElement(
            assets, "mesh", name=key, file=mesh["path"], scale=".001 .001 .001"
        )
    for instance in scene["instances"]:
        target = controls["instances"][instance["id"]]
        version = instance["asset_version"]
        mesh_id, sha = meshes[instance["asset_id"], version]
        assert target["asset_id"] == instance["asset_id"]
        target.update(asset_version=version, source_digest=sha)
        geom = model.find(f"./worldbody/body[@name='{target['body']}']/geom")
        assert geom is not None
        # Fixed density gives the initial plate 1 kg. MuJoCo derives new inertia from CAD.
        geom.attrib = {"type": "mesh", "mesh": mesh_id, "density": "1953.125"}
    add("model.xml", ET.tostring(model, encoding="unicode"))
    pin(case)
    return case


def inspect_mount(page: Page, case: Json, edit: Json | None = None) -> Json:
    """Measure compiled mesh spans and challenge publication during live ownership."""
    spans = page.evaluate(
        """async ([raw,edit]) => {
        const data = new Map(Object.entries(raw).map(([k,v]) => [k,
            typeof v === 'string' ? new TextEncoder().encode(v) : new Uint8Array(v)]));
        const request = JSON.parse(raw['observation.json']);
        const sim = await openRuntime(data,'machine-package.json',null,
            {module_or_path:core},undefined,undefined,{wasmBinary:engine});
        try {
            if(edit) {
                const before = JSON.stringify(sim.observe(request));
                let rejected = false;
                try { cad.prepare_instance_cad(JSON.stringify({...edit,scene:request.scene})); }
                catch(e) { rejected = String(e).includes('DEPENDENCY_BLOCKED'); }
                if(!rejected || JSON.stringify(sim.observe(request)) !== before)
                    throw Error('Live edit did not fail cleanly');
            }
            const {bodies,geoms,meshes} = sim.model;
            return Object.fromEntries(Object.entries(request.scope.bodies).map(([id,name]) => {
                const body = bodies.find(b => b.name === name);
                const geom = geoms.find(g => g.body === body.index);
                if(geom.type !== 7) throw Error('Expected a compiled mesh');
                const xyz = meshes[geom.mesh_id].positions;
                return [id,[0,1,2].map(i => {
                    const values = xyz.filter((_,j) => j%3 === i);
                    return Math.max(...values)-Math.min(...values);
                }).sort((a,b)=>a-b)];
            }));
        } finally { sim.dispose(); }
    }""",
        [files(case), edit],
    )
    scene = case["observation.json"]["scene"]
    for obj in scene["instances"]:
        ref = next(
            a
            for a in scene["assets"]
            if a["id"] == obj["asset_id"]
            and a["filesystem_version"] == obj["asset_version"]
        )
        for actual, expected in zip(
            spans[obj["id"]], sorted(ref["dimensions_xyz_m"]), strict=True
        ):
            assert abs(actual - 1000 * expected) < 1e-4, spans
    return spans


def operate(page: Page, case: Json, goal: int, old_epoch: str) -> Json:
    """Compare measured headless and offline motion including peer invariance."""
    commands = policy(case, goal)
    commands[2]["action"]["epoch"] = old_epoch
    trace = native(case, commands)
    assert trace[6]["result"]["recorded_observations"]
    local = check(case, trace, goal)
    web = check(case, browser_trial(page, case, commands), goal)
    assert local["receipt"] == web["receipt"]
    for key in ("measured", "body_motion", "time"):
        assert abs(local[key] - web[key]) < 1e-8
    return {"native": local, "browser": web}


def trial(
    page: Page,
    folder: Path,
    kind: str,
    names: tuple[str, str],
    selected: int,
    goal: int,
) -> Json:
    """Carry a single authored pair through compile, scoped edit, rebind and actuation."""
    name, peer = names[selected], names[1 - selected]
    template = fixture(kind, names, selected)
    design = {
        "version": 1,
        "motion": "inspection",
        "nodes": [
            {
                "id": 1,
                "pose": {},
                "feature": {
                    "kind": "rectangle",
                    "x": 0,
                    "y": 0,
                    "width": 160,
                    "height": 80,
                },
            },
            {
                "id": 2,
                "pose": {"z": -20},
                "feature": {"kind": "extrude", "profile": 1, "height": 40},
            },
        ],
    }
    first = prepare(page, {"op": "compile", "asset_id": kind, "design": encode(design)})
    authored = dict(
        deepcopy(template["observation.json"]["scene"]),
        dependencies=[],
        assets=[first["asset"]],
    )
    for instance in authored["instances"]:
        instance.update(parent_id=None, cloud_version_id=None)
    epoch = f"{name}-original"
    original = bind(template, authored, [first], epoch)
    node = json.loads(first["design"])["nodes"][0]
    if kind == "slide":
        node["feature"]["width"] = 190
    else:
        node["feature"]["height"] = 120
    edit = {
        "op": "replace",
        "scene": authored,
        "expected_revision": authored["revision"],
        "instance_id": name,
        "base": {"asset_id": kind, "version": 1},
        "design": first["design"],
        "node": node,
    }
    before = inspect_mount(page, original, edit)
    prepare(
        page,
        dict(edit, scene=original["observation.json"]["scene"]),
        "DEPENDENCY_BLOCKED",
    )
    baseline = operate(page, original, goal, "expired")
    # Both runtime owners have terminated. Only publish to the retained authored scene.
    prepare(page, dict(edit, expected_revision=3), "REVISION_CONFLICT")
    prepare(page, dict(edit, design=first["design"] + " "), "CAD source does not match")
    shifted = json.loads(first["design"])["nodes"][1]
    shifted["pose"]["x"] = 10
    prepare(page, dict(edit, node=shifted), "centred on its joint")
    second = prepare(page, edit)
    scene = second["scene"]
    assert scene["revision"] == authored["revision"] + 1
    assert scene["assets"] == [first["asset"], second["asset"]]
    expected_volume = node["feature"]["width"] * node["feature"]["height"] * 40
    assert abs(first["volume_mm3"] - 512000) < 1e-6
    assert abs(second["volume_mm3"] - expected_volume) < 1e-6
    for key in ("source_digest", "dimensions_xyz_m"):
        assert first["asset"][key] != second["asset"][key]
    assert (
        first["stl_sha256"] != second["stl_sha256"] and first["step"] != second["step"]
    )
    expected = deepcopy(authored["instances"])
    expected[selected]["asset_version"] = 2
    assert scene["instances"] == expected, scene["instances"]

    # Branch the peer from its original pin while the selected instance owns v2.
    other = deepcopy(node)
    other["feature"]["width"] = 175
    branch = dict(
        edit, scene=scene, expected_revision=scene["revision"], instance_id=peer, node=other
    )
    third = prepare(page, branch)
    assert third["asset"]["filesystem_version"] == 3
    assert third["asset"]["manifest_path"] == f"assets/{kind}/v3/manifest.json"
    assert third["scene"]["assets"] == [*scene["assets"], third["asset"]]
    expected[1 - selected]["asset_version"] = 3
    assert third["scene"]["instances"] == expected

    rebound = bind(template, scene, [first, second], f"{name}-rebound")
    old = original["configuration.json"]["instance_controls"]["instances"]
    new = rebound["configuration.json"]["instance_controls"]["instances"]
    assert old[peer] == new[peer]
    stale = deepcopy(rebound)
    stale["configuration.json"]["instance_controls"]["instances"][name] = old[name]
    pin(stale)
    expect_rejection(page, stale, "asset pin changed")
    corrupt = deepcopy(rebound)
    corrupt[f"assets/{kind}/v2/part.stl"] += b"!"
    expect_rejection(page, corrupt, "Invalid artifact path or content hash")
    after = inspect_mount(page, rebound)
    assert before[name] == before[peer] == after[peer] and after[name] != before[name]
    result = operate(page, rebound, goal, epoch)
    for host, observation in result.items():
        control = baseline[host]
        assert (
            observation["final"]["objects"][peer] == control["initial"]["objects"][peer]
        )
        assert (
            observation["time"] != control["time"]
            or abs(observation["measured"] - control["measured"]) > 1e-6
        )
        target = observation["receipt"]["target"]
        assert target["epoch"] == rebound["observation.json"]["identity"]["epoch"]
        assert target["scene_revision"] == scene["revision"]
        assert (
            target["asset_version"] == 2
            and target["source_digest"] == second["asset"]["source_digest"]
        )
    write_package(folder / name, rebound)
    (folder / f"{name}-edit.json").write_text(encode(edit), encoding="utf-8")
    return {
        "kind": kind,
        "selected": name,
        "peer": peer,
        "goal": goal,
        "before_mm": before,
        "after_mm": after,
        "baseline": baseline,
        "rebound": result,
    }


def main() -> None:
    """Run both selections for two unrelated machine declarations."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    folder = parser.parse_args().output
    with sync_playwright() as playwright:
        browser = playwright.chromium.launch(executable_path=os.getenv("CHROME_PATH"))
        page = browser.new_page(service_workers="block")
        prepare_browser(page)
        page.evaluate("""async () => {
            window.cad = await import('/pkg/forma_wasm.js');
            await cad.default({module_or_path:core});
        }""")
        results = []
        for kind, names, goal in [
            ("slide", ("west", "east"), 80),
            ("hinge", ("lid-17", "lid-42"), 45),
        ]:
            for selected in (1, 0):
                report = trial(page, folder, kind, names, selected, goal)
                results.append(report)
                print(
                    report["selected"],
                    report["after_mm"],
                    report["rebound"]["native"]["measured"],
                )
        (folder / "report.json").write_text(
            encode({"chromium": browser.version, "trials": results}), encoding="utf-8"
        )
        browser.close()


if __name__ == "__main__":
    main()
