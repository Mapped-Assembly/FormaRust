"""Independently check the AP214 sheets with OCCT in a test-only environment."""
from __future__ import annotations

import argparse
import json
import math
from pathlib import Path
from typing import Any, Iterator

from OCP.BRep import BRep_Tool
from OCP.BRepAdaptor import BRepAdaptor_Curve, BRepAdaptor_Surface
from OCP.BRepCheck import BRepCheck_Analyzer
from OCP.GeomAbs import GeomAbs_BSplineSurface
from OCP.IFSelect import IFSelect_RetDone
from OCP.STEPControl import STEPControl_Reader
from OCP.TopAbs import TopAbs_EDGE, TopAbs_FACE, TopAbs_WIRE
from OCP.TopExp import TopExp_Explorer
from OCP.TopoDS import TopoDS
from OCP.gp import gp_Pnt, gp_Vec

GRID = 32
TOL = 1e-8
NETS = Path(__file__).resolve().parents[1] / "fixtures" / "surface177"
CASES = ("blade", "loft", "sleeve", "torus")


def shapes(shape: Any, kind: Any) -> Iterator[Any]:
    """Traverse one topology level with the independent STEP reader."""
    it = TopExp_Explorer(shape, kind)
    while it.More():
        yield it.Current()
        it.Next()


def basis(t: float, cyclic: bool) -> list[tuple[int, float]]:
    """Explicit quadratic Bernstein or uniform cubic cardinal basis."""
    if not cyclic:
        return list(enumerate([(1-t)**2, 2*t*(1-t), t*t]))
    span = math.floor(8*t)
    x = t*8 - span
    weights = [(1-x)**3, 4-6*x*x+3*x**3, 1+3*x+3*x*x-3*x**3, x**3]
    return [((span+i) % 8, w/6) for i, w in enumerate(weights)]


def point(case: str, sheet: dict[str, Any], u: float, v: float) -> gp_Pnt:
    """Evaluate analytic blade/loft equations and weighted uniform rings."""
    if case == "blade":
        # Rational span coordinate, cambered quadratic chord, linearly twisted sections.
        r = (u*u + 0.75*u*(1-u)) / (1 - 0.5*u*(1-u))
        return gp_Pnt(80*r, (12-6*r)*(2*v-1), 16*r+3*(2*r-1)*(2*v-1)+8*v*(1-v))
    if case == "loft":
        return gp_Pnt(40*u, 30*v, 8+4*u+2*v+88*u*(1-u)*v*(1-v))
    if case == "sleeve":
        u += 0.125  # Exchange relocates the seam one span away from the cut.
    xyz = [0., 0., 0.]
    total = 0.
    for i, a in basis(u, True):
        for j, b in basis(v, case == "torus"):
            pole = sheet["net"][i][j]
            w = a*b*pole[3]
            total += w
            for k in range(3):
                xyz[k] += pole[k]*w
    return gp_Pnt(*(x/total for x in xyz))


def audit(path: Path, name: str) -> dict[str, Any]:
    """Check geometry, oriented surface frames, topology and 3D and UV edge agreement."""
    sheet = json.loads((NETS / f"{name}.json").read_text())["nodes"][0]["feature"]["surface"]
    reader = STEPControl_Reader()
    assert reader.ReadFile(str(path)) == IFSelect_RetDone and reader.TransferRoots() == 1
    shape = reader.OneShape()
    assert BRepCheck_Analyzer(shape).IsValid()
    face, = shapes(shape, TopAbs_FACE)
    face = TopoDS.Face_s(face)
    surface = BRepAdaptor_Surface(face)
    assert surface.GetType() == GeomAbs_BSplineSurface
    assert (surface.IsUPeriodic(), surface.IsVPeriodic()) == (name in ("sleeve", "torus"), name == "torus")
    assert len(list(shapes(face, TopAbs_WIRE))) == 1 + len(sheet["trims"])
    distance = normal = error3 = error2 = 0.
    h = 1e-5

    def ref(u: float, v: float) -> gp_Pnt:
        """Return the reference position in the exported chart."""
        return point(name, sheet, u, v)

    for i in range(GRID+1):
        for j in range(GRID+1):
            u, v = i / GRID, j / GRID
            x, a, b = gp_Pnt(), gp_Vec(), gp_Vec()
            surface.D1(u, v, x, a, b)
            du = gp_Vec(ref(u-h, v), ref(u+h, v))
            dv = gp_Vec(ref(u, v-h), ref(u, v+h))
            delta = a.Crossed(b).Normalized().Subtracted(du.Crossed(dv).Normalized()).Magnitude()
            assert math.isfinite(delta) and math.isfinite(x.Distance(ref(u, v)))
            distance = max(distance, x.Distance(ref(u, v)))
            normal = max(normal, delta)
    edges = list(shapes(face, TopAbs_EDGE))
    points = sheet["trims"][0]["points"] if sheet["trims"] else []
    assert len(edges) == 4 + len(points)
    for i, edge in enumerate(edges):
        edge = TopoDS.Edge_s(edge)
        pc = BRep_Tool.CurveOnSurface_s(edge, face, 0., 0.)
        spatial = BRepAdaptor_Curve(edge)
        for j in range(GRID+1):
            t = j / GRID
            uv = pc.Value(t).Coord()
            err = spatial.Value(t).Distance(ref(*uv))
            assert math.isfinite(err)
            error3 = max(error3, err)
            if i < 4:
                continue
            k = i - 4
            if name == "blade":
                err = abs(math.hypot((uv[0]-.75)/.1, (uv[1]-.5)/.2)-1)
            else:
                a, b = points[k], points[(k+1) % len(points)]
                expected = [(1-t)*x+t*y for x, y in zip(a, b)]
                if name == "sleeve":
                    expected[0] -= .125
                err = math.dist(uv, expected)
            assert math.isfinite(err)
            error2 = max(error2, err)
    assert max(distance, normal, error3, error2) < TOL, (name, distance, normal, error3, error2)
    return dict(case=name, surface_samples=(GRID+1)**2, edge_samples=len(edges)*(GRID+1),
                max_position_mm=distance, max_normal_difference=normal, max_edge_mm=error3,
                max_trim_residual=error2, valid=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path)
    args = parser.parse_args()
    if not __debug__:
        raise ValueError("Enable assertions")
    print(json.dumps([audit(args.directory / f"{name}.step", name) for name in CASES], indent=2))
