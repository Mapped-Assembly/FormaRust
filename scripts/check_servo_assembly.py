"""Run the physical fixture twice and ablate a load-bearing contact."""

from __future__ import annotations

import argparse
import json
import shutil
import xml.etree.ElementTree as ET
from pathlib import Path

from servo_assembly import run


def check(binary: Path, root: Path, output: Path) -> None:
    """Require repeatable completion, preserved components and a causal failure."""
    test = json.loads((root / "check.json").read_text())
    units = json.loads((root / "cell.json").read_text())["units"]
    routes = set()
    for seed in (0, 1):
        result = run(binary, root, output / str(seed), seed)
        if not result["passed"] or list(map(sorted, result["lots"].values())) != [sorted(units.values())]:
            raise ValueError(result)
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
