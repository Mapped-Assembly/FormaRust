"""Check STEP topology and independently integrate the four section fixtures."""
from math import pi
from pathlib import Path
from sys import argv

from OCP.BRepCheck import BRepCheck_Analyzer
from OCP.BRepGProp import BRepGProp
from OCP.GProp import GProp_GProps
from OCP.IFSelect import IFSelect_RetDone
from OCP.STEPControl import STEPControl_Reader
from OCP.TopAbs import TopAbs_SHELL, TopAbs_SOLID
from OCP.TopExp import TopExp_Explorer
from OCP.TopoDS import TopoDS_Shape


def corners() -> float:
    """Integrate the inset section A - Pd + pi*d² along both 2 mm rims."""
    radii = [2, 3, 4, 5, 3, 4]
    signed = sum(r*r for r in radii) - 2*radii[4]**2
    area = 44*32 - 18*18 - (1-pi/4)*signed
    perimeter = 152 - (2-pi/2)*sum(radii)
    return 16*area - 2*perimeter*(4-pi) + 2*pi*(40/3-4*pi)


EXPECTED = {
    "boss": 12000 + 93*pi,
    "void": 40000 - 5*256*(1-.4/6),
    "corners": corners(),
    "tilted": 12000 - 3*pi*6**2/.8,
}


def verify(path: Path, expected: float) -> None:
    """Require one valid solid, the expected shell count and physical volume."""
    reader = STEPControl_Reader()
    assert reader.ReadFile(str(path)) == IFSelect_RetDone
    assert reader.TransferRoots() > 0
    shape: TopoDS_Shape = reader.OneShape()
    assert BRepCheck_Analyzer(shape).IsValid(), path
    for kind, count in [(TopAbs_SOLID, 1), (TopAbs_SHELL, 2 if path.stem.startswith('void.') else 1)]:
        objects = TopExp_Explorer(shape, kind)
        while objects.More():
            count -= 1
            objects.Next()
        assert count == 0, path
    props = GProp_GProps()
    BRepGProp.VolumeProperties_s(shape, props, 1e-12)
    print(path.name, props.Mass(), expected, flush=True)
    assert abs(props.Mass()-expected) < 1e-4, path


if __name__ == "__main__":
    for host in argv[2:] or ["native", "web"]:
        for name, volume in EXPECTED.items():
            verify(Path(argv[1])/f"{name}.{host}.step", volume)
