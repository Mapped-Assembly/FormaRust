"""Run the physical fixture twice and ablate a load-bearing contact."""

from __future__ import annotations

import argparse
import gzip
import json
import math
import shutil
import xml.etree.ElementTree as ET
from pathlib import Path

from servo_assembly import run


def check_motion(path: Path, travel_mm: dict[str, float], rotation_rad: dict[str, float]) -> None:
    """Check peak displacement and accumulated angular travel from measured native samples."""
    if not (travel_mm or rotation_rad):
        return
    with gzip.open(path / "session.json.gz", "rt") as stream:
        session = json.load(stream)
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
        check_motion(output / str(seed), test.get("travel_mm", {}), test.get("rotation_rad", {}))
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
