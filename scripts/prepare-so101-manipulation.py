"""Build a pinned canonical FormaRust SO-101 fixture from existing Menagerie assets.

No simulation or controller runs here. Use OpenForma's setup_so101.py to obtain
the upstream pinned files, then pass its generated/so101 directory as SOURCE.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import math
from pathlib import Path
import shutil
from typing import Any
import xml.etree.ElementTree as ET

REVISION = "3abca2e302625cec9429c49806121ea2855cef81"
JOINTS = ("shoulder_pan", "shoulder_lift", "elbow_flex", "wrist_flex", "wrist_roll", "gripper")
HOME = (0.0, -25.0, 40.0, 75.0, 90.0, 85.0)


def digest(data: bytes) -> str:
    """Return the SHA-256 digest of an immutable artifact."""
    return hashlib.sha256(data).hexdigest()


def write_json(path: Path, value: Any) -> None:
    """Write a readable JSON artifact."""
    path.write_text(json.dumps(value, indent=2) + "\n", encoding="utf-8")


def prepare(source: Path, output: Path, cube_xy: tuple[float, float] = (.22, .025),
            target_xy: tuple[float, float] = (.20, -.10), distractor: bool = False, *,
            scenario: dict[str, Any] | None = None) -> None:
    """Generate model, machine package and host-scoped observation contract."""
    import mujoco

    manifest = json.loads((source / "source-manifest.json").read_text())
    if manifest["revision"] != REVISION:
        raise ValueError("Unexpected upstream model revision")
    output.mkdir(parents=True, exist_ok=True)
    for name, expected in manifest["sha256"].items():
        relative = Path(name)
        if relative.is_absolute() or ".." in relative.parts:
            raise ValueError("Unsafe manifest path")
        data = (source / relative).read_bytes()
        if digest(data) != expected:
            raise ValueError(f"Upstream hash mismatch: {name}")
        if name.startswith("assets/") or name == "LICENSE":
            dest = output / relative
            dest.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(source / relative, dest)
    root = ET.parse(source / "so101.xml").getroot()
    option = root.find("option")
    assert option is not None
    option.set("timestep", "0.002")
    option.set("iterations", "50")
    world = root.find("worldbody")
    assert world is not None
    gripper = root.find(".//body[@name='gripper']")
    assert gripper is not None
    upstream_tcp = gripper.find("site[@name='gripperframe']")
    assert upstream_tcp is not None
    # Same position, orientation aligned to the gripper body as in the reference IK.
    ET.SubElement(gripper, "site", name="manipulation_tcp", pos=upstream_tcp.attrib["pos"], quat="1 0 0 0")
    ET.SubElement(world, "geom", name="table", type="plane", size=".5 .5 .02", friction="1 .01 .001")
    cube = ET.SubElement(world, "body", name="task_cube", pos=f"{cube_xy[0]} {cube_xy[1]} .015")
    ET.SubElement(cube, "freejoint", name="cube_free")
    ET.SubElement(cube, "geom", name="task_cube", type="box", size=".015 .015 .015", mass=".025",
                  rgba="1 .35 .08 1", friction="1.5 .01 .001", condim="6", solref=".01 1")
    if distractor:
        spare = ET.SubElement(world, "body", name="spare_payload", pos=".30 .16 .015")
        ET.SubElement(spare, "freejoint", name="spare_free")
        ET.SubElement(spare, "geom", name="spare_geom", type="box", size=".015 .015 .015",
                      mass=".025", rgba=".2 .4 .9 1", friction="1.5 .01 .001",
                      condim="6", solref=".01 1")
    # Preserve the known flat placement benchmark before introducing container walls.
    target = ET.SubElement(world, "body", name="target_zone", pos=f"{target_xy[0]} {target_xy[1]} .0005")
    ET.SubElement(target, "geom", name="target_zone", type="cylinder", size=".035 .0005",
                  rgba=".1 .7 .45 .65", contype="0", conaffinity="0")
    if scenario is not None:
        if distractor:
            raise ValueError("Use scenario-defined distractors, not legacy distractor flag")
        # All authoring occurs before engine startup. No live pose mutation.
        cube_geom = cube.find("geom")
        assert cube_geom is not None
        half = scenario["object_half_m"]
        cube.set("pos", f"{cube_xy[0]} {cube_xy[1]} {half[2]}")
        cube.set("quat", f"{math.cos(scenario['yaw_rad']/2)} 0 0 {math.sin(scenario['yaw_rad']/2)}")
        cube_geom.set("size", " ".join(map(str, half)))
        cube_geom.set("mass", str(scenario["mass_kg"]))
        cube_geom.set("rgba", scenario["target_rgba"])
        cube.set("name", scenario["object_id"])
        cube_geom.set("name", scenario["object_id"] + "_geom")
        cube.find("freejoint").set("name", scenario["object_id"] + "_free")
        target.set("pos", f"{target_xy[0]} {target_xy[1]} 0")
        marker = target.find("geom")
        assert marker is not None
        target.remove(marker)
        hx, hy = scenario["bin_inner_half_m"]
        floor = scenario["floor_m"]
        wall = scenario["wall_m"]
        height = scenario["wall_height_m"]
        ET.SubElement(target, "geom", name="bin_floor", type="box",
                      pos=f"0 0 {floor/2}", size=f"{hx+wall} {hy+wall} {floor/2}",
                      rgba=".1 .7 .45 1", friction="1 .01 .001")
        for sign, suffix in [(-1, "neg"), (1, "pos")]:
            ET.SubElement(target, "geom", name=f"bin_x_{suffix}", type="box",
                          pos=f"{sign*(hx+wall/2)} 0 {floor+height/2}",
                          size=f"{wall/2} {hy+wall} {height/2}", rgba=".1 .7 .45 1")
            ET.SubElement(target, "geom", name=f"bin_y_{suffix}", type="box",
                          pos=f"0 {sign*(hy+wall/2)} {floor+height/2}",
                          size=f"{hx} {wall/2} {height/2}", rgba=".1 .7 .45 1")
        for item in scenario["distractors"]:
            x, y = item["xy"]
            h = item["half_m"]
            name = item["id"]
            body = ET.SubElement(world, "body", name=name, pos=f"{x} {y} {h[2]}")
            ET.SubElement(body, "freejoint", name=f"{name}_free")
            ET.SubElement(body, "geom", name=f"{name}_geom", type="box",
                          size=" ".join(map(str,h)), mass=str(item["mass_kg"]),
                          rgba=item["rgba"], friction="1.5 .01 .001", condim="6", solref=".01 1")
        for item in scenario["obstacles"]:
            x, y = item["xy"]
            h = item["half_m"]
            body = ET.SubElement(world, "body", name=item["id"], pos=f"{x} {y} {h[2]}")
            ET.SubElement(body, "geom", name=f"{item['id']}_geom", type="box",
                          size=" ".join(map(str,h)), rgba=".5 .5 .5 1", friction="1 .01 .001")
    if scenario is not None:
        payload_ids = {scenario["object_id"], *(item["id"] for item in scenario["distractors"])}
        payload_bodies = [body for body in world.findall("body") if body.get("name") in payload_ids]
        for body in payload_bodies:
            world.remove(body)
        for body in sorted(payload_bodies, key=lambda body: body.get("name", "")):
            world.append(body)
    for index, geom in enumerate(root.findall(".//worldbody//geom")):
        geom.attrib.setdefault("name", f"fixture_geom_{index}")
    model_path = output / "model.xml"
    ET.ElementTree(root).write(model_path, encoding="unicode")
    model = mujoco.MjModel.from_xml_path(str(model_path))
    axes: list[dict[str, Any]] = []
    for name, neutral in zip(JOINTS, HOME):
        joint, actuator = model.joint(name).id, model.actuator(name).id
        minimum = math.degrees(max(model.jnt_range[joint, 0], model.actuator_ctrlrange[actuator, 0]))
        maximum = math.degrees(min(model.jnt_range[joint, 1], model.actuator_ctrlrange[actuator, 1]))
        axes.append(dict(axis_id=name, unit="degree", minimum=minimum, maximum=maximum,
                         neutral=neutral, max_rate=45 if name == "gripper" else 30))
    definition = dict(machine_id="so101-manipulation", axes=axes)
    contact = dict(jaw_groups=[["gripper"], ["moving_jaw_so101_v1"]],
                   objects=[model.body(i).name for i in range(1, model.nbody)
                            if any(model.jnt_type[j] == 0 for j in
                                   range(model.body_jntadr[i], model.body_jntadr[i]+model.body_jntnum[i]))],
                   minimum_force_n=.01)
    def action(name: str, targets: dict[str, float], *, grip: bool = False) -> dict[str, Any]:
        """Construct a primitive, not a manipulation sequence."""
        conditions = []
        result = dict(action_id=name, handler="grip" if grip else "move", parameters={}, parameter_axes={},
                    targets=targets, rates={k: 33.75 if k == "gripper" else 22.5 for k in targets},
                    tool_parameters=[], completion=dict(source="simulated", positions=not grip,
                    tolerance=1.0, conditions=conditions, dwell_s=0.2, timeout_s=12.0))
        if grip:
            result["completion"]["bilateral"] = contact
        return result
    arm = action("arm_joints", {})
    arm["parameters"] = {a["axis_id"]: dict(minimum=a["minimum"], maximum=a["maximum"]) for a in axes[:-1]}
    arm["parameter_axes"] = {name: name for name in JOINTS[:-1]}
    arm["rates"] = {name: 22.5 for name in JOINTS[:-1]}
    close = action("close_gripper", {}, grip=True)
    close["parameters"] = {"position": dict(minimum=axes[-1]["minimum"], maximum=axes[-1]["maximum"])}
    close["parameter_axes"] = {"position": "gripper"}
    close["rates"] = {"gripper": 33.75}
    actions = [arm, action("open_gripper", {"gripper": 85.0}), close]
    artifacts = [dict(path=p.relative_to(output).as_posix(), sha256=digest(p.read_bytes()))
                 for p in [model_path, *sorted((output / "assets").rglob("*.stl"))]]
    config = dict(format="forma.mujoco-joints", version=1, definition=definition, model="model.xml",
                  artifacts=artifacts, bindings={name: dict(joint=name, actuator=name, control="position") for name in JOINTS},
                  physical_limits=dict(penetration_mm=3.0, joint_linear_mm=1.0, joint_angular_degree=1.0,
                                       check_gravity_at_neutral=True),
                   interactive_actions=[a["action_id"] for a in actions],
                   gripper_contact=contact,
                  cartesian=dict(site="manipulation_tcp", axes=list(JOINTS[:-1]), action_id="arm_joints"))
    pin = digest(json.dumps(config, sort_keys=True, separators=(",", ":"), allow_nan=False).encode())
    # Rust serde_json may normalize floating-point formatting differently; local validation
    # must check the configuration digest before execution.
    package = dict(format="forma.machine-package", version=1, definition=definition,
                   adapter=dict(configuration_sha256=pin), actions=actions)
    bodies = {"cube": "task_cube", "target": "target_zone", "fixed-jaw": "gripper", "moving-jaw": "moving_jaw_so101_v1"}
    # Cube and zone dimensions are authored geometry; jaw envelopes are computed
    # from the actual upstream collision mesh bounds by the local integration test.
    dimensions = {"cube": [.03, .03, .03], "target": [.07, .001, .07],
                   "fixed-jaw": [.07, .12, .04], "moving-jaw": [.04, .10, .04]}
    if distractor:
        bodies["distractor"] = "spare_payload"
        dimensions["distractor"] = [.03, .03, .03]
    names = {key: key for key in bodies}
    if scenario is not None:
        half = scenario["object_half_m"]
        dimensions["cube"] = [2*half[0], 2*half[2], 2*half[1]]
        hx, hy = scenario["bin_inner_half_m"]
        wall = scenario["wall_m"]
        dimensions["target"] = [2*(hx+wall), scenario["floor_m"]+scenario["wall_height_m"], 2*(hy+wall)]
        object_id = scenario["object_id"]
        del bodies["cube"]
        del names["cube"]
        bodies[object_id] = object_id
        dimensions[object_id] = dimensions.pop("cube")
        names[object_id] = scenario["target_name"]
        names["target"] = "green open-top container"
        for item in scenario["distractors"] + scenario["obstacles"]:
            key = item["id"]
            bodies[key] = key
            h = item["half_m"]
            dimensions[key] = [2*h[0], 2*h[2], 2*h[1]]
            names[key] = item["name"]
    if scenario is not None:
        bodies = dict(sorted(bodies.items()))
    assets = [dict(id=f"{key}-asset", source_digest=digest((key+pin).encode()),
                   dimensions_xyz_m=dimensions[key], project_revision=None) for key in bodies]
    instances = [dict(id=key, name=names[key], asset_id=f"{key}-asset", cloud_version_id=None, parent_id=None,
                      transform=dict(translation_m=[0, 0, 0], rotation_xyz_deg=[0, 0, 0]), visible=True) for key in bodies]
    scene = dict(schema_version="0.1.0", id="so101-manipulation", revision=0,
                 coordinates=dict(units="m", up_axis="Y", handedness="right"), room_width_depth_height_m=[2, 2, 2],
                 assets=assets, instances=instances, regions=[], source_oi=None)
    geoms = [model.geom(i).name for i in range(model.ngeom) if model.geom(i).name]
    request = dict(scene=scene, identity=dict(epoch="so101-fixture", runtime_revision=0,
                   scene_revision=0, configuration_sha256=pin),
                   frame=dict(model_frame="mujoco-world", scene_frame="scene-world",
                              rotation=[[1, 0, 0], [0, 0, 1], [0, -1, 0]], translation_m=[0, 0, 0]),
                   scope=dict(bodies=bodies, axes=list(JOINTS), geoms=geoms, tcp_site="manipulation_tcp", gripper_axes=["gripper"]))
    write_json(output / "configuration.json", config)
    write_json(output / "machine-package.json", package)
    write_json(output / "observation.json", request)
    write_json(output / "source-manifest.json", manifest)


def main() -> None:
    """Parse explicit input and output locations."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--cube-xy", type=float, nargs=2, default=[.22, .025])
    parser.add_argument("--target-xy", type=float, nargs=2, default=[.20, -.10])
    parser.add_argument("--distractor", action="store_true", help="Add a second eligible free body to test dynamic contact selection")
    parser.add_argument("--scenario", type=Path, help="Host-authored P5 scene specification")
    args = parser.parse_args()
    scenario = json.loads(args.scenario.read_text()) if args.scenario else None
    if scenario is not None:
        prepare(args.source, args.output, tuple(scenario["object_xy"]),
                tuple(scenario["target_xy"]), scenario=scenario)
    else:
        prepare(args.source, args.output, tuple(args.cube_xy), tuple(args.target_xy), args.distractor)


if __name__ == "__main__":
    main()
