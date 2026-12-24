"""Run the physical fixture twice and ablate a load-bearing contact."""

from __future__ import annotations

import argparse
import gzip
import json
import math
import shutil
import xml.etree.ElementTree as ET
from pathlib import Path

from embodied_p8 import Json
from live_travel import position
from servo_assembly import run


def check_coordination(session: Json, test: Json) -> None:
    """Measure concurrent travel and direction changes independently of the planned paths."""
    previous = session["initial"]["observation"]
    overlap = [0.0] * len(test["overlap_s"])
    offsets = {body: [] for body, _, _ in test["crossing_mm"]}
    blocked = set(test["forbidden_geoms"])
    for event in session["trace"]["timeline"]:
        for sample in event["result"].get("recorded_observations", []):
            if any(blocked.intersection(pair) for pair in sample["contact_pairs"]):
                raise ValueError("Unexpected barrier contact")
            dt = sample["time_s"] - previous["time_s"]
            if not 0 <= dt <= 0.021:
                raise ValueError("Gap in coordination samples")
            for i, (a, b, _) in enumerate(test["overlap_s"]):
                if dt and all(
                    math.dist(position(sample, n), position(previous, n)) > 20 * dt for n in (a, b)
                ):
                    overlap[i] += dt
            for body, values in offsets.items():
                values.append(position(sample, body)[0])
            previous = sample
    for measured, (a, b, minimum) in zip(overlap, test["overlap_s"], strict=True):
        if measured < minimum:
            raise ValueError(f"Insufficient simultaneous motion for {a} and {b}: {measured}")
    for body, left, right in test["crossing_mm"]:
        values = offsets[body]
        first = next((i for i, v in enumerate(values) if v <= left), len(values))
        if not any(v >= right for v in values[first + 1 :]):
            raise ValueError(f"Missing direction change for {body}")


def check_motion(
    path: Path, travel_mm: dict[str, float], rotation_rad: dict[str, float], coordination: Json | None = None
) -> None:
    """Check peak displacement and accumulated angular travel from measured native samples."""
    if not (travel_mm or rotation_rad or coordination):
        return
    with gzip.open(path / "session.json.gz", "rt") as stream:
        session = json.load(stream)
    if coordination:
        check_coordination(session, coordination)
    start = session["initial"]["observation"]
    previous = start["time_s"]
    travel = dict.fromkeys(travel_mm, 0.0)
    rotation = dict.fromkeys(rotation_rad, 0.0)
    for event in session["trace"]["timeline"]:
        for sample in event["result"].get("recorded_observations", []):
            dt = sample["time_s"] - previous
            previous = sample["time_s"]
            if not 0 <= dt <= 0.021:
                raise ValueError("Gap in measured motion")
            for name in travel:
                origin = start["objects"][name]["body_origin_scene_m"]
                pos = sample["objects"][name]["body_origin_scene_m"]
                travel[name] = max(travel[name], 1000 * math.dist(origin, pos))
            for name in rotation:
                rotation[name] += dt * sample["objects"][name]["angular_speed_rad_s"]
    for observed, required in [(travel, travel_mm), (rotation, rotation_rad)]:
        for name, minimum in required.items():
            if not observed[name] >= minimum:
                raise ValueError(f"Insufficient motion for {name}: {observed[name]} < {minimum}")


def check(binary: Path, root: Path, output: Path) -> None:
    """Require repeatable completion, preserved components and a causal failure."""
    test = json.loads((root / "check.json").read_text())
    units = json.loads((root / "cell.json").read_text())["units"]
    routes = set()
    for seed in (0, 1):
        result = run(binary, root, output / str(seed), seed)
        if not result["passed"] or list(map(sorted, result["lots"].values())) != [sorted(units.values())]:
            raise ValueError(result)
        check_motion(
            output / str(seed),
            test.get("travel_mm", {}),
            test.get("rotation_rad", {}),
            test.get("coordination"),
        )
        routes.add(tuple(result["actions"]))
    if len(routes) < 2:
        raise ValueError("Expected different valid routes after relabeling")
    altered = output / "altered"
    altered.mkdir()
    shutil.copyfile(root / "cell.json", altered / "cell.json")
    model = ET.parse(root / "cell.xml")
    a, b = test["exclude_contact"]
    contact = ET.SubElement(model.getroot(), "contact")
    ET.SubElement(contact, "exclude", body1=a, body2=b)
    model.write(altered / "cell.xml")
    rejected = run(binary, altered, output / "negative")
    if (
        rejected["passed"]
        or not rejected["replay"]["passed"]
        or not str(rejected["failure"]).startswith(test["reject_at"] + ": timed_out")
    ):
        raise ValueError(rejected)
    print("Two verified routes. Removing the required contact failed the declared test.")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("root", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    check(args.binary.resolve(), args.root, args.output)
