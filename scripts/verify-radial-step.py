#!/usr/bin/env python3
"""Check the untouched home STEP with an independent kernel, outside the runtime."""
import hashlib
import json
import math
import runpy
import sys
from itertools import combinations
from pathlib import Path
from typing import Any

import OCP
from OCP.Bnd import Bnd_Box
from OCP.BRep import BRep_Tool
from OCP.BRepAlgoAPI import BRepAlgoAPI_Common
from OCP.BRepBndLib import BRepBndLib
from OCP.BRepCheck import BRepCheck_Analyzer
from OCP.BRepGProp import BRepGProp
from OCP.GProp import GProp_GProps
from OCP.IFSelect import IFSelect_RetDone
from OCP.STEPControl import STEPControl_Reader
from OCP.TopAbs import TopAbs_SOLID, TopAbs_SHELL


def check_properties(solid: Any, row: dict[str, Any], helpers: dict[str, Any]) -> Bnd_Box:
    """Check volume, world-space centroid and the rotated centroidal inertia tensor."""
    if not BRepCheck_Analyzer(solid, True, False, True).IsValid():
        raise ValueError(f"Invalid solid {row['id']}")
    shell, = helpers["shapes"](solid, TopAbs_SHELL)
    if not BRep_Tool.IsClosed_s(shell):
        raise ValueError(f"Open shell {row['id']}")
    g = GProp_GProps()
    BRepGProp.VolumeProperties_s(solid, g, 1e-10, True, False)
    compare = helpers["compare"]
    compare(g.Mass(), row["volume_mm3"])
    for i in range(3):
        compare(g.CentreOfMass().Coord(i+1), row["center_of_mass_mm"][i])
        for j in range(3):
            axes = row["axes"]
            if "inertia_tensor_kg_m2" in row:
                # Routed wires generally have products of inertia in the CAD frame.
                expected = sum(a[i]*b[j]*row["inertia_tensor_kg_m2"][u][v]
                               for u, a in enumerate(axes) for v, b in enumerate(axes))
            else:
                expected = sum(a[i] * a[j] * d for a, d in zip(
                    axes, row["principal_inertia_kg_m2"], strict=True))
            measured = g.MatrixOfInertia().Value(i+1, j+1) * row["density_kg_m3"] * 1e-15
            if not math.isclose(expected, measured, rel_tol=1.e-6, abs_tol=1.e-12):
                raise ValueError((row["id"], i, j, expected, measured))
    box = Bnd_Box()
    BRepBndLib.AddOptimal_s(solid, box, False, True)
    return box


def audit(root: Path) -> None:
    """Read all solids in export order and test every potential home interference."""
    helpers = runpy.run_path(str(Path(__file__).with_name("verify-profile-step.py")))
    path = root / "assembly.step"
    cad = json.loads((root / "cad.json").read_text())
    if hashlib.sha256(path.read_bytes()).hexdigest() != cad["assembly_sha256"]:
        raise ValueError("STEP pin mismatch")
    reader = STEPControl_Reader()
    if reader.ReadFile(str(path)) != IFSelect_RetDone:
        raise ValueError("STEP read failed")
    helpers["check_messages"](reader.WS().ModelCheckList(True))
    if reader.TransferRoots() != 1:
        raise ValueError("Expected one assembly root")
    helpers["check_messages"](reader.WS().TransferReader().LastCheckList())
    solids = list(helpers["shapes"](reader.OneShape(), TopAbs_SOLID))
    parts = cad["parts"]
    boxes = [check_properties(s, row, helpers) for s, row in zip(solids, parts, strict=True)]
    tested = 0
    for i, j in combinations(range(len(solids)), 2):
        if boxes[i].IsOut(boxes[j]):
            continue
        common = BRepAlgoAPI_Common(solids[i], solids[j])
        if not common.IsDone():
            raise ValueError(f"Boolean check failed at {i}, {j}")
        props = GProp_GProps()
        BRepGProp.VolumeProperties_s(common.Shape(), props, 1e-10, True, False)
        if abs(props.Mass()) > 1e-6:
            raise ValueError((parts[i]["id"], parts[j]["id"], props.Mass()))
        tested += 1
    print(json.dumps(dict(ocp=OCP.__version__, sha256=cad["assembly_sha256"], solids=len(solids),
                          home_pairs=math.comb(len(solids), 2), boolean_checks=tested)))


if __name__ == "__main__":
    audit(Path(sys.argv[1]))
