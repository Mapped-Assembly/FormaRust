"""Run independent physical controls for a shared-load fixture."""

from __future__ import annotations

import argparse
import gzip
import json
import math
import xml.etree.ElementTree as ET
from pathlib import Path

from embodied_p8 import Json
from live_travel import position
from servo_assembly import run


def variant(root: Path, output: Path, case: Json) -> None:
    """Change only declared opening poses, budgets or a fault contact."""
    spec = json.loads((root / "cell.json").read_text())
    tree = ET.parse(root / "cell.xml")
    for name, pos in case.get("positions", {}).items():
        body = tree.find(f"worldbody/body[@name='{name}']")
        if body is None:
            raise ValueError("Unknown opening body")
        body.set("pos", pos)
    for t in spec["materials"]["teams"]:
        t["budget"] = case.get("budgets", {}).get(t["id"], t["budget"])
    if "exclude" in case:
        a, b = case["exclude"]
        ET.SubElement(ET.SubElement(tree.getroot(), "contact"), "exclude", body1=a, body2=b)
    output.mkdir(parents=True)
    tree.write(output / "cell.xml")
    (output / "cell.json").write_text(json.dumps(spec))


def verify(folder: Path, spec: Json, case: Json, probe: str) -> None:
    """Independently count physical motions, shared loads, team overlap and detours."""
    report = json.loads((folder / "report.json").read_text())
    if not report["replay"]["passed"]:
        raise ValueError("Native replay failed")
    if "failure" in case:
        if report["passed"] or report["failure"] != case["failure"]:
            raise ValueError("Missing-contact control was not rejected as expected")
        return
    if not report["passed"]:
        raise ValueError(report["failure"])
    with gzip.open(folder / "session.json.gz", "rt") as stream:
        session = json.load(stream)
    cfg = spec["materials"]
    previous = session["initial"]["observation"]
    owners = {a["bumper"]: t["id"] for t in cfg["teams"] for a in t["agents"]}
    by_load = {load["body"]: set() for load in cfg["loads"]}
    budgets = {t["id"]: t["budget"] for t in cfg["teams"]}
    overlap = {True: 0.0, False: 0.0}
    count = 0
    detour = False
    origin = position(previous, probe)[0]
    for event in session["trace"]["timeline"]:
        if event["tool"] != "dispatch":
            continue
        samples = event["result"]["recorded_observations"]
        start = previous
        contacts = {body: set() for body in by_load}
        for sample in samples:
            dt = sample["time_s"] - previous["time_s"]
            if not 0 <= dt <= 0.021:
                raise ValueError("Incomplete trace")
            moving = {}
            for load in cfg["loads"]:
                body = load["body"]
                if math.dist(position(previous, body), position(sample, body)) > 0.1:
                    for pair, force in zip(
                        sample["contact_pairs"], sample["contact_pair_force_n"], strict=True
                    ):
                        if load["geom"] in pair and force > 0.01:
                            for k in pair:
                                if k in owners:
                                    contacts[body].add(owners[k])
                                    moving[body] = owners[k]
            if len(moving) > 1:
                overlap[len(set(moving.values())) > 1] += dt
            detour |= abs(position(sample, probe)[0] - origin) > 100
            previous = sample
        for body, who in contacts.items():
            if (
                math.dist(position(start, body), position(previous, body))
                > cfg["min_delta_mm"] - cfg["tolerance_mm"]
            ):
                if len(who) != 1:
                    raise ValueError("Motion missing unique contact attribution")
                team = next(iter(who))
                budgets[team] -= 1
                by_load[body].add(team)
                count += 1
    if count != case["moves"] or min(budgets.values()) < 0 or any(len(v) < 2 for v in by_load.values()):
        raise ValueError("Shared material motion or budget mismatch")
    if (
        detour != case["detour"]
        or (overlap[False] > 0.2) != case["concurrent"]
        or (overlap[True] > 0.2) != case["cross_team"]
    ):
        raise ValueError(f"Unexpected travel or parallel motion {detour}, {overlap}")
    print(folder.name, count, overlap, detour)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("root", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--case")
    args = parser.parse_args()
    test = json.loads((args.root / "check.json").read_text())
    for name, case in test["variants"].items():
        if args.case and name != args.case:
            continue
        dest = args.output / name
        source = dest / "world"
        variant(args.root, source, case)
        run(args.binary.resolve(), source, dest, case["seed"])
        verify(dest, json.loads((source / "cell.json").read_text()), case, test["probe"])
    if args.case and args.case not in test["variants"]:
        parser.error("Unknown case")
