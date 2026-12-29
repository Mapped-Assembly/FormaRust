"""Pinned position tasks for the native and offline guarded-motion replay."""
from __future__ import annotations

import json
import subprocess
from copy import deepcopy
from pathlib import Path

from instance_motion import ROOT, SERVICE, Json, digest, encode

SLIDE = ROOT / "fixtures/runtime-slide"
MESH = ROOT / "fixtures/non-penetration"


def _read(path: Path) -> Json:
    """Decode a checked-in JSON object or a source-face export from the Rust regression."""
    return json.loads(path.read_bytes())


def _checked(files: dict[str, str]) -> dict[str, str]:
    """Match Rust's sorted configuration hash and verify the exact MJCF bytes."""
    config = json.loads(files["configuration.json"])
    pin = digest(encode(config))
    package = json.loads(files["machine-package.json"])
    task = json.loads(files["task.json"])
    assert package["adapter"]["configuration_sha256"] == task["configuration_sha256"] == pin
    assert package["definition"] == config["definition"]
    assert config["artifacts"] == [dict(path="model.xml", sha256=digest(files["model.xml"]))]
    return files


def _drives(axes: list[tuple[str, str, int, int, int]]) -> dict[str, str]:
    """Adapt runtime-slide to a list of (axis ID, direction, limit, speed, target)."""
    config = _read(SLIDE / "configuration.json")
    package = _read(SLIDE / "machine-package.json")
    task = _read(SLIDE / "task.json")
    config["definition"]["axes"] = []
    config["bindings"] = {}
    action = package["actions"][0]
    action.update(parameters={}, parameter_axes={}, rates={})
    parameters = task["actions"][0]["parameters"] = {}
    joints, motors = [], []
    for axis, direction, limit, speed, target in axes:
        hinge = axis == "hinge"
        kind, unit = ("hinge", "degree") if hinge else ("slide", "mm")
        # The MJCF compiler defaults to degrees for joint limits. The position
        # servo receives radians (hinge) or metres (slide) from the Rust binding.
        end = limit if hinge else limit / 1000
        gains = 'kp="4" kv="0.12"' if hinge else 'kp="1600" kv="80"'
        actuator = f"drive-{axis}"
        joints.append(f'<joint name="{axis}" type="{kind}" axis="{direction}" range="0 {end}"/>')
        motors.append(f'<position name="{actuator}" joint="{axis}" {gains}/>')
        config["definition"]["axes"].append(dict(axis_id=axis, label=axis, unit=unit,
                                                 minimum=0, maximum=limit, neutral=0, max_rate=speed))
        config["bindings"][axis] = dict(joint=axis, actuator=actuator, control="position")
        action["parameters"][axis] = dict(minimum=0, maximum=limit)
        action["parameter_axes"][axis] = axis
        action["rates"][axis] = speed
        parameters[axis] = target
    xml = ('<mujoco><option timestep="0.002" gravity="0 0 0"/><worldbody><body name="stage">'
           + "".join(joints) + '<geom type="box" size=".05 .05 .02" mass="1"/></body></worldbody>'
           + '<actuator>' + "".join(motors) + '</actuator></mujoco>')
    config["artifacts"][0]["sha256"] = digest(xml)
    package["definition"] = config["definition"]
    package["adapter"]["configuration_sha256"] = task["configuration_sha256"] = digest(encode(config))
    return _checked({"model.xml": xml, "configuration.json": encode(config),
                     "machine-package.json": encode(package), "task.json": encode(task)})


def _target(frame: str, x: float = 0., z: float = 0.) -> Json:
    """Move an external obstacle through the same guarded scene path."""
    return dict(id=frame, end=dict(translation_m=[x, 0., z], rotation_xyz_deg=[0., 0., 0.]))


def _tie(guard: Json) -> Json:
    """Create coincident limiting pairs with distinct pins and a lexical rule tie."""
    result = deepcopy(guard)
    policy = result["scene"]["non_penetration"]
    rule = deepcopy(policy["rules"][0])
    surface = deepcopy(next(s for s in policy["surfaces"] if s["id"] == rule["b"]["surface_id"]))
    surface["id"] += "-tie"
    pin = subprocess.run([str(SERVICE), "surface-revision"], input=encode(surface), text=True,
                         capture_output=True, check=True, timeout=15).stdout.strip()
    rule["id"] += "-tie"
    rule["b"] = dict(surface_id=surface["id"], revision=pin)
    policy["surfaces"].append(surface)
    # Deliberately present the losing rule first.
    policy["rules"].insert(0, rule)
    return result


def build_cases(inputs: Path) -> dict[str, Json]:
    """Bind both pilots, a hinge and slide controls to the same 2 ms clock."""
    slide = _checked({name: (SLIDE / name).read_bytes().decode()
                      for name in ("model.xml", "configuration.json", "machine-package.json", "task.json")})
    guard = _read(MESH / "guarded-slide.json")
    clear = deepcopy(guard)
    clear["scene"]["instances"][1]["transform"]["translation_m"][0] = 0.075
    clear["bindings"].append(dict(axis_id="lateral", frame_id="base", channel="translation_y"))
    cases: dict[str, Json] = {
        "slide-tie": dict(files=slide, guard=_tie(guard), withdrawal=[_target("plate", x=0.075)],
                          expected="blocked", checkpoint_tick=12),
        "slide-budget": dict(files=slide, guard=dict(guard, max_queries=0), withdrawal=[],
                             expected="unresolved", checkpoint_tick=12),
        "slide-clear": dict(files=_drives([("slide", "1 0 0", 200, 100, 40),
                                           ("lateral", "0 1 0", 200, 100, 10)]),
                            guard=clear, withdrawal=[], expected="verified", checkpoint_tick=12),
    }
    for case, source in (("rotating-plate", MESH / "rotating-plate.json"),
                         ("pilot-01", inputs / "pilot-01.json"),
                         ("pilot-02", inputs / "pilot-02.json")):
        trial = _read(source)
        scene = trial["scene"]
        frame, = trial["request"]["frames"]
        moving = frame["id"]
        poses = {item["id"]: item["transform"] for item in scene["instances"]}
        obstacle, = poses.keys() - {moving}
        assert trial["request"]["scene_revision"] == scene["revision"]
        if case == "rotating-plate":
            assert frame["end"]["rotation_xyz_deg"][2] - poses[moving]["rotation_xyz_deg"][2] == 60
            axis, channel = "hinge", "rotation_z"
            files = _drives([(axis, "0 0 1", 90, 300, 60)])
            withdrawal = _target(obstacle, x=0.015)
        else:
            assert frame["end"]["translation_m"][2] - poses[moving]["translation_m"][2] == 0.4
            axis, channel = "slide", "translation_z"
            files = _drives([(axis, "0 0 1", 500, 1000, 400)])
            withdrawal = _target(obstacle, z=0.4)
        binding = dict(axis_id=axis, frame_id=moving, channel=channel)
        cases[case] = dict(files=files, guard=dict(scene=scene, bindings=[binding]),
                           withdrawal=[withdrawal], expected="blocked", checkpoint_tick=12)
    return cases
