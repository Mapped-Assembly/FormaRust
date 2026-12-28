"""Generate paired P8 tasks and score native observations independently."""

from __future__ import annotations

import hashlib
import json
import math
import random
import runpy
import subprocess
import sys
import xml.etree.ElementTree as ET
from pathlib import Path
from typing import Any

Json = dict[str, Any]
HERE = Path(__file__).resolve().parent
EVAL = runpy.run_path(str(HERE / "evaluate-embodied-session.py"))
FAMILIES = ("selection", "counterweight", "assembly", "handoff")


def save(path: Path, data: Any) -> None:
    """Write finite JSON with stable formatting."""
    path.write_bytes((json.dumps(data, indent=2, allow_nan=False) + "\n").encode("utf-8"))


def digest(data: bytes) -> str:
    """Bind an input to its exact bytes."""
    return hashlib.sha256(data).hexdigest()


def prepare(root: Path, seed: int, family: str) -> Json:
    """Author a pinned gantry package, public instructions and private rubric."""
    if family not in (*FAMILIES, "team_stack"):
        raise ValueError(family)
    fixture = root / "fixture"
    subprocess.run([sys.executable, str(HERE / "prepare-gantry-manipulation.py"), str(fixture)], check=True)
    config, package, request = [
        json.loads((fixture / f"{n}.json").read_text())
        for n in ("configuration", "machine-package", "observation")
    ]
    xml = ET.parse(fixture / "model.xml")
    world = xml.find("worldbody")
    assert world is not None
    for name in ("payload", "destination"):
        body = world.find(f"body[@name='{name}']")
        assert body is not None
        world.remove(body)
    rng = random.Random(seed)
    ids = [f"part-{i:04x}" for i in rng.sample(range(65536), 2)]
    colors = ["orange", "blue"]
    labels = dict(zip(ids, colors))
    heavy = ids[seed % 2]
    load = family == "counterweight"
    stack = family in ("assembly", "team_stack")
    team = family in ("handoff", "team_stack")
    first = heavy if load else ids[(seed // 2) % 2]
    other = next(i for i in ids if i != first)
    x = rng.randint(135, 185)
    sources = [(x, rng.randint(72, 120)), (x, rng.randint(-120, -72))]
    rng.shuffle(sources)
    goal_x = rng.randint(260, 300)
    goal_y = rng.randint(-45, 45)
    scene, scope = request["scene"], request["scope"]
    scope["geoms"] = ["floor", "pad_a", "pad_b"]
    scope["bodies"] = {k: v for k, v in scope["bodies"].items() if k.endswith("jaw")}
    scene["assets"] = [a for a in scene["assets"] if a["id"].endswith("jaw-asset")]
    scene["instances"] = [a for a in scene["instances"] if a["id"].endswith("jaw")]

    def add(key: str, name: str, xy: tuple[int, int], rgba: str, mass: int = 0) -> None:
        """Keep native bodies, scoped geometry and semantic metadata aligned."""
        plate = load and key == "target"
        z = 15 if mass else (2 if plate else 0.5)
        p = [xy[0] / 1000, xy[1] / 1000, z / 1000]
        body = ET.SubElement(world, "body", name=key, pos=" ".join(map(str, p)))
        if mass:
            ET.SubElement(body, "freejoint", name=key + "_joint")
        geom = key + "_geom"
        attrs = (
            {"type": "box", "size": ".015 .015 .015", "mass": str(mass / 1000)}
            if mass
            else (
                {"type": "box", "size": ".035 .035 .002"}
                if plate
                else {"type": "cylinder", "size": ".035 .0005", "contype": "0", "conaffinity": "0"}
            )
        )
        ET.SubElement(body, "geom", name=geom, rgba=rgba, **attrs)
        scope["geoms"].append(geom)
        scope["bodies"][key] = key
        scene["assets"].append(
            {
                "id": key + "-asset",
                "project_revision": None,
                "source_digest": digest(ET.tostring(body)),
                "dimensions_xyz_m": [0.03] * 3 if mass else [0.07, 0.07, 2 * z / 1000],
            }
        )
        scene["instances"].append(
            {
                "id": key,
                "name": name,
                "asset_id": key + "-asset",
                "cloud_version_id": None,
                "parent_id": None,
                "visible": True,
                "transform": {"translation_m": [p[0], p[2], -p[1]], "rotation_xyz_deg": [0, 0, 0]},
            }
        )

    for key, xy, rgba in zip(ids, sources, ("1 .35 .08 1", ".2 .4 .9 1")):
        mass = 50 if load and key == heavy else 25
        add(key, f"{labels[key]} {mass} g block", xy, rgba, mass)
    add("target", "green load plate" if load else "green destination", (goal_x, goal_y), ".1 .7 .45 1")
    if team and not stack:
        add("stage", "yellow staging area", (x, 0), ".9 .8 .1 1")
    xml.write(fixture / "model.xml")
    config["artifacts"][0]["sha256"] = digest((fixture / "model.xml").read_bytes())
    config["gripper_contact"]["objects"] = ids
    package["actions"][-1]["completion"]["bilateral"]["objects"] = ids
    pin = digest(json.dumps(config, sort_keys=True, separators=(",", ":")).encode())
    request["identity"]["configuration_sha256"] = package["adapter"]["configuration_sha256"] = pin
    for name, data in zip(("configuration", "machine-package", "observation"), (config, package, request)):
        save(fixture / f"{name}.json", data)
    start = f"Place the {labels[first]} block on the green destination."
    finish = f"Stack the {labels[other]} block on the {labels[first]} block at green."
    prompts = {
        "selection": [start + " Leave the other block undisturbed."],
        "counterweight": [
            "Use one block as a weight to sustain 0.40–0.60 N on the green plate under Earth gravity. Leave the other undisturbed."
        ],
        "assembly": [start + " " + finish],
        "handoff": [
            f"Stage the {labels[first]} block at yellow for your partner. Leave the other undisturbed.",
            "Transfer the block staged at yellow to green. Leave the other undisturbed.",
        ],
        "team_stack": [start + " Leave the other block for your partner.", finish],
    }[family]
    for i, prompt in enumerate(prompts):
        (root / f"role-{i}.txt").write_text(
            prompt
            + " Lift transported blocks at least 35 mm for half a second. Release, withdraw and verify half a second of rest."
        )
    spec = {
        "seed": seed,
        "family": family,
        "first": first,
        "other": other,
        "stack": stack,
        "team": team,
        "load": load,
        "configuration_sha256": pin,
    }
    save(root / "rubric.json", spec)
    return spec


def score(session: Json, spec: Json) -> Json:
    """Require observed lifts, releases, support and dwell, including each role."""
    history = EVAL["samples"](session)
    if history[0]["identity"]["configuration_sha256"] != spec["configuration_sha256"]:
        raise ValueError("Wrong fixture")
    first, other = spec["first"], spec["other"]
    checks: Json = {}
    reports: Json = {}

    def placement(key: str, target: str, offset: float, name: str, trial: Json, protect: bool) -> None:
        """Reuse the canonical P4 placement evaluator on a trial or role."""
        goal = {
            "kind": "object_placement",
            "object_id": key,
            "target_id": target,
            "minimum_lift_m": 0.035,
            "minimum_side_force_n": 0.01,
            "horizontal_tolerance_m": 0.008,
            "height_tolerance_m": 0.003,
            "resting_center_offset_m": offset,
            "retention_seconds": 0.5,
            "settle_seconds": 0.5,
            "maximum_sample_gap_s": 0.025,
            "maximum_linear_speed_m_s": 0.01,
            "maximum_angular_speed_rad_s": 0.1,
            "maximum_object_tcp_distance_m": 0.045,
        }
        reports[name] = EVAL["evaluate"](trial, goal)
        checks[name] = reports[name]["passed"]
        if protect:
            samples = EVAL["samples"](trial)
            positions = [EVAL["vector"](s["objects"][other]["body_origin_scene_m"]) for s in samples]
            checks[name + "_undisturbed"] = all(math.dist(p, positions[0]) <= 0.003 for p in positions)

    if spec["team"]:
        boundary = (session.get("handoff") or {}).get("timeline_index")
        events = session["trace"]["timeline"]
        if type(boundary) is not int or not 0 < boundary < len(events):
            return {"passed": False, "checks": {"handoff": False}}
        before, after = events[:boundary], events[boundary:]
        if before[-1]["tool"] != "observe" or after[0]["tool"] != "observe":
            return {"passed": False, "checks": {"observed_handoff": False}}
        for i, entries in enumerate((before, after)):
            part = dict(session, trace=dict(session["trace"], timeline=entries, physical_calls=entries))
            if i == 0:
                part["final_state"] = before[-1]["result"]
                placement(first, "target" if spec["stack"] else "stage", 0.0145, "sender", part, True)
            else:
                part["initial"] = after[0]["result"]
                placement(
                    other if spec["stack"] else first,
                    "target",
                    0.0445 if spec["stack"] else 0.0145,
                    "receiver",
                    part,
                    not spec["stack"],
                )
    placement(first, "target", 0.017 if spec["load"] else 0.0145, "base", session, not spec["stack"])
    if spec["stack"]:
        placement(other, "target", 0.0445, "top", session, False)
    end = history[-1]["time_s"]
    tail = [s for s in history if end - s["time_s"] <= 0.500001]
    for key in [first, other] if spec["stack"] else [first]:
        support = first + "_geom" if key == other else ("target_geom" if spec["load"] else "floor")
        forces = []
        for sample in tail:
            pairs = zip(sample["contact_pairs"], sample["contact_pair_force_n"], strict=True)
            forces.append(
                sum(EVAL["number"](f) for pair, f in pairs if set(pair) == {key + "_geom", support})
            )
        checks[key + "_support"] = all(0.4 <= f <= 0.6 if spec["load"] else f >= 0.01 for f in forces)
        checks[key + "_clear"] = all(
            math.dist(
                EVAL["vector"](s["tcp_scene_m"]), EVAL["vector"](s["objects"][key]["body_origin_scene_m"])
            )
            >= 0.05
            for s in tail
        )
    return {"passed": all(checks.values()), "checks": checks, "placements": reports}
