"""Create the independent STEP fixtures with Open CASCADE 7.9 in a test environment."""
from __future__ import annotations

import argparse
from pathlib import Path
import re

from OCP.BRepBuilderAPI import BRepBuilderAPI_MakeEdge, BRepBuilderAPI_MakeFace
from OCP.Geom import Geom_BSplineCurve, Geom_BSplineSurface
from OCP.IFSelect import IFSelect_RetDone
from OCP.STEPControl import STEPControl_AsIs, STEPControl_Reader, STEPControl_Writer
from OCP.TColgp import TColgp_Array1OfPnt, TColgp_Array2OfPnt
from OCP.TColStd import TColStd_Array1OfInteger, TColStd_Array1OfReal
from OCP.TopoDS import TopoDS_Shape
from OCP.gp import gp_Pnt


def export(shape: TopoDS_Shape, path: Path) -> None:
    """Write a fresh STEP graph and normalize the clock and trailing whitespace."""
    writer = STEPControl_Writer()
    if writer.Transfer(shape, STEPControl_AsIs) != IFSelect_RetDone or writer.Write(str(path)) != IFSelect_RetDone:
        raise ValueError(path)
    text = re.sub(r"\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}", "1970-01-01T00:00:00", path.read_text())
    path.write_text("".join(line.rstrip() + "\n" for line in text.splitlines()))


def generate(source: Path, output: Path) -> None:
    """Re-encode four exchanged sheets and construct two independent reference shapes."""
    output.mkdir(parents=True, exist_ok=True)
    for name in ("blade", "loft", "sleeve", "torus"):
        reader = STEPControl_Reader()
        if reader.ReadFile(str(source / f"{name}.step")) != IFSelect_RetDone or reader.TransferRoots() != 1:
            raise ValueError(name)
        export(reader.OneShape(), output / f"{name}.step")

    knots = TColStd_Array1OfReal(1, 2)
    mult = TColStd_Array1OfInteger(1, 2)
    for i in (1, 2):
        knots.SetValue(i, i * 2.)
        mult.SetValue(i, 3)

    poles = TColgp_Array1OfPnt(1, 3)
    weights = TColStd_Array1OfReal(1, 3)
    for i, coord in enumerate(((10, 0, 0), (10, 10, 0), (0, 10, 0)), 1):
        poles.SetValue(i, gp_Pnt(*coord))
        weights.SetValue(i, 0.5**0.5 if i == 2 else 1.)
    curve = Geom_BSplineCurve(poles, weights, knots, mult, 2, False)
    export(BRepBuilderAPI_MakeEdge(curve).Edge(), output / "circle.step")

    net = TColgp_Array2OfPnt(1, 3, 1, 3)
    for i in range(3):
        for j in range(3):
            net.SetValue(i + 1, j + 1, gp_Pnt(16*i, 9*j, 5*i + 3*j + 8*(i == j == 1)))
    surface = Geom_BSplineSurface(net, knots, knots, mult, mult, 2, 2, False, False)
    export(BRepBuilderAPI_MakeFace(surface, 1e-7).Face(), output / "patch.step")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    generate(args.source, args.output)
