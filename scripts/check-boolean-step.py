"""Independent STEP audit, run only in a separate cadquery-ocp test environment."""
import argparse
import json
import math
from functools import lru_cache
import re
from collections import defaultdict
from pathlib import Path
from typing import Any

from OCP.BRepAlgoAPI import BRepAlgoAPI_Common, BRepAlgoAPI_Cut, BRepAlgoAPI_Fuse
from OCP.BRepCheck import BRepCheck_Analyzer
from OCP.BRepGProp import BRepGProp
from OCP.BRepPrimAPI import BRepPrimAPI_MakeBox, BRepPrimAPI_MakeCylinder
from OCP.GProp import GProp_GProps
from OCP.IFSelect import IFSelect_RetDone
from OCP.STEPControl import STEPControl_Reader
from OCP.TopAbs import TopAbs_SOLID
from OCP.TopExp import TopExp_Explorer
from OCP.TopoDS import TopoDS_Shape
from OCP.gp import gp_Ax2, gp_Dir, gp_Pnt


def mass(shape: TopoDS_Shape) -> float:
    """Compute signed volume, rejecting inverted or invalid solids."""
    assert BRepCheck_Analyzer(shape).IsValid()
    props = GProp_GProps()
    BRepGProp.VolumeProperties_s(shape, props, 1e-9)
    assert props.Mass() > 0
    return props.Mass()


def cylinder(r: float, h: float, angle: float = 0, y: float = 0, z: float = 0) -> TopoDS_Shape:
    """Build reference stock independently of the Forma document."""
    a = math.radians(angle)
    axis = gp_Dir(math.sin(a), 0, math.cos(a))
    p = gp_Pnt(-axis.X()*h/2, y, z-axis.Z()*h/2)
    return BRepPrimAPI_MakeCylinder(gp_Ax2(p, axis), r, h).Shape()


def tool(r: float, pitch: float, yaw: float, center: tuple[float, float, float]) -> TopoDS_Shape:
    """Construct a separate reference cylinder from its direction vector."""
    a, b = math.radians(pitch), math.radians(yaw)
    direction = (math.cos(b)*math.sin(a), math.sin(b)*math.sin(a), math.cos(a))
    base = gp_Pnt(*(c-50*d for c, d in zip(center, direction)))
    return BRepPrimAPI_MakeCylinder(gp_Ax2(base, gp_Dir(*direction)), r, 100).Shape()


@lru_cache
def external(key: str) -> float:
    """Compare non-elementary intersections against independently constructed parts."""
    if key == "slot-wall":
        billet = BRepPrimAPI_MakeBox(gp_Pnt(-30, -22, -12), 60, 44, 24).Shape()
        slot = BRepPrimAPI_MakeBox(gp_Pnt(-10, -2, -14), 20, 26, 28).Shape()
        fork = BRepAlgoAPI_Cut(billet, slot).Shape()
        fork = BRepAlgoAPI_Cut(fork, cylinder(10, 28, y=-2)).Shape()
        return mass(BRepAlgoAPI_Cut(fork, cylinder(4, 100, 82, -8)).Shape())
    if key in ("block", "rounded", "edited"):
        stock = BRepPrimAPI_MakeBox(gp_Pnt(-30, -22, -20), 60, 44, 40).Shape()
        for bore in (cylinder(10, 100), cylinder(8, 100, 90),
                     tool(7 if key == "edited" else 6, 90, 90, (0, 0, 0))):
            stock = BRepAlgoAPI_Cut(stock, bore).Shape()
        # These corner blends never overlap the through bores.
        return mass(stock) - (0 if key == "block" else 40*6**2*(4-math.pi))
    if key.startswith(("unequal-", "offset-")):
        op = {"cut": BRepAlgoAPI_Cut, "union": BRepAlgoAPI_Fuse,
              "intersect": BRepAlgoAPI_Common}[key.split("-")[1]]
        left = op(cylinder(13, 100), cylinder(8, 100, 90)).Shape()
        branch = tool(6, 68, 71, (3, 2, 4)) if key.startswith("offset") else tool(6, 90, 90, (0, 0, 0))
        return mass(op(left, branch).Shape())
    if key == "tube":
        tube = BRepAlgoAPI_Cut(cylinder(16, 80), cylinder(10, 90)).Shape()
        return mass(BRepAlgoAPI_Cut(tube, cylinder(6, 100, 37)).Shape())
    if key == "cross":
        stock = BRepAlgoAPI_Cut(cylinder(10, 100), cylinder(6, 100, 90)).Shape()
        return mass(BRepAlgoAPI_Cut(stock, cylinder(3, 100, 37, z=19)).Shape())
    if key == "short":
        return mass(BRepAlgoAPI_Common(cylinder(10, 24), cylinder(10, 24, 37)).Shape())
    op = {"skew-cut": BRepAlgoAPI_Cut, "skew-union": BRepAlgoAPI_Fuse,
          "skew-intersect": BRepAlgoAPI_Common}[key]
    return mass(op(cylinder(10, 100), cylinder(8, 100, 47, 3)).Shape())


def trim_error(shape: TopoDS_Shape) -> float:
    """Sample each trim on each incident face in an independent surface evaluator."""
    from OCP.BRep import BRep_Tool
    from OCP.BRepAdaptor import BRepAdaptor_Curve
    from OCP.GeomAPI import GeomAPI_ProjectPointOnSurf
    from OCP.GeomAbs import GeomAbs_BSplineCurve
    from OCP.TopAbs import TopAbs_EDGE, TopAbs_FACE
    from OCP.TopoDS import TopoDS

    faces = TopExp_Explorer(shape, TopAbs_FACE)
    worst = 0.0
    checks = 0
    while faces.More():
        face = TopoDS.Face_s(faces.Current())
        surface = BRep_Tool.Surface_s(face)
        edges = TopExp_Explorer(face, TopAbs_EDGE)
        while edges.More():
            edge = BRepAdaptor_Curve(TopoDS.Edge_s(edges.Current()))
            if edge.GetType() == GeomAbs_BSplineCurve:
                projection = GeomAPI_ProjectPointOnSurf()
                projection.Init(surface, *surface.Bounds(), 1e-10)
                for i in range(65):
                    t = edge.FirstParameter() + (edge.LastParameter()-edge.FirstParameter())*i/64
                    projection.Perform(edge.Value(t))
                    assert projection.NbPoints() > 0
                    worst = max(worst, projection.LowerDistance())
                    checks += 1
            edges.Next()
        faces.Next()
    assert checks >= 2*4*65 and worst <= 1e-6, (checks, worst)
    return worst


def verify(path: Path, count: int, expected: float, rel: float) -> dict[str, Any]:
    """Check the raw edge uses before the STEP reader can heal anything."""
    text = path.read_text()
    edges = re.findall(r"#(\d+)=EDGE_CURVE\(", text)
    uses: dict[str, list[str]] = defaultdict(list)
    for edge, direction in re.findall(r"ORIENTED_EDGE\('',\*,\*,#(\d+),\.([TF])\.\)", text):
        uses[edge].append(direction)
    assert edges and set(uses) == set(edges)
    assert all(sorted(uses[e]) == ["F", "T"] for e in edges)
    roof = "RATIONAL_B_SPLINE_SURFACE" in text
    assert roof or ("CYLINDRICAL_SURFACE" in text and ("Feature " in text or path.name.startswith(("parallel-", "folded."))))
    reader = STEPControl_Reader()
    assert reader.ReadFile(str(path)) == IFSelect_RetDone
    assert reader.TransferRoots() > 0
    shape = reader.OneShape()
    assert BRepCheck_Analyzer(shape).IsValid(), path
    solids = TopExp_Explorer(shape, TopAbs_SOLID)
    volumes = []
    while solids.More():
        volumes.append(mass(solids.Current()))
        solids.Next()
    assert len(volumes) == count, path
    v = sum(volumes)
    assert math.isclose(v, expected, rel_tol=rel), (path, v, expected)
    if roof and "B_SPLINE_CURVE_WITH_KNOTS" in text:
        sheets = 4 if path.name.startswith("wrapped.") else 1 if path.name.startswith("wall") else 2
        assert text.count("RATIONAL_B_SPLINE_SURFACE") == sheets
        return dict(volume=v, paired_edges=len(edges), max_sampled_gap_mm=trim_error(shape))
    return dict(volume=v, paired_edges=len(edges))


def roof_reference(out: Path, key: str) -> float:
    """Solve the Boolean independently on the two original untrimmed roofs."""
    nodes = json.loads((out/f"{key}.json").read_text())["nodes"]
    shapes = []
    for node in nodes[:2]:
        reader = STEPControl_Reader()
        path = out/f"{key}-operand{node['id']}.step"
        assert reader.ReadFile(str(path)) == IFSelect_RetDone and reader.TransferRoots() > 0
        shape = reader.OneShape()
        assert BRepCheck_Analyzer(shape).IsValid()
        shapes.append(shape)
    op = {"cut": BRepAlgoAPI_Cut, "union": BRepAlgoAPI_Fuse,
          "intersect": BRepAlgoAPI_Common}[nodes[-1]["feature"]["mode"]]
    operation = op(*shapes)
    assert operation.IsDone()
    return mass(operation.Shape())


def main() -> None:
    """Require both exports to agree with a reference fixed outside Forma."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("out", type=Path)
    out = parser.parse_args().out
    if not __debug__:
        raise ValueError("Enable assertions")
    report = json.loads((out/"native-wasm.json").read_text())
    tolerance = report["limits"]["step_relative"]
    for key, row in report["cases"].items():
        print(key, flush=True)
        expected = row["reference"]
        if expected is None and "spline_edit_undo_identical" in report:
            expected = roof_reference(out, key)
            row["reference"] = expected
            row["reference_source"] = "independent OCCT Boolean on untrimmed operands"
        if expected is None:
            name, _, scale = key.partition("_x")
            expected = external(name)*float(scale or 1)**3
            row["reference"] = expected
            row["reference_source"] = "independent OCCT construction"
        for platform, suffix in [("native", ".native.step"), ("wasm", ".step")]:
            assert math.isclose(row[platform], expected, rel_tol=tolerance), (key, row, expected)
            row[platform+"_step"] = verify(out/(key+suffix), row["solids"], expected, tolerance)
    if "spline_edit_undo_identical" in report:
        for name, ref in [("Spline-Pair", report["cases"]["weighted"]["reference"]),
                          ("Spline-Cut", report["cases"]["weighted-cut"]["reference"])]:
            report[name] = verify(out/(name+".step"), 1, ref, tolerance)
        (out/"results.json").write_text(json.dumps(report, indent=2)+"\n")
        return
    for mode, file, count in (("cut", "Clevis", 1), ("intersect", "Pin-Intersection", 2)):
        ref = report["cases"][f"clevis-{mode}-1"]["reference"]
        report[file] = verify(out/(file+".step"), count, ref, tolerance)
    report["demo"] = verify(out/"Manifold.step", 1, report["cases"]["tube"]["reference"], tolerance)
    report["three_axis"] = verify(out/"Three-Axis-Block.step", 1, external("rounded"), tolerance)
    report["edited_axis"] = verify(out/"rebuilt.step", 1, external("edited"), tolerance)
    (out/"results.json").write_text(json.dumps(report, indent=2)+"\n")


if __name__ == "__main__":
    main()
