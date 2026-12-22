#!/usr/bin/env python3
"""Independent checks on unmodified browser STEP solids and EC 45 interfaces."""
import argparse
import contextlib
import io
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
    if len(parts) != 162 or len(rows) != len(parts):
        raise ValueError("Missing or duplicate solids")
    report.update(native_identical=True, dimensions_mm=dimensions(parts),
                  model_mass_g=sum(r["mass_kg"] for r in rows)*1000)
    print(json.dumps(report, indent=2))


if __name__ == "__main__":
    main()
