"""Golden Epic #82. Assemble a keyed locator without granting tooling capability."""

from __future__ import annotations

import argparse
import gzip
import itertools
import json
import math
import runpy
import xml.etree.ElementTree as ET
from pathlib import Path

from embodied_p8 import EVAL, HERE, Json, digest, save

GANTRY = runpy.run_path(str(HERE / "run-production.py"))
ROOT = HERE.parent / "fixtures"
ORDER = ROOT / "production/locator/order.json"


def xyz(values: list[float]) -> str:
    """Serialize native metre coordinates."""
    return " ".join(map(str, values))


def box(
    body: ET.Element,
    name: str,
    size: list[float],
    offset: list[float],
    color: str,
    mass: float | None = None,
) -> None:
    """Declare a collision box from full dimensions."""
    geom = ET.SubElement(
        body, "geom", name=name, type="box", size=xyz([n / 2 for n in size]), pos=xyz(offset), rgba=color
    )
    if mass is not None:
        geom.set("mass", str(mass))


def prepare(root: Path, source: Path, load: Json | None = None, batch: Json | None = None) -> Json:
    """Build the initial stock scene with optional load instrumentation and native guards."""
    job = json.loads(source.read_text())
    base, join = job["base"], job["join"]
    if batch:
        job["batch"] = batch
        join["clearance_per_side_m"] = batch["clearance_per_side_m"]
        join["key_size_m"][0] = batch["key_width_m"]
        delta = (batch["jaw_width_m"] - join["jaw_size_m"][0]) / 2
        join["jaw_size_m"][0] = batch["jaw_width_m"]
        join["sockets_x_m"] = {slot: x + math.copysign(delta, x) for slot, x in join["sockets_x_m"].items()}
        base["size_m"][1] = batch["base_length_m"]
        join["jaw_size_m"][1] = join["lip_size_m"][1] = batch["jaw_length_m"]
        join["key_size_m"][1] = batch["key_length_m"]
    if join["kind"] != "gravity_seated_rectangular_key" or len(join["sockets_x_m"]) != 2:
        raise ValueError("Expected a two-pocket keyed bed")
    template = ROOT / "grasp-gantry"
    folder = root / "fixture"
    folder.mkdir()
    config, package, obs = [
        json.loads((template / f"{name}.json").read_text())
        for name in ("configuration", "machine-package", "observation")
    ]
    if package["definition"]["machine_id"] != job["machine"]:
        raise ValueError("Machine unavailable")
    xml = ET.parse(template / "model.xml")
    world = xml.find("worldbody")
    assert world is not None
    for body in list(world.findall("body")):
        if body.get("name") in ("payload", "destination"):
            world.remove(body)
    scene, scope = obs["scene"], obs["scope"]
    scene["id"] = job["id"]
    scene["instances"] = [i for i in scene["instances"] if i["id"].endswith("-jaw")]
    scene["assets"] = [a for a in scene["assets"] if a["id"].endswith("-jaw-asset")]
    scope["bodies"] = {k: v for k, v in scope["bodies"].items() if k.endswith("-jaw")}
    scope["geoms"] = ["floor", "pad_a", "pad_b"]

    def bind(body: ET.Element, size: list[float]) -> None:
        """Bind one tracked component to its immutable body and scoped geometries."""
        key = body.attrib["name"]
        scope["bodies"][key] = key
        scope["geoms"].extend(g.attrib["name"] for g in body.findall("geom"))
        x, y, z = map(float, body.attrib["pos"].split())
        scene["assets"].append(
            {
                "id": key + "-asset",
                "source_digest": digest(ET.tostring(body)),
                "dimensions_xyz_m": size,
                "project_revision": None,
            }
        )
        scene["instances"].append(
            {
                "id": key,
                "name": key,
                "asset_id": key + "-asset",
                "visible": True,
                "parent_id": None,
                "cloud_version_id": None,
                "transform": {"translation_m": [x, z, -y], "rotation_xyz_deg": [-math.pi / 2, 0, 0]},
            }
        )

    jaw, key = join["jaw_size_m"], join["key_size_m"]
    h, t, c = join["wall_height_m"], join["wall_thickness_m"], join["clearance_per_side_m"]
    dx, dy = key[0] / 2 + c, key[1] / 2 + c
    bed = ET.SubElement(world, "body", name=base["id"], pos=xyz(base["center_mjcf_m"]))
    box(bed, "bed_deck", base["size_m"], [0, 0, 0], ".2 .28 .36 1")
    z = base["size_m"][2] / 2 + h / 2
    xs = sorted(join["sockets_x_m"].values())
    gap = xs[1] - xs[0] - jaw[0]
    headroom = key[2] - h + jaw[2] / 2 + join["lip_underside_m"]
    if (
        gap < job["downstream"]["blank_width_m"]
        or headroom <= job["downstream"]["blank_height_m"]
        or key[2] <= h
        or dx + t > jaw[0] / 2
        or dy + t > jaw[1] / 2
        or c <= 0
        or max(map(abs, xs)) + dx + t > base["size_m"][0] / 2
        or dy + t > base["size_m"][1] / 2
    ):
        raise ValueError("Incompatible shoulder, pocket or workpiece geometry")
    box(bed, "land", [gap, base["size_m"][1], h], [sum(xs) / 2, 0, z], ".48 .55 .62 1")
    for slot, x in join["sockets_x_m"].items():
        for sign in [-1, 1]:
            box(
                bed,
                f"{slot}_x{sign}",
                [t, 2 * (dy + t), h],
                [x + sign * (dx + t / 2), 0, z],
                ".38 .44 .52 1",
            )
            box(bed, f"{slot}_y{sign}", [2 * dx, t, h], [x, sign * (dy + t / 2), z], ".38 .44 .52 1")
    bind(bed, [*base["size_m"][:2], base["size_m"][2] + h])
    job["parts"] = {}
    for name, stock in job["stops"].items():
        body = ET.SubElement(
            world, "body", name=name, pos=xyz([*stock["source_xy_m"], jaw[2] / 2 + key[2]])
        )
        ET.SubElement(body, "freejoint", name=name + "_joint")
        box(body, name + "_jaw", jaw, [0, 0, 0], stock["rgba"], join["jaw_mass_kg"])
        box(body, name + "_key", key, [0, 0, -(jaw[2] + key[2]) / 2], stock["rgba"], join["key_mass_kg"])
        lip = join["lip_size_m"]
        lips = []
        for side in [-1, 1]:
            lips.append(f"{name}_lip{side}")
            box(
                body,
                lips[-1],
                lip,
                [side * (jaw[0] + lip[0]) / 2, 0, join["lip_underside_m"] + lip[2] / 2],
                stock["rgba"],
                join["lip_mass_kg"],
            )
        bind(body, [jaw[0] + 2 * lip[0], jaw[1], jaw[2] / 2 + key[2] + join["lip_underside_m"] + lip[2]])
        job["parts"][name] = {
            "geom": name + "_jaw",
            "support_geom": name + "_key",
            "pad_contacts": {"pad_a": [lips[0]], "pad_b": [lips[1]]},
        }
    if load is not None:
        job["load"] = load
        # Short pads retain the original upper face under the lifting lips.
        for name, asset in zip(("pad_a", "pad_b"), scene["assets"][:2], strict=True):
            pad = world.find(f".//geom[@name='{name}']")
            assert pad is not None
            pad.set("size", ".01 .025 .005")
            pad.set("pos", "0 0 .007")
            asset["dimensions_xyz_m"][2] = 0.010
            asset["source_digest"] = digest(ET.tostring(pad))
        spec = job["downstream"]
        size = [spec["blank_width_m"], load["blank_length_m"], spec["blank_height_m"]]
        center = list(base["center_mjcf_m"])
        center[2] += base["size_m"][2] / 2 + h + size[2] / 2
        blank = ET.SubElement(world, "body", name="blank", pos=xyz(center))
        ET.SubElement(blank, "freejoint", name="blank_joint")
        box(blank, "spacer", size, [0, 0, 0], ".9 .9 .85 1", load["blank_mass_kg"])
        ET.SubElement(blank, "site", name="pull_point", pos="0 0 0")
        bind(blank, size)
        ET.SubElement(world, "site", name="guide", pos=xyz(load["guide_mjcf_m"]))
        cable = ET.SubElement(
            ET.SubElement(xml.getroot(), "tendon"),
            "spatial",
            name="alignment",
            stiffness=str(load["stiffness_n_m"]),
            springlength=f"0 {load['slack_length_m']}",
        )
        for site in ("pull_point", "guide", "working_point"):
            ET.SubElement(cable, "site", site=site)
        if batch:
            tendons = xml.find("tendon")
            assert tendons is not None
            # Pin the gantry pull stations in joint millimetres before hashing.
            config["stock_pulls"] = {}
            for name, line in batch["stock"].items():
                x, y, z = line["pull_tcp_scene_m"]
                config["stock_pulls"][name] = {"u": x * 1000, "v": -z * 1000, "w": y * 1000}
                origin = list(center)
                origin[1] += line["offset_y_m"]
                part = ET.SubElement(world, "body", name=name, pos=xyz(origin))
                ET.SubElement(part, "freejoint", name=name + "_joint")
                box(part, name + "_face", size, [0, 0, 0], ".8 .65 .4 1", load["blank_mass_kg"])
                ET.SubElement(part, "site", name=name + "_point", pos="0 0 0")
                bind(part, size)
                guide = list(load["guide_mjcf_m"])
                guide[1] += line["offset_y_m"]
                pulley = line["return_site_mjcf_m"]
                ET.SubElement(world, "site", name=name + "_guide", pos=xyz(guide))
                ET.SubElement(world, "site", name=name + "_return", pos=xyz(pulley))
                slack = math.dist(origin, guide) + math.dist(guide, pulley) + batch["return_slack_m"]
                line.update(guide_mjcf_m=guide, slack_length_m=slack)
                tendon = ET.SubElement(
                    tendons,
                    "spatial",
                    name=name + "_alignment",
                    stiffness=str(load["stiffness_n_m"]),
                    springlength=f"0 {slack}",
                )
                for site in (name + "_point", name + "_guide", name + "_return", "working_point"):
                    ET.SubElement(tendon, "site", site=site)
    grips = list(job["parts"])
    if batch and "tooling" in batch:
        tooling = batch["tooling"]
        for name in ("bridge", "proof"):
            item = tooling[name]
            foot = item["foot_size_m"]
            height = tooling["bar_height_m"]
            width = item["bar_width_m"]
            mass = item["mass_kg"]
            origin = [*item["source_xy_m"], height / 2 + foot[2]]
            body = ET.SubElement(world, "body", name=name, pos=xyz(origin))
            ET.SubElement(body, "freejoint", name=name + "_joint")
            color = ".19 .56 .46 1" if name == "bridge" else ".92 .68 .18 1"
            box(body, name + "_bar", [width, item["bar_length_m"], height], [0, 0, 0], color, mass * 0.6)
            lip = tooling["lip_size_m"]
            for sign in (-1, 1):
                box(
                    body,
                    f"{name}_lip{sign}",
                    lip,
                    [sign * (width + lip[0]) / 2, 0, tooling["lip_underside_m"] + lip[2] / 2],
                    color,
                    mass * 0.05,
                )
            feet = (
                {k: v["offset_y_m"] for k, v in batch["stock"].items()} if name == "bridge" else {"load": 0}
            )
            for key, offset in feet.items():
                box(
                    body,
                    name + "_" + key,
                    foot,
                    [0, offset, -(height + foot[2]) / 2],
                    color,
                    mass * 0.3 / len(feet),
                )
            bind(
                body,
                [width + 2 * lip[0], item["bar_length_m"], origin[2] + tooling["lip_underside_m"] + lip[2]],
            )
            grips.append(name)
    # Keep the model pin identical on Windows and Linux.
    (folder / "model.xml").write_bytes(ET.tostring(xml.getroot()))
    config["gripper_contact"]["objects"] = grips
    next(a for a in package["actions"] if a["handler"] == "grip")["completion"]["bilateral"]["objects"] = (
        grips
    )
    next(a for a in config["artifacts"] if a["path"] == "model.xml")["sha256"] = digest(
        (folder / "model.xml").read_bytes()
    )
    pin = digest(json.dumps(config, sort_keys=True, separators=(",", ":")).encode())
    obs["identity"]["configuration_sha256"] = package["adapter"]["configuration_sha256"] = pin
    for name, data in zip(
        ("configuration", "machine-package", "observation"), (config, package, obs), strict=True
    ):
        save(folder / f"{name}.json", data)
    job["configuration_sha256"] = pin
    save(root / "order.json", job)
    return job


def seat(sample: Json, job: Json, slot: str) -> list[float]:
    """Compute a shoulder center from the measured bed frame and key length."""
    base, join = job["base"], job["join"]
    x, y, z = GANTRY["position"](sample, base["id"])
    return [
        x + join["sockets_x_m"][slot],
        y + base["size_m"][2] / 2 + join["key_size_m"][2] + join["jaw_size_m"][2] / 2,
        z,
    ]


def measure(sample: Json, job: Json) -> tuple[Json, list[str]]:
    """Classify loose and seated components by support, fit, attitude and release."""
    limits, join = job["acceptance"], job["join"]
    if sample["identity"]["configuration_sha256"] != job["configuration_sha256"]:
        raise ValueError("Wrong fixture identity")
    stock = {job["base"]["id"]: 1}
    occupied: list[str] = []
    pairs = list(zip(sample["contact_pairs"], sample["contact_pair_force_n"], strict=True))
    for part, data in job["parts"].items():
        obj = sample["objects"][part]
        if (
            obj["linear_speed_m_s"] > limits["max_speed_m_s"]
            or obj["angular_speed_rad_s"] > limits["max_angular_speed_rad_s"]
        ):
            raise ValueError(f"{part} still moving")
        if max(sample["gripper_contact_force_n"][part]) >= 0.01:
            raise ValueError(f"{part} still held")
        supports = {
            next(k for k in pair if k != data["support_geom"]): force
            for pair, force in pairs
            if data["support_geom"] in pair and force > 0.01
        }
        if set(supports) == {"floor"}:
            stock[part] = 1
            continue
        weight = (join["jaw_mass_kg"] + join["key_mass_kg"] + 2 * join["lip_mass_kg"]) * 9.81
        if (
            set(supports) != {"bed_deck"}
            or abs(supports["bed_deck"] - weight) > limits["support_tolerance_n"]
        ):
            raise ValueError(f"{part} lacks independent deck support: {supports}")
        q = obj["rotation_scene_xyzw"]
        angle = 2 * math.degrees(math.acos(min(1, abs(q[3] - q[0]) / math.sqrt(2))))
        point = GANTRY["position"](sample, part)
        matches = [
            slot
            for slot in join["sockets_x_m"]
            if math.dist(point, seat(sample, job, slot)) <= limits["max_center_error_m"]
        ]
        if angle > limits["max_angle_deg"] or len(matches) != 1 or matches[0] in occupied:
            raise ValueError(f"{part} invalid seating at {point}, angle {angle}")
        occupied.append(matches[0])
        stock["seated-" + matches[0]] = 1
    for slot in join["sockets_x_m"]:
        if slot not in occupied:
            stock["empty-" + slot] = 1
    return stock, occupied


def catalog(job: Json, stock: Json) -> Json:
    """Offer every compatible stop and socket pairing to the Rust planner."""
    return {
        "stock": stock,
        "machines": [job["machine"]],
        "state_limit": 128,
        "goal": {"seated-" + s: 1 for s in job["join"]["sockets_x_m"]},
        "operations": [
            {
                "id": part + "@" + slot,
                "machine": job["machine"],
                "inputs": {part: 1, "empty-" + slot: 1},
                "tools": {job["base"]["id"]: 1},
                "outputs": {"seated-" + slot: 1},
            }
            for part in job["parts"]
            for slot in job["join"]["sockets_x_m"]
        ],
    }


def destination(
    state: Json, job: Json, operation: str, occupied: list[str]
) -> tuple[str, list[float], str]:
    """Resolve only the selected placement against the live bed pose."""
    part, slot = operation.split("@")
    if slot in occupied:
        raise ValueError("Occupied socket")
    return part, seat(state, job, slot), "bed_deck"


def assess(session: Json, job: Json) -> Json:
    """Independently require transport, measured seating, stable support and withdrawal."""
    if not session["protocol_completed"] or session["trace"]["terminal"] or session.get("final_error"):
        raise ValueError(session.get("failure") or "Incomplete assembly")
    history = EVAL["samples"](session)
    limits = job["acceptance"]
    final = history[-1]
    tail = [s for s in history if final["time_s"] - s["time_s"] <= limits["dwell_s"] + 0.021]
    duration = final["time_s"] - tail[0]["time_s"]
    if duration < limits["dwell_s"] or any(
        b["time_s"] - a["time_s"] > 0.021 for a, b in itertools.pairwise(tail)
    ):
        raise ValueError("Incomplete settling interval")
    slots = job["join"]["sockets_x_m"]
    for sample in tail:
        _, filled = measure(sample, job)
        if set(filled) != set(slots):
            raise ValueError("Empty pocket during settling")
        if any(
            math.dist(sample["tcp_scene_m"], GANTRY["position"](sample, k)) < limits["min_withdrawal_m"]
            for k in job["parts"]
        ):
            raise ValueError("Insufficient tool withdrawal")
    records = {}
    for part, data in job["parts"].items():
        start = GANTRY["position"](history[0], part)
        peak = max(
            (
                GANTRY["position"](s, part)[1] - start[1]
                for s in history
                if min(s["gripper_contact_force_n"][part]) >= 0.01
            ),
            default=0,
        )
        if peak < 0.035:
            raise ValueError("Missing measured bilateral lift")
        point = GANTRY["position"](final, part)
        slot = min(slots, key=lambda k: math.dist(point, seat(final, job, k)))
        records[part] = {
            "source_scene_m": start,
            "socket": slot,
            "measured": final["objects"][part],
            "peak_bilateral_lift_m": peak,
            "center_error_m": math.dist(point, seat(final, job, slot)),
            "support_force_n": sum(
                force
                for pair, force in zip(final["contact_pairs"], final["contact_pair_force_n"], strict=True)
                if set(pair) == {"bed_deck", data["support_geom"]}
            ),
        }
    ledger = []
    for decision in session["decisions"]:
        request = decision["request"]
        revision = decision["identity"]["runtime_revision"]
        measured = next(s for s in history if s["identity"] == decision["identity"])
        stock, _ = measure(measured, job)
        if stock != request["stock"]:
            raise ValueError("Stock mismatch at decision")
        ledger.append(
            {
                "revision": revision,
                "time_s": measured["time_s"],
                "stock": stock,
                "plan": decision["decision"],
            }
        )
    if (
        not ledger
        or ledger[-1]["plan"]["status"] != "complete"
        or any(a["plan"].get("expected") != b["stock"] for a, b in itertools.pairwise(ledger))
    ):
        raise ValueError("Unreconciled batch")
    xs = sorted(r["measured"]["body_origin_scene_m"][0] for r in records.values())
    return {
        "identity": final["identity"],
        "time_s": final["time_s"],
        "settled_s": duration,
        "bed": final["objects"][job["base"]["id"]],
        "components": records,
        "inventory_history": ledger,
        "nominal_face_gap_at_measured_centers_m": xs[1] - xs[0] - job["join"]["jaw_size_m"][0],
        "contacts": final["contact_pairs"],
        "tcp_scene_m": final["tcp_scene_m"],
    }


def main() -> None:
    """Run a fresh assembly and retain all attempted commands."""
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("binary", type=Path)
    p.add_argument("output", type=Path)
    p.add_argument("--order", type=Path, default=ORDER)
    args = p.parse_args()
    root = args.output.resolve()
    root.mkdir(parents=True, exist_ok=False)
    job = prepare(root, args.order)
    session = GANTRY["run"](
        args.binary, root, job, measure=measure, catalog=catalog, destination=destination
    )
    raw = json.dumps(session, allow_nan=False).encode()
    (root / "session.json.gz").write_bytes(gzip.compress(raw, compresslevel=1, mtime=0))
    report: Json = {
        "id": job["id"],
        "assembly_passed": False,
        "functional_status": "unverified",
        "available_as_tool": False,
        "session_sha256": digest(raw),
        "order_sha256": digest((root / "order.json").read_bytes()),
    }
    try:
        report["assembly"] = assess(session, job)
        report["replay"] = GANTRY["P8"]["REPLAY"](args.binary, root / "fixture", session)
        report["assembly_passed"] = report["replay"]["passed"]
    except (KeyError, TypeError, ValueError, StopIteration) as error:
        report["error"] = str(error)
    save(root / "report.json", report)
    if not report["assembly_passed"]:
        raise SystemExit(report.get("error") or "Native replay failed")
    print("Fixture assembled and replayed. Functional status remains unverified.")


if __name__ == "__main__":
    main()
