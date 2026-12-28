"""Compare a scoped deterministic policy on native and offline browser MuJoCo."""
from __future__ import annotations

import hashlib
import json
import math
import os
import subprocess
from copy import deepcopy
from pathlib import Path
from tempfile import TemporaryDirectory
from typing import Any

from playwright.sync_api import Error as BrowserError, Page, Route, sync_playwright

ROOT = Path(__file__).resolve().parents[2]
BROWSER = ROOT / "bindings/browser"
SERVICE = Path(os.getenv("FORMA_NATIVE_BIN", ROOT / "target/debug/forma-service")).resolve()
Json = dict[str, Any]


def encode(value: Any) -> str:
    """Match the compact sorted configuration read by the Rust adapter."""
    return json.dumps(value, sort_keys=True, separators=(",", ":"))


def digest(raw: str) -> str:
    """Compute a content pin for fixture bytes."""
    return hashlib.sha256(raw.encode()).hexdigest()


def fixture(kind: str, names: tuple[str, str], selected: int) -> Json:
    """Build a single physical world with independent servos on two identical copies."""
    linear = kind in ("slide", "xy")
    unit, maximum = ("mm", 200) if linear else ("degree", 90)
    joint_type = "slide" if linear else "hinge"
    axis, limit = ("1 0 0", "0.2") if linear else ("0 0 1", "90")
    gains = 'kp="1000" kv="40"' if linear else 'kp="4" kv="0.2"'
    epoch = f"boot-{kind}-{selected}"
    identity = dict(world_id="workshop", run_id=epoch + "-run")
    pin = dict(asset_id=kind, asset_version=1, source_digest=digest(kind))
    bodies, servos, axes, instances, dependencies, actions = [], [], [], [], [], []
    targets, bindings, visible = {}, {}, {}
    for index, name in enumerate(names):
        x = (index * 2 - 1) * (1 if linear else 2)
        body, key, motor, action = (f"{role}-{name}" for role in ("link", "axis", "servo", "drive"))
        visible[name] = body
        bodies.append(f'<body name="{body}" pos="{x} 0 0"><joint name="{key}" type="{joint_type}" '
                      f'axis="{axis}" range="0 {limit}"/><geom type="box" size=".08 .04 .02" mass="1"/></body>')
        servos.append(f'<position name="{motor}" joint="{key}" {gains}/>')
        axes.append(dict(axis_id=key, label=name, unit=unit, minimum=0, maximum=maximum, neutral=0, max_rate=100))
        bindings[key] = dict(joint=key, actuator=motor, control="position")
        targets[name] = dict(**pin, body=body, axis=key, action=action)
        instances.append(dict(id=name, name=name, asset_id=kind, asset_version=1, visible=True,
                              transform=dict(translation_m=[x, 0, 0], rotation_xyz_deg=[0, 0, 0])))
        dependencies.append(dict(id="guard-" + name, entity_id=name, instance_id=name, kind="runtime",
                                 runtime_owner=dict(machine_id=name, epoch=epoch)))
        actions.append(dict(action_id=action, handler="move", parameters=dict(position=dict(minimum=0, maximum=maximum)),
                            parameter_axes=dict(position=key), targets={}, rates={key: 100}, tool_parameters=[],
                            completion=dict(source="simulated", positions=True, tolerance=0.1,
                                            conditions=[], dwell_s=0.1, timeout_s=3)))
        if kind == "xy":
            child, y, servo = "stage-" + name, "y-" + name, "y-servo-" + name
            bodies[-1] = (bodies[-1].removesuffix("</body>") +
                          f'<body name="{child}" pos="0 0 .04"><joint name="{y}" type="slide" '
                          'axis="0 1 0" range="0 .12"/><geom type="box" size=".04 .02 .01" '
                          'mass=".5"/></body></body>')
            servos.append(f'<position name="{servo}" joint="{y}" {gains}/>')
            axes.append(dict(axes[-1], axis_id=y, label=child, maximum=120))
            bindings[y] = dict(joint=y, actuator=servo, control="position")
            targets[name]["additional_axes"] = {y: child}
            actions[-1]["parameters"]["vertical"] = dict(minimum=0, maximum=120)
            actions[-1]["parameter_axes"]["vertical"] = y
            actions[-1]["rates"][y] = 100
    xml = ('<mujoco><option timestep="0.002"/><worldbody>' + "".join(bodies)
           + '</worldbody><actuator>' + "".join(servos) + '</actuator></mujoco>')
    scene = dict(schema_version="0.3.0", id=kind + "-cell", revision=4, room_width_depth_height_m=[8, 6, 3],
                 coordinates=dict(units="m", up_axis="Y", handedness="right"), instances=instances,
                 dependencies=dependencies, regions=[], assets=[
                     dict(id=kind, filesystem_version=1, manifest_path=f"assets/{kind}/v1/manifest.json",
                          source_digest=pin["source_digest"], dimensions_xyz_m=[0.16, 0.04, 0.08])])
    definition = dict(machine_id=scene["id"], axes=axes)
    controls = dict(**identity, scene_id=scene["id"], scene_revision=scene["revision"], instances=targets)
    config = dict(format="forma.mujoco-joints", version=1, definition=definition, model="model.xml",
                  artifacts=[dict(path="model.xml", sha256=digest(xml))], bindings=bindings,
                  interactive_actions=[a["action_id"] for a in actions], instance_controls=controls)
    sha = digest(encode(config))
    package = dict(format="forma.machine-package", version=1, definition=definition, actions=actions,
                   adapter=dict(configuration_sha256=sha))
    name = names[selected]
    observation = dict(scene=scene, identity=dict(epoch=epoch, runtime_revision=0, scene_revision=4,
                       configuration_sha256=sha), scope=dict(control=dict(**identity, instance_id=name),
                       bodies=visible, axes=[targets[name]["axis"]], geoms=[]),
                       frame=dict(model_frame="model", scene_frame="scene", translation_m=[0, 0, 0],
                                  rotation=[[1, 0, 0], [0, 0, 1], [0, -1, 0]]))
    if kind == "xy":
        observation["scope"]["axes"].append("y-" + name)
    return {"model.xml": xml, "configuration.json": config, "machine-package.json": package,
            "observation.json": observation}


def files(case: Json) -> Json:
    """Encode the very same package bytes for each host."""
    return {name: list(value) if isinstance(value, bytes) else value if isinstance(value, str) else encode(value)
            for name, value in case.items()}


def write_package(folder: Path, case: Json) -> None:
    """Write the pinned model and any nested binary CAD files."""
    for name, data in files(case).items():
        path = folder / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(bytes(data) if isinstance(data, list) else data.encode())


def native(case: Json, commands: list[Json]) -> list[Json]:
    """Run one persistent interactive native session for all commands."""
    with TemporaryDirectory() as tmp:
        write_package(Path(tmp), case)
        result = subprocess.run([str(SERVICE), "interactive", "./machine-package.json", "observation.json"],
                                cwd=tmp, input="".join(encode(c) + "\n" for c in commands),
                                text=True, capture_output=True, timeout=30)
        if result.returncode:
            raise RuntimeError(result.stderr)
        ready, *trace = map(json.loads, result.stdout.splitlines())
        assert ready["ready"] and ready["engine_version"] == "4.1.0"
        return trace


def policy(case: Json, goal: int) -> list[Json]:
    """Send adversarial commands, then one scoped motion and its exact retry."""
    request = case["observation.json"]
    selected = request["scope"]["control"]["instance_id"]
    targets = case["configuration.json"]["instance_controls"]["instances"]
    peer = next(k for k in targets if k != selected)
    move = dict(request_id="stroke", epoch=request["identity"]["epoch"], expected_revision=0,
                action_id=targets[selected]["action"], parameters=dict(position=goal))
    bad = [dict(move, action_id=targets[peer]["action"]), dict(move, epoch="expired"),
           dict(move, expected_revision=2), dict(move, parameters=dict(position=999))]
    observe = dict(op="observe")
    return [observe, *[dict(op="dispatch", action=a) for a in bad], observe,
            dict(op="dispatch", action=move, record_observations=True), observe,
            dict(op="dispatch", action=move), observe, dict(op="cancel"),
            dict(op="dispatch", action=dict(move, request_id="after-cancel", expected_revision=2))]


def check(case: Json, trace: list[Json], goal: int) -> Json:
    """Require measured motion, invariant peer pose, and unchanged state after retries."""
    request = case["observation.json"]
    selection = request["scope"]["control"]
    name = selection["instance_id"]
    peer = next(k for k in request["scope"]["bodies"] if k != name)
    axis = request["scope"]["axes"][0]
    assert [item["ok"] for item in trace] == [True, False, False, False, False, True,
                                              True, True, True, True, True, False], trace
    before, after = (trace[i]["result"]["observation"] for i in (0, 7))
    assert before == trace[5]["result"]["observation"] and after == trace[9]["result"]["observation"]
    receipt = trace[6]["result"]["receipt"]
    assert trace[10]["result"]["status"] == "cancelled"
    assert receipt == trace[8]["result"]["receipt"] and receipt["status"] == "completed"
    assert all(receipt["target"][k] == v for k, v in selection.items())
    assert receipt["target"]["axis"] == axis and list(after["axes"]) == [axis]
    for frame in [after, *trace[6]["result"].get("recorded_observations", [])]:
        assert frame["objects"][peer] == before["objects"][peer]
    measured = after["axes"][axis]["position"]
    assert abs(measured - goal) < 0.1 and before["axes"][axis]["position"] == 0
    start, end = (s["objects"][name] for s in (before, after))
    if after["axes"][axis]["unit"] == "mm":
        actual = 1000 * (end["body_origin_scene_m"][0] - start["body_origin_scene_m"][0])
    else:
        dot = sum(a*b for a, b in zip(start["rotation_scene_xyzw"], end["rotation_scene_xyzw"]))
        actual = math.degrees(2 * math.acos(min(1.0, abs(dot))))
    assert abs(actual - goal) < 0.1, actual
    return dict(receipt=receipt, measured=measured, body_motion=actual, peer=peer, time=after["time_s"],
                initial=before, final=after, rejected=[item["error"] for item in trace if not item["ok"]])


def prepare_browser(page: Page) -> None:
    """Load local JS and WASM bytes, disconnect, then construct each MuJoCo runtime."""
    origin = "https://fixture.invalid/"
    html = '<script type="importmap">{"imports":{"@mujoco/mujoco":"/mujoco.js"}}</script>'
    mj = BROWSER / "node_modules/@mujoco/mujoco"
    sources = {name: BROWSER / name for name in (
        "index.js", "integration-state.js", "pkg/forma_wasm.js", "pkg/forma_wasm_bg.wasm")}
    sources.update({name: mj / name for name in ("mujoco.js", "mujoco.wasm")})

    def serve(route: Route) -> None:
        """Restrict bootstrap to known local modules."""
        url = route.request.url
        if url == origin:
            route.fulfill(body=html, content_type="text/html")
        elif url.startswith(origin) and url[len(origin):] in sources:
            route.fulfill(path=sources[url[len(origin):]],
                          content_type="application/wasm" if url.endswith(".wasm") else "text/javascript")
        else:
            route.abort()

    page.route("**/*", serve)
    page.goto(origin)
    page.evaluate("""async () => {
        window.openRuntime = (await import('/index.js')).openRuntime;
        window.core = await (await fetch('/pkg/forma_wasm_bg.wasm')).arrayBuffer();
        window.engine = new Uint8Array(await (await fetch('/mujoco.wasm')).arrayBuffer());
    }""")
    page.unroute("**/*", serve)
    page.context.set_offline(True)
    assert not page.evaluate("navigator.onLine")


def browser_trial(page: Page, case: Json, commands: list[Json]) -> list[Json]:
    """Use only the interactive binding and the original immutable observation scope."""
    return page.evaluate("""async ([raw, commands]) => {
        const files = new Map(Object.entries(raw).map(([k,v]) =>
            [k, typeof v === "string" ? new TextEncoder().encode(v) : new Uint8Array(v)]));
        const request = JSON.parse(raw['observation.json']);
        const sim = await openRuntime(files, 'machine-package.json', null,
            {module_or_path: core}, undefined, undefined, {wasmBinary:engine});
        try {
            if (sim.engineVersion !== '4.1.0') throw Error('Wrong MuJoCo version');
            const other = structuredClone(request);
            other.scope.axes = [];
            let refused = false;
            try { sim.observe(other); } catch(e) { refused = String(e).includes('bound observation scope'); }
            if (!refused) throw Error('Changed observation scope');
            return commands.map(c => {
                try {
                    if (c.op === 'host_capabilities') return {ok:true,result:sim.hostCapabilities()};
                    if (c.op === 'negotiate') return {ok:true,result:sim.negotiate(c.probe)};
                    if (c.op === 'observe') return {ok:true,result:{observation:sim.observe(request)}};
                    if (c.op === 'cancel') { sim.cancel(); return {ok:true,result:{status:sim.snapshot().status}}; }
                    return {ok:true,result:{receipt:sim.dispatch(c.action)}};
                } catch(e) { return {ok:false,error:String(e)}; }
            });
        } finally { sim.dispose(); }
    }""", [files(case), commands])


def rejected_bindings(page: Page) -> list[str]:
    """Reject invalid sessions on both hosts before any action can be issued."""
    base = fixture("slide", ("west", "east"), 1)
    cases = [
        (("scope", "control", "world_id"), "wrong", "Wrong world"),
        (("scope", "control", "run_id"), "other", "Wrong world"),
        (("scope", "control", "instance_id"), "unknown", "Unknown control instance"),
        (("scope", "control"), None, "supplied together"),
        (("scope", "axes"), ["axis-west"], "single position axis"),
        (("identity", "epoch"), "stale", "runtime owner"),
        (("scene", "assets", 0, "source_digest"), "stale", "asset pin changed"),
        (("scene", "instances", 1, "transform", "translation_m"), [2, 0, 0], "authored origin"),
        (("scene", "revision"), 5, "Wrong world"),
    ]
    checked = []
    for path, value, error in cases:
        case = deepcopy(base)
        request = case["observation.json"]
        parent = request
        for key in path[:-1]:
            parent = parent[key]
        parent[path[-1]] = value
        request["identity"]["scene_revision"] = request["scene"]["revision"]
        expect_rejection(page, case, error)
        checked.append(".".join(map(str, path)))

    # Re-pin the modified file so this must fail at the compiled joint/body check.
    case = deepcopy(base)
    config = case["configuration.json"]
    config["instance_controls"]["instances"]["east"]["body"] = "link-west"
    sha = digest(encode(config))
    case["observation.json"]["identity"]["configuration_sha256"] = sha
    case["machine-package.json"]["adapter"]["configuration_sha256"] = sha
    expect_rejection(page, case, "another MuJoCo body")
    checked.append("joint_body")
    case = deepcopy(base)
    case["machine-package.json"]["actions"][1]["parameter_axes"]["position"] = "axis-west"
    case["machine-package.json"]["actions"][1]["rates"] = {"axis-west": 100}
    expect_rejection(page, case, "unauthorized interactive capability")
    case = fixture("xy", ("west", "east"), 1)
    config = case["configuration.json"]
    instances = config["instance_controls"]["instances"]
    instances["east"]["additional_axes"], instances["west"]["additional_axes"] = (
        instances["west"]["additional_axes"], instances["east"]["additional_axes"])
    sha = digest(encode(config))
    case["observation.json"]["identity"]["configuration_sha256"] = sha
    case["machine-package.json"]["adapter"]["configuration_sha256"] = sha
    expect_rejection(page, case, "outside instance subtree")
    return checked + ["cross_axis_action", "cross_subtree"]


def expect_rejection(page: Page, case: Json, error: str) -> None:
    """Check the rejection reason so unrelated load failures cannot count as success."""
    for host in (lambda: native(case, []), lambda: browser_trial(page, case, [])):
        try:
            host()
        except (RuntimeError, BrowserError) as exc:
            if error not in str(exc):
                raise
        else:
            raise AssertionError(f"Accepted invalid binding, expected {error}")


def main() -> None:
    """Check both selections for two unrelated declarations against the native control."""
    results = []
    with sync_playwright() as playwright:
        browser = playwright.chromium.launch(executable_path=os.getenv("CHROME_PATH"))
        page = browser.new_page(service_workers="block")
        prepare_browser(page)
        for kind, names, goal in [("slide", ("west", "east"), 80), ("hinge", ("lid-17", "lid-42"), 45)]:
            for selected in (1, 0):
                case = fixture(kind, names, selected)
                commands = policy(case, goal)
                local = check(case, native(case, commands), goal)
                web = check(case, browser_trial(page, case, commands), goal)
                assert local["receipt"] == web["receipt"]
                for key in ("measured", "body_motion", "time"):
                    assert abs(local[key] - web[key]) < 1e-8
                results.append(dict(package=case, commands=commands, native=local, browser=web))
        case = fixture("xy", ("west", "east"), 1)
        observe = {"op": "observe"}
        discover = {"op": "host_capabilities"}
        probe = {"schema_id": "forma.capability-request/1", "operation": "runtime.dispatch",
                 "expected_epoch": "boot-xy-1", "expected_revision": 0}
        probes = [
            observe, discover, {"op": "negotiate", "probe": {**probe, "expected_epoch": "old"}},
            observe, discover, {"op": "negotiate", "probe": {**probe, "expected_revision": 1}},
            observe, discover, {"op": "negotiate", "probe": probe},
        ]
        sessions = [native(case, probes), browser_trial(page, case, probes)]
        for trace in sessions:
            assert all(row["ok"] for row in trace)
            assert trace[0]["result"]["observation"] == trace[3]["result"]["observation"] == trace[6]["result"]["observation"]
            assert trace[1] == trace[4] == trace[7]
            assert trace[1]["result"]["runtime"]["epoch"] == probe["expected_epoch"]
            assert trace[1]["result"]["runtime"]["actions"]
            for index, code in [(2, "STALE_EPOCH"), (5, "REVISION_CONFLICT")]:
                result = trace[index]["result"]
                assert not result["ok"] and result["error"]["code"] == code
                assert result["error"]["path"] and result["error"]["details"]["epoch"] == probe["expected_epoch"]
            assert trace[8]["result"]["ok"]
        commands = [dict(op="dispatch", action=dict(request_id="xy", epoch="boot-xy-1",
                    expected_revision=0, action_id="drive-east", parameters=dict(position=60, vertical=35))), dict(op="observe")]
        for trace in (native(case, commands), browser_trial(page, case, commands)):
            receipt = trace[0]["result"]["receipt"]
            assert receipt["status"] == "completed"
            axes = trace[1]["result"]["observation"]["axes"]
            assert set(axes) == {"axis-east", "y-east"}
            assert abs(axes["axis-east"]["position"] - 60) < .1
            assert abs(axes["y-east"]["position"] - 35) < .1
        print(encode(dict(chromium=browser.version, results=results, negotiation=sessions, rejected=rejected_bindings(page))))
        browser.close()


if __name__ == "__main__":
    main()
