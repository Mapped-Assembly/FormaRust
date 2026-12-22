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

CASES = ("boss", "variable", "bore", "junction", "corner", "rail",
         "oblique", "ring-chain", "rail-chain", "ridge", "valley")
TOL = 1e-7


def volume(name: str) -> float:
    """Integrate the removed or added quarter-round sections analytically."""
    area = 1 - math.pi / 4
    moment = 5 / 6 - math.pi / 4
    if name == "oblique":
        angle = math.radians(65)
        # Parallel strips overlap by t²/sin(angle). At height H-r+z
        # the setback t is r-sqrt(r²-z²), leaving corner radius r-t.
        wedge = 1/math.tan(angle/2) - (math.pi-angle)/2
        return (40*30*20*math.sin(angle) - 70*9*area
                + 27*(5/3-math.pi/2)/math.sin(angle) - wedge*9*(20-1))
    if name == "ring-chain":
        # Outer laws 3-cos(theta) and 1.5, plus the original bore.
        return volume("bore") - 2*math.pi*(20*area*(9.5+1.5**2) - moment*(31.5+1.5**3))
    if name == "rail-chain":
        return 60*24*(12+18.5+17.5+14+18 + 17.5 + 18.5 + 14)/8 - 60*area*(52+28)/3
    if name in ("ridge", "valley"):
        # Four-point Gaussian quadrature integrates the degree-six unrounded area.
        total = 0.
        left, right = (.4, -.3) if name == "ridge" else (-.3, .4)
        for x, weight in ((.3399810435848563, .6521451548625461),
                          (.8611363115940526, .3478548451374538)):
            for u in ((1-x)/2, (1+x)/2):
                v = 1-u
                h = 15*v**3+63*v*v*u+51*v*u*u+19*u**3
                y = 10*v**3+42*v*v*u+33*v*u*u+13*u**3
                total += weight*(24*h-left*y*y/2+right*(24-y)**2/2)/2
        # Each signed turn removes r² (tan(turn/2) - turn/2).
        a, b = math.atan(left), math.atan(right)
        for turn, square in ((math.pi/2-a, 4), (a-b, 28/3), (math.pi/2+b, 2.25)):
            total -= square*(math.tan(turn/2)-turn/2)
        return 60*total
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
    if name in ("corner", "oblique"):
        ball, = [s.Sphere() for s in surfaces if s.GetType() == GeomAbs_Sphere]
        errors.append(abs(ball.Radius() - 3))
        assert len(splines) == 3
        for s in splines:
            # The rolling cylinder must meet the sphere at one end and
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
    elif name in ("rail-chain", "ridge", "valley"):
        rounds = [s for s in splines if s.VDegree() == 2]
        assert len(rounds) == (4 if name == "rail-chain" else 3)
        for s in rounds:
            for i in range(17):
                pts = [s.Value(i/16, v) for v in (0., .5, 1.)]
                a, b, c = pts
                x, y, _ = b.Coord()
                u, v = x/60, 1-x/60
                # Circumradius of three points on a transverse section.
                double_area = gp_Vec(a, b).Crossed(gp_Vec(a, c)).Magnitude()
                measured = a.Distance(b)*a.Distance(c)*b.Distance(c)/(2*double_area)
                if name == "rail-chain":
                    expected = 2+4*u if y < 12 else 4-2*u
                    controls = (12, 18.5, 18, 16.875) if x <= 30 else (16.875, 15.75, 14, 18)
                    t = 2*u if x <= 30 else 2*u-1
                    d, e, f = [q-p for p, q in zip(controls, controls[1:])]
                    dh = (d*(1-t)**2+2*e*(1-t)*t+f*t*t)/10
                    dq = left = right = 0.
                    seam = 12.
                else:
                    expected = 2 if y < 6 else 1.5 if y > 18 else 2+2*u
                    left, right = (.4, -.3) if name == "ridge" else (-.3, .4)
                    seam = 10*v**3+42*v*v*u+33*v*u*u+13*u**3
                    dh = (6*v*v-8*v*u+2*u*u)/20
                    dq = (4*v*v-6*v*u+2*u*u)/20
                errors.append(abs(measured-expected))
                for side in (0., 1.):
                    pt, normal = sample(s, i/16, side)
                    slope = left if pt.Y() < seam else right
                    target = (gp_Vec(0, 1, 0) if min(abs(pt.Y()), abs(24-pt.Y())) < TOL
                              else gp_Vec(slope*dq-dh, -slope, 1).Normalized())
                    tangency.append(normal.Crossed(target).Magnitude())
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
        assert len(rounds) == (12 if name == "ring-chain" else 4), name
        outer = name in ("boss", "variable")
        for s in rounds:
            for i in range(17):
                for j in range(9):
                    pt, normal = sample(s, j/8, i/16)
                    x, y, z = pt.Coord()
                    rho = math.hypot(x, y)
                    r = 5-2*x/rho if name == "variable" else 3
                    base = 12
                    if name == "ring-chain":
                        outer = rho > 14
                        if outer:
                            base = 0 if z < 6 else 12
                            r = 1.5 if base == 0 else 3-x/rho
                    center = 20-r if outer else 8+r
                    h = 12+r if name == "junction" else abs(base-r)
                    errors.append(abs(math.hypot(rho-center, z-h)-r))
                    if j in (0, 8):
                        target = gp_Vec(0, 0, 1) if abs(z-base) < TOL else gp_Vec(x/rho, y/rho, 0)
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
