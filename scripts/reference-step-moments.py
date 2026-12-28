"""Print independent geometric moments for the pinned STEP solid fixtures."""
import json
from pathlib import Path
from typing import Any

from OCP.BRepCheck import BRepCheck_Analyzer
from OCP.BRepGProp import BRepGProp
from OCP.GProp import GProp_GProps
from OCP.IFSelect import IFSelect_RetDone
from OCP.STEPControl import STEPControl_Reader
from OCP.TopAbs import TopAbs_SOLID
from OCP.TopExp import TopExp_Explorer


def reference(path: Path) -> list[dict[str, Any]]:
    """Measure the unit-density centroidal tensor of each solid in world axes."""
    reader = STEPControl_Reader()
    if reader.ReadFile(str(path)) != IFSelect_RetDone or reader.TransferRoots() == 0:
        raise ValueError(f'Cannot transfer {path}')
    shape = reader.OneShape()
    if not BRepCheck_Analyzer(shape).IsValid():
        raise ValueError(f'Invalid reference shape in {path}')
    solids = TopExp_Explorer(shape, TopAbs_SOLID)
    result = []
    while solids.More():
        props = GProp_GProps()
        # OCCT's adaptive Gauss rule handles the explicit planar and cylindrical
        # pcurves without the slow Kronrod refinement of these placements.
        if path.name in {'ap203.step', 'ap242.step'}:
            error = BRepGProp.VolumeProperties_s(solids.Current(), props, 1e-10, True, True)
        else:
            error = BRepGProp.VolumePropertiesGK_s(solids.Current(), props, 1e-11, True, True, True, True)
        if error < 0:
            raise ValueError(f'Integration failed for {path}')
        matrix = props.MatrixOfInertia()
        components = [(1, 1), (2, 2), (3, 3), (1, 2), (1, 3), (2, 3)]
        result.append(dict(volume_mm3=props.Mass(), centroid_mm=props.CentreOfMass().Coord(),
                           inertia_mm5=[matrix.Value(i, j) for i, j in components]))
        solids.Next()
    if not result:
        raise ValueError(f'No solid in {path}')
    return sorted(result, key=lambda body: body['centroid_mm'][0])


if __name__ == '__main__':
    folder = Path(__file__).resolve().parents[1]/'fixtures/step179'
    print(json.dumps({p.name: reference(p) for p in sorted(folder.glob('*.step'))},
                     indent=2, allow_nan=False))
