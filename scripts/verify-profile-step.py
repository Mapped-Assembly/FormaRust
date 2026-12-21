#!/usr/bin/env python3
"""Independently read the unmodified browser STEP exports with Open Cascade.

Run after verify-browser-studio.py --xyc. This optional QA tool is separate from
the Studio generator and runtime. No repair or re-export is performed here.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import math
import re
import xml.etree.ElementTree as ET
from pathlib import Path
from typing import Any, Iterator

import OCP
from OCP.BRep import BRep_Tool
from OCP.BRepCheck import BRepCheck_Analyzer
from OCP.BRepGProp import BRepGProp
from OCP.GProp import GProp_GProps
from OCP.IFSelect import IFSelect_RetDone
from OCP.STEPControl import STEPControl_Reader
from OCP.TopAbs import TopAbs_SHELL, TopAbs_SOLID
from OCP.TopExp import TopExp_Explorer


def shapes(shape: Any, kind: Any) -> Iterator[Any]:
    """Iterate over the transferred topology of a given type."""
    explorer = TopExp_Explorer(shape, kind)
    while explorer.More():
        yield explorer.Current()
        explorer.Next()


def check_messages(checks: Any) -> None:
    """Reject exchange parser, model consistency or transfer diagnostics."""
    checks.Start()
    while checks.More():
        result = checks.Value()
        if result.NbFails():
            raise ValueError(result.CFail(1))
        if result.NbWarnings():
            raise ValueError(result.CWarning(1))
        checks.Next()


def compare(actual: float, expected: float) -> None:
    """Check an integral with relative tolerance and an absolute floor near zero."""
    if not math.isclose(actual, expected, rel_tol=1e-8, abs_tol=1e-10):
        raise ValueError(f"{actual} differs from {expected}")


def validate(path: Path, digest: str, parts: list[dict[str, Any]], model: ET.Element) -> dict[str, Any]:
    """Check entity identity, closed solids, volumes, centroids and inertial tensors."""
    data = path.read_bytes()
    if hashlib.sha256(data).hexdigest() != digest:
        raise ValueError(f"Changed export {path}")
    ids = re.findall(rb"^#(\d+)=", data, re.M)
    if len(set(ids)) != len(ids) or set(re.findall(rb"#(\d+)", data)) != set(ids):
        raise ValueError(f"Duplicate or unresolved STEP reference in {path}")
    reader = STEPControl_Reader()
    if reader.ReadFile(str(path)) != IFSelect_RetDone:
        raise ValueError(f"Cannot read {path}")
    check_messages(reader.WS().ModelCheckList(True))
    if reader.TransferRoots() != 1:
        raise ValueError("Expected one representation root")
    check_messages(reader.WS().TransferReader().LastCheckList())
    shape = reader.OneShape()
    if not BRepCheck_Analyzer(shape, True, False, True).IsValid():
        raise ValueError(f"Invalid B-rep in {path}")
    rows = []
    for solid, part in zip(shapes(shape, TopAbs_SOLID), parts, strict=True):
        shell, = shapes(solid, TopAbs_SHELL)
        if not BRep_Tool.IsClosed_s(shell):
            raise ValueError("Open STEP shell")
        props = GProp_GProps()
        BRepGProp.VolumeProperties_s(solid, props, 1e-10, True, False)
        compare(props.Mass(), part["volume_mm3"])
        body = model.find(f".//body[@name='{part['body']}']/inertial")
        if body is None:
            raise ValueError(f"Missing analytic inertia for {part['id']}")
        density = part["density_kg_m3"]
        compare(props.Mass() * density * 1e-9, float(body.attrib["mass"]))
        offset = [float(s) for s in body.attrib["pos"].split()]
        diagonal = [float(s) for s in body.attrib["diaginertia"].split()]
        for i in range(3):
            compare(props.CentreOfMass().Coord(i+1), part["center_mm"][i] + 1000 * offset[i])
            for j in range(3):
                measured = props.MatrixOfInertia().Value(i+1, j+1) * density * 1e-15
                compare(measured, diagonal[i] if i == j else 0.0)
        rows.append(dict(id=part["id"], closed=True, volume_mm3=props.Mass()))
    return dict(file=path.name, sha256=digest, cylindrical_faces=data.count(b"=CYLINDRICAL_SURFACE("),
                solids=rows, validated=True)


def main() -> None:
    """Verify both the assembly and all component STEP byte streams from the checkpoint."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("folder", type=Path)
    folder = parser.parse_args().folder
    cad = json.loads((folder / "cad.json").read_bytes())
    parts = cad["parts"]
    model = ET.parse(folder / "model.xml").getroot()
    audits = [validate(folder / "assembly.step", cad["assembly_sha256"], parts, model)]
    solids = json.loads((folder / "checkpoint.json").read_bytes())["state"]["solids"]
    (folder / "parts").mkdir(exist_ok=True)
    for i, (part, text, digest) in enumerate(zip(parts, solids, cad["component_sha256"], strict=True)):
        name = part["id"]
        if not re.fullmatch(r"[A-Za-z0-9_-]+", name):
            raise ValueError("Invalid part name")
        path = folder / "parts" / f"{i+1:03}-{name}.step"
        if not path.exists():
            path.write_bytes(text.encode())
        audits.append(validate(path, digest, [part], model))
    result = json.dumps(dict(ocp=OCP.__version__, files=audits), indent=2)
    (folder / "step-validation.json").write_text(result + "\n")
    print(result)


if __name__ == "__main__":
    main()
