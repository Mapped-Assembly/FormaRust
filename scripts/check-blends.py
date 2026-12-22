"""Read the exported blends in isolated Open CASCADE and compare analytic references."""
from __future__ import annotations

import argparse
import json
import math
from pathlib import Path
from typing import Any, Iterator

from OCP.BRepAdaptor import BRepAdaptor_Surface
from OCP.BRepAlgoAPI import BRepAlgoAPI_Check
from OCP.BRepCheck import BRepCheck_Analyzer
from OCP.BRepGProp import BRepGProp
from OCP.GeomAbs import GeomAbs_BSplineSurface, GeomAbs_Sphere
from OCP.GProp import GProp_GProps
from OCP.IFSelect import IFSelect_RetDone
from OCP.STEPControl import STEPControl_Reader
from OCP.TopAbs import TopAbs_FACE, TopAbs_SOLID
from OCP.TopExp import TopExp_Explorer
from OCP.TopoDS import TopoDS
from OCP.gp import gp_Pnt, gp_Vec

CASES = ("boss", "variable", "bore", "junction", "corner", "rail")
TOL = 1e-7


def volume(name: str) -> float:
    """Integrate the removed or added quarter-round sections analytically."""
    area = 1 - math.pi / 4
    moment = 5 / 6 - math.pi / 4
    if name == "rail":
        return 60 * 24 * (12 + 25 + 10 + 18) / 4 - 60 * area * (4 + 12 + 36) / 3
    if name == "corner":
        return 40*30*20 - (40+30+20-9)*9*area - 27*(1-math.pi/6)
    # Angular means of r² and r³ for r = 5 - 2 cos(theta).
    square, cube = (27, 155) if name == "variable" else (9, 27)
    base = 20**2 * 12
    if name in ("boss", "variable"):
        return math.pi * (base - 2 * (20 * area * square - moment * cube))
    sign, length = (-1, 12) if name == "bore" else (1, 10)
    return math.pi * (base + sign * (8**2 * length + 2*(8*area*square + moment*cube)))


def traverse(shape: Any, kind: Any) -> Iterator[Any]:
    """Enumerate OCCT subshapes of one type."""
    it = TopExp_Explorer(shape, kind)
    while it.More():
        yield it.Current()
        it.Next()


def sample(surface: BRepAdaptor_Surface, u: float, v: float) -> tuple[gp_Pnt, gp_Vec]:
    """Evaluate the exchanged surface and its geometric normal."""
    pt, du, dv = gp_Pnt(), gp_Vec(), gp_Vec()
    surface.D1(u, v, pt, du, dv)
    return pt, du.Crossed(dv).Normalized()


def check(path: Path, name: str) -> dict[str, Any]:
    """Check one closed solid, self-intersections, radius laws and tangent contacts."""
    reader = STEPControl_Reader()
    assert reader.ReadFile(str(path)) == IFSelect_RetDone and reader.TransferRoots() == 1
    shape = reader.OneShape()
    solid, = traverse(shape, TopAbs_SOLID)
    assert BRepCheck_Analyzer(solid).IsValid(), name
    assert BRepAlgoAPI_Check(solid, True, True).IsValid(), name
    props = GProp_GProps()
    BRepGProp.VolumeProperties_s(solid, props, 1e-10)
    relative = abs(props.Mass() / volume(name) - 1)
    assert relative < TOL, (name, props.Mass(), volume(name))
    surfaces = [BRepAdaptor_Surface(TopoDS.Face_s(face)) for face in traverse(solid, TopAbs_FACE)]
    splines = [s for s in surfaces if s.GetType() == GeomAbs_BSplineSurface]
    errors: list[float] = []
    tangency: list[float] = []
    if name == "corner":
        ball, = [s.Sphere() for s in surfaces if s.GetType() == GeomAbs_Sphere]
        errors.append(abs(ball.Radius() - 3))
        assert len(splines) == 3
        for s in splines:
            # The rolling cylinder must meet the octant at one end and
            # be tangent to the same two planes along the entire span.
            u = min((0., 1.), key=lambda t: s.Value(t, 0).Distance(ball.Location()))
            for j in range(17):
                pt, normal = sample(s, u, j/16)
                radial = gp_Vec(ball.Location(), pt)
                errors.append(abs(radial.Magnitude()-3))
                tangency.append(normal.Crossed(radial.Normalized()).Magnitude())
                for side in (0., 1.):
                    tangent = sample(s, j/16, side)[1]
                    tangency.append(tangent.Crossed(sample(s, u, side)[1]).Magnitude())
    elif name == "rail":
        s, = [s for s in splines if s.VDegree() == 2]
        for i in range(17):
            for j in range(9):
                pt, normal = sample(s, i/16, j/8)
                x, y, z = pt.Coord()
                u, v = x/60, 1-x/60
                h = 12*v**3 + 75*v*v*u + 30*v*u*u + 18*u**3
                r = 2 + 4*u
                errors.append(abs(math.hypot(y-r, z-h+r)-r))
                if j == 0:
                    slope = (39*v*v - 90*v*u + 24*u*u)/60
                    tangency.append(normal.Crossed(gp_Vec(-slope, 0, 1).Normalized()).Magnitude())
                elif j == 8:
                    tangency.append(normal.Crossed(gp_Vec(0, 1, 0)).Magnitude())
    else:
        rounds = [s for s in splines if s.UDegree() == 2 and s.VDegree() >= 2]
        assert len(rounds) == 4, name
        outer = name in ("boss", "variable")
        for s in rounds:
            for i in range(17):
                for j in range(9):
                    pt, normal = sample(s, j/8, i/16)
                    x, y, z = pt.Coord()
                    rho = math.hypot(x, y)
                    r = 5-2*x/rho if name == "variable" else 3
                    center = 20-r if outer else 8+r
                    h = 12+r if name == "junction" else 12-r
                    errors.append(abs(math.hypot(rho-center, z-h)-r))
                    if j in (0, 8):
                        target = gp_Vec(0, 0, 1) if abs(z-12) < TOL else gp_Vec(x/rho, y/rho, 0)
                        tangency.append(normal.Crossed(target).Magnitude())
    assert all(math.isfinite(x) and x < TOL for x in errors+tangency), (name, max(errors), max(tangency))
    return dict(case=name, valid_solid=True, self_intersection_check=True, faces=len(surfaces),
                volume_mm3=props.Mass(), relative_volume_error=relative,
                radius_samples=len(errors), max_radius_error_mm=max(errors),
                tangent_samples=len(tangency), max_tangent_sine=max(tangency))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path)
    args = parser.parse_args()
    if not __debug__:
        raise ValueError("Run with assertions enabled")
    print(json.dumps([check(args.directory / f"{n}.step", n) for n in CASES], indent=2))
