"""Reopen exported geometry with an independent STEP kernel (cadquery-ocp)."""
import sys
from math import pi, sin
from pathlib import Path

from OCP.BRepCheck import BRepCheck_Analyzer
from OCP.BRepGProp import BRepGProp
from OCP.GProp import GProp_GProps
from OCP.IFSelect import IFSelect_RetDone
from OCP.STEPControl import STEPControl_Reader
from OCP.TopAbs import TopAbs_FACE, TopAbs_SOLID
from OCP.TopExp import TopExp_Explorer


def side_opening() -> float:
    """Integrate the part of the rotating square to the left of x=40."""
    # Each section has half-edge vectors (p,q) and (-q,p). The wall
    # lies 5 mm right of the centre. It clips a strip or a single corner.
    steps = 12000
    total = 0.0
    for i in range(steps):
        t = .2 + .6*(i+.5)/steps
        p, q = 8*(1-.2*t), 4.8*t
        r2 = p*p + q*q
        if p-q >= 5:
            total += 2*r2*(1+5/p)
        else:
            total += 4*r2 - (p+q-5)**2*r2/(2*p*q)
    return 3*total/steps


def verify(path: Path) -> None:
    """Require valid topology and the expected number of connected solids."""
    reader = STEPControl_Reader()
    assert reader.ReadFile(str(path)) == IFSelect_RetDone, path
    assert reader.TransferRoots() > 0, path
    shape = reader.OneShape()
    assert TopExp_Explorer(shape, TopAbs_FACE).More(), path
    assert BRepCheck_Analyzer(shape).IsValid(), path
    solids = TopExp_Explorer(shape, TopAbs_SOLID)
    count = 0
    while solids.More():
        count += 1
        solids.Next()
    key = path.name.split(".")[0]
    expected = {"split": 2, "sleeve": 0, "torus": 0}.get(key, 1)
    assert count == expected, (path, count)
    # Removed volume from area integration, independent of triangulation.
    removed = {"conical": 129*pi, "curved": 75*pi, "elbow": 576,
               "twist": 3*256*.912, "paired": 204*pi, "breakout": 482.16,
               "blind_conical": 386*pi/3, "blind_curved": 50*pi,
               "blind_twist": 1280*(.4-.2*.4**2+.4*.4**3/3),
               "side_twist": side_opening(),
               "prism": 864*sin(pi/8), "recovered": 108*pi}
    if key in removed:
        props = GProp_GProps()
        BRepGProp.VolumeProperties_s(shape, props, 1e-9)
        error = abs(props.Mass() - (12000 - removed[key]))
        assert error < 1e-4, (path, props.Mass(), error)
    print(path.name, count, "solids")


if __name__ == "__main__":
    files = sorted(Path(sys.argv[1]).glob("*.step"))
    assert files
    for file in files:
        verify(file)
