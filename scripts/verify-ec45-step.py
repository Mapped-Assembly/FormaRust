#!/usr/bin/env python3
"""Independent checks on unmodified browser STEP solids and EC 45 interfaces."""
import argparse
import contextlib
import io
import itertools
import json
import math
import runpy
from pathlib import Path
from typing import Any

from OCP.Bnd import Bnd_Box
from OCP.BRepBndLib import BRepBndLib
from OCP.BRepExtrema import BRepExtrema_DistShapeShape
from OCP.BRepBuilderAPI import BRepBuilderAPI_MakeEdge
from OCP.gp import gp_Pnt
from OCP.IFSelect import IFSelect_RetDone
from OCP.STEPControl import STEPControl_Reader
from OCP.TopAbs import TopAbs_SOLID

PROFILE = runpy.run_path(str(Path(__file__).with_name("verify-profile-step.py")))
RADIAL = runpy.run_path(str(Path(__file__).with_name("verify-radial-step.py")))


def bounds(solid: Any) -> tuple[float, ...]:
    """Measure the exact unmeshed bounding box in model coordinates."""
    box = Bnd_Box()
    BRepBndLib.AddOptimal_s(solid, box, False, False)
    return box.Get()


def check(actual: float, nominal: float) -> None:
    """Compare exchange coordinates, independently of manufacturing tolerances."""
    if not math.isclose(actual, nominal, abs_tol=1e-6):
        raise ValueError((actual, nominal))


def dimensions(parts: dict[str, Any]) -> dict[str, Any]:
    """Check shaft, register, bolt circle, rotor and pole clearance from the transfer."""
    def cylinder(name: str, x: float, y: float, r: float, lo: float, hi: float) -> None:
        """Locate an analytic cylindrical face including its Z limits."""
        target = (x, y, r, lo, hi)
        nearest = min(math.dist(v, target) for v in PROFILE["cylinders"](parts[name]))
        check(nearest, 0)

    cylinder("shaft", 0, 0, 2, -0.7, 33.4)
    cylinder("bell", 0, 0, 21.4, 0.5, 14.9)
    cylinder("pilot", 0, 0, 6, 20.6, 23.5)
    cylinder("flange", 0, 0, 21.6, 16.7, 20.6)
    check(bounds(parts["shaft"])[5] - bounds(parts["flange"])[5], 12.8)
    check(bounds(parts["tab"])[1], -40.5)
    for i in range(3):
        a = math.pi/2 + i*math.tau/3
        cylinder("flange", 11*math.cos(a), 11*math.sin(a), 1.25, 16.7, 20.6)
    # Rotation leaves both distances to the shaft axis invariant. Each tip
    # is a convex extrusion bounded by its circular arc and interior chords.
    axis = BRepBuilderAPI_MakeEdge(gp_Pnt(0, 0, -10), gp_Pnt(0, 0, 50)).Edge()
    inside = []
    for i in range(16):
        dist = BRepExtrema_DistShapeShape(parts[f"pole_{i}"], axis)
        if not dist.IsDone():
            raise ValueError("Pole to axis measurement failed")
        check(dist.Value(), 18.5)
        inside.append(dist.Value())
    tips = []
    for i in range(12):
        cylinder(f"tip_{i}", 0, 0, 18.1, 4.1, 12.7)
        tips.append(max(v[2] for v in PROFILE["cylinders"](parts[f"tip_{i}"])))
    gap = min(inside)-max(tips)
    check(gap, 0.4)
    return dict(bell_od=42.8, shaft_od=4, register_od=12, shaft_projection=12.8,
                flange_od=43.2, mounting_pcd=22, mount_depth=3.9, tab_reach=40.5,
                modeled_pole_to_tip_radial_clearance=round(gap, 8))


def continuity(parts: dict[str, Any]) -> dict[str, Any]:
    """Check actual STEP contacts, including a separate graph of all copper pieces."""
    edges: set[tuple[str, str]] = set()
    electrical: set[tuple[str, str]] = set()

    def join(*names: str, copper: bool = False) -> None:
        """Require physical contact along this chain, in either direction."""
        for a, b in zip(names, names[1:]):
            pair = (min(a, b), max(a, b))
            edges.add(pair)
            if copper:
                electrical.add(pair)

    join("bell", "carrier", "shaft", "bearing_0", "support", "yoke", "root_web")
    join("shaft", "bearing_1", "support", "board", "flange", "pilot", "shield")
    join("board", "bridge", "tab", "header")
    for i in range(2):
        join(f"bearing_{i}", f"track_{i}")
    for i in range(16):
        join("bell", f"pole_{i}")
    for i in range(8):
        join("tab", f"pin_{i}")
    for phase, pin in enumerate((6, 7, 3)):
        join(f"hall_{phase}", "board", f"rail_{phase}")
        join(f"pin_{pin}", f"via_{phase}", f"trace_{phase}", f"riser_{phase}",
             f"rail_{phase}", copper=True)
    for i in range(12):
        phase = (0, 2, 1)[i % 3]
        join("root_web", f"tooth_{i}", f"tip_{i}")
        join(f"tooth_{i}", f"former_{i}")
        join(f"rail_{phase}", f"feed_{i}", f"tap_{i}", f"coil_{i}", "neutral", copper=True)

    copper = {name for link in electrical for name in link} | {f"pin_{i}" for i in range(8)}
    boxes = {name: bounds(parts[name]) for name in copper}
    for a, b in itertools.combinations(sorted(copper), 2):
        if all(boxes[a][i] <= boxes[b][i+3]+1e-6 and boxes[b][i] <= boxes[a][i+3]+1e-6
               for i in range(3)):
            edges.add((a, b))

    visited = {"shaft"}
    graph: dict[str, set[str]] = {name: set() for name in parts}
    for a, b in sorted(edges):
        measure = BRepExtrema_DistShapeShape(parts[a], parts[b])
        if not measure.IsDone():
            raise ValueError(("Cannot measure joint", a, b))
        gap = measure.Value()
        connected = gap < 1e-6
        if a in copper and b in copper:
            if connected != ((a, b) in electrical):
                raise ValueError(("Open or unintended conductor contact", a, b, gap))
        elif not connected:
            raise ValueError(("Missing mechanical seat", a, b, gap))
        if connected:
            graph[a].add(b)
            graph[b].add(a)
    todo = list(visited)
    while todo:
        for neighbor in graph[todo.pop()] - visited:
            visited.add(neighbor)
            todo.append(neighbor)
    if visited != set(parts):
        raise ValueError(("Detached parts", set(parts) - visited))
    return dict(connected_solids=len(visited), checked_conductor_pairs=math.comb(len(copper), 2),
                copper_contacts=len(electrical), branches=12, terminals=24, phases=3,
                contact_tolerance_mm=1e-6)


def main() -> None:
    """Reject discrepancies between the native and browser exports before transfer."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path)
    parser.add_argument("native", type=Path)
    args = parser.parse_args()
    path = args.root / "assembly.step"
    if path.read_bytes() != (args.native / "assembly.step").read_bytes():
        raise ValueError("Native and browser STEP bytes differ")
    output = io.StringIO()
    with contextlib.redirect_stdout(output):
        RADIAL["audit"](args.root)
    report = json.loads(output.getvalue())
    reader = STEPControl_Reader()
    if reader.ReadFile(str(path)) != IFSelect_RetDone or reader.TransferRoots() != 1:
        raise ValueError("Cannot transfer assembly")
    rows = json.loads((args.root / "cad.json").read_text())["parts"]
    parts = dict(zip((r["id"] for r in rows),
                     PROFILE["shapes"](reader.OneShape(), TopAbs_SOLID), strict=True))
    if len(parts) != 129 or len(rows) != len(parts):
        raise ValueError("Missing or duplicate solids")
    report.update(native_identical=True, dimensions_mm=dimensions(parts), continuity=continuity(parts),
                  model_mass_g=sum(r["mass_kg"] for r in rows)*1000)
    print(json.dumps(report, indent=2))


if __name__ == "__main__":
    main()
