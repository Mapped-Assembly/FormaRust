#!/usr/bin/env python3
"""External QA for the untouched Forma PR4 STEP. Never sew, repair or re-export."""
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
from OCP.BRepAdaptor import BRepAdaptor_Surface
from OCP.BRepAlgoAPI import BRepAlgoAPI_Common
from OCP.BRepBndLib import BRepBndLib
from OCP.BRepBuilderAPI import BRepBuilderAPI_Transform
from OCP.BRepGProp import BRepGProp
from OCP.GeomAbs import GeomAbs_Cylinder
from OCP.GProp import GProp_GProps
from OCP.gp import gp_Ax1, gp_Dir, gp_Pnt, gp_Trsf, gp_Vec
from OCP.IFSelect import IFSelect_RetDone
from OCP.STEPControl import STEPControl_Reader
from OCP.TopAbs import TopAbs_FACE, TopAbs_SOLID
from OCP.TopoDS import TopoDS

PROFILE = runpy.run_path(str(Path(__file__).with_name("verify-profile-step.py")))
RADIAL = runpy.run_path(str(Path(__file__).with_name("verify-radial-step.py")))


def bounds(solid: Any) -> Bnd_Box:
    """Get precise bounds without meshing."""
    box = Bnd_Box()
    BRepBndLib.AddOptimal_s(solid, box, False, False)
    return box


def check(actual: tuple[float, ...], expected: tuple[float, ...]) -> None:
    """Compare millimetres with the nominal drawing using an exchange tolerance."""
    if any(abs(a-b) > 1e-6 for a, b in zip(actual, expected, strict=True)):
        raise ValueError((actual, expected))


def dimensions(parts: dict[str, Any]) -> dict[str, Any]:
    """Measure analytic STEP faces relative to the rear plane, RA 11260 p. 6."""
    def cylinder(name: str, x: float, y: float, radius: float, lo: float, hi: float) -> None:
        """Require an actual cylindrical surface at this axis and span."""
        target = (x, y, radius, lo, hi)
        best = min(PROFILE["cylinders"](parts[name]), key=lambda v: math.dist(v, target))
        check(best, target)

    cylinder("rear", 0, 0, 55, 0, 11)
    cylinder("flange", 0, 0, 55, 50, 60)
    cylinder("pilot", 0, 0, 25, 60, 68)
    check(bounds(parts["pilot"]).Get(), (-25, -25, 60, 25, 25, 69))
    cylinder("tip", 0, 0, 7, 90, 95)
    cylinder("shaft", 0, 0, 7, 12, 74)
    key = bounds(parts["key"]).Get()
    check((key[3]-key[0], key[4]+7), (5, 16))
    for a, b in itertools.product((-1, 1), repeat=2):
        d = 31.5 / math.sqrt(2)
        cylinder("flange", d*a, d*b, 2.5, 50, 60)
        cylinder("flange", 28*a, 28*b, 4.8, 50, 60)
    for label, z, r, depth in [("P", 30, 5.9, 12), ("S", 38, 9.5, 14)]:
        part = parts["boss_" + label]
        for face in PROFILE["shapes"](part, TopAbs_FACE):
            surface = BRepAdaptor_Surface(TopoDS.Face_s(face))
            if surface.GetType() == GeomAbs_Cylinder:
                c = surface.Cylinder()
                check((abs(c.Axis().Direction().Y()), c.Location().X(), c.Location().Z(),
                       c.Radius()), (1, 0, z, r))
                break
        else:
            raise ValueError("Missing port " + label)
        plane = 4 if label == "P" else 1
        check((abs(bounds(part).Get()[plane] - bounds(parts["seat_" + label]).Get()[plane]),), (depth,))
    return dict(case_od=110, flange_z=60, pilot_od=50, pilot_z=69, shaft_od=14, projection=26,
                key_width=5, keyed_height=16, mount_pitch_diameter=63, fastener_square=56,
                pressure_z=30, suction_z=38, pressure_depth=12, suction_depth=14)


def sweep(parts: dict[str, Any]) -> int:
    """Check the ideal constraint geometry every 30 degrees, including all dead centers."""
    booleans = 0
    for deg in range(30, 360, 30):
        rotation = gp_Trsf()
        rotation.SetRotation(gp_Ax1(gp_Pnt(), gp_Dir(0, 0, 1)), math.radians(deg))
        moved = dict(parts)
        for name in ("shaft", "key_seat", "key", "tip", "eccentric", "race"):
            moved[name] = BRepBuilderAPI_Transform(parts[name], rotation).Shape()
        for i, phase in enumerate((90, 210, 330)):
            a = math.radians(phase)
            e = 210 / (32*math.pi)
            delta = e * (math.cos(math.radians(deg-phase)) - math.cos(a))
            shift = gp_Trsf()
            shift.SetTranslation(gp_Vec(delta*math.cos(a), delta*math.sin(a), 0))
            for name in (f"piston_{i}", f"shoe_{i}"):
                moved[name] = BRepBuilderAPI_Transform(parts[name], shift).Shape()
        boxes = {name: bounds(s) for name, s in moved.items()}
        for a, b in itertools.combinations(moved, 2):
            if moved[a] is parts[a] and moved[b] is parts[b]:
                continue
            if boxes[a].IsOut(boxes[b]):
                continue
            common = BRepAlgoAPI_Common(moved[a], moved[b])
            if not common.IsDone():
                raise ValueError((deg, a, b, "Failed intersection"))
            g = GProp_GProps()
            BRepGProp.VolumeProperties_s(common.Shape(), g, 1e-10, True, False)
            if abs(g.Mass()) > 1e-6:
                raise ValueError((deg, a, b, g.Mass()))
            booleans += 1
    return booleans


def main() -> None:
    """Run the shared topology and inertia audit before measuring interfaces."""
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
    records = json.loads((args.root / "cad.json").read_text())["parts"]
    parts = dict(zip((r["id"] for r in records),
                     PROFILE["shapes"](reader.OneShape(), TopAbs_SOLID), strict=True))
    if len(parts) != 40:
        raise ValueError("Missing or duplicate solids")
    report.update(native_identical=True, interfaces_mm=dimensions(parts),
                  additional_sweep_booleans=sweep(parts), poses=12, interference_limit_mm3=1e-6)
    print(json.dumps(report, indent=2))


if __name__ == "__main__":
    main()
