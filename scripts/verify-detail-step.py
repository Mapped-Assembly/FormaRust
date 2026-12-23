"""Read the six workbench STEP files with OpenCascade independently of FormaRust."""

import argparse
import math
from pathlib import Path

from OCP.BRep import BRep_Tool
from OCP.BRepCheck import BRepCheck_Analyzer
from OCP.BRepGProp import BRepGProp
from OCP.GProp import GProp_GProps
from OCP.IFSelect import IFSelect_RetDone
from OCP.STEPControl import STEPControl_Reader
from OCP.TopAbs import TopAbs_SHELL, TopAbs_SOLID
from OCP.TopExp import TopExp_Explorer


def check(path: Path, expected: float) -> None:
    """Require one closed, valid solid at the analytical volume in cubic millimeters."""
    reader = STEPControl_Reader()
    assert reader.ReadFile(str(path)) == IFSelect_RetDone
    assert reader.TransferRoots() == 1
    shape = reader.OneShape()
    assert BRepCheck_Analyzer(shape).IsValid(), path
    for kind in (TopAbs_SOLID, TopAbs_SHELL):
        parts = TopExp_Explorer(shape, kind)
        assert parts.More(), path
        if kind == TopAbs_SHELL:
            assert BRep_Tool.IsClosed_s(parts.Current()), path
        parts.Next()
        assert not parts.More(), path
    props = GProp_GProps()
    BRepGProp.VolumeProperties_s(shape, props)
    assert math.isclose(props.Mass(), expected, rel_tol=1e-7), (path, props.Mass(), expected)
    print(path.name, props.Mass(), "mm³")


def main() -> None:
    """Compute reference volumes from fixture dimensions before and after regeneration."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path)
    folder = parser.parse_args().directory
    for suffix, depth, radius in [("", 2, 12), ("-edit", 3, 15)]:
        check(folder / f"cover{suffix}.step", 80 * 50 * 6 - 4 * 50 * depth)
        for name, length, delta in [("engraving", 3, -1.5), ("grip", 18, 1.5)]:
            volume = math.pi * (radius**2 * (60 - length) + (radius + delta)**2 * length)
            check(folder / f"{name}{suffix}.step", volume)


if __name__ == "__main__":
    main()
