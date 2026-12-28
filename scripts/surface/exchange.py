"""Independently read the benchmark STEP shape and collision sections."""
import json
import math
import sys
from pathlib import Path
from typing import Any
from xml.etree import ElementTree

from OCP.BRepCheck import BRepCheck_Analyzer
from OCP.BRepGProp import BRepGProp
from OCP.GProp import GProp_GProps
from OCP.IFSelect import IFSelect_RetDone
from OCP.STEPControl import STEPControl_Reader
from OCP.TopAbs import TopAbs_FACE, TopAbs_SOLID, TopAbs_WIRE
from OCP.TopExp import TopExp_Explorer


def sections(path: Path, case: dict[str, Any]) -> None:
    """Check axial continuity, radius, repeat count and volume in millimetres."""
    pattern = case["detail"]["feature"]["pattern"]
    delta = pattern["depth_mm"] * (1 if pattern["direction"] == "raise" else -1)
    shapes = ElementTree.parse(path).findall(".//geom")
    assert len(shapes) == 2*pattern["count"]+1
    last = volume = 0.0
    for i, shape in enumerate(shapes):
        assert shape.attrib["type"] == "cylinder"
        r, h = [1000*float(x) for x in shape.attrib["size"].split()]
        x, y, z = [1000*float(x) for x in shape.attrib["pos"].split()]
        assert x == y == 0 and abs(z-h-last) < 1e-8
        assert abs(r-case["radius"]-(delta if i%2 else 0)) < 1e-8
        if i%2:
            assert abs(2*h-pattern["width_mm"]) < 1e-8
            center = case["height"]/2+pattern["offset_mm"]
            expected = center+(i//2-(pattern["count"]-1)/2)*pattern["spacing_mm"]
            assert abs(z-expected) < 1e-8
        last = z+h
        volume += math.pi*r*r*2*h
    assert abs(last-case["height"]) < 1e-8 and abs(volume-case["volume"]) < 1e-6


def main(folder: Path) -> None:
    """Check a trimmed face with two wires or one solid of known volume."""
    for case in json.loads((folder/"suite.json").read_bytes()):
        key = case["key"]
        reader = STEPControl_Reader()
        assert reader.ReadFile(str(folder/f"{key}.step")) == IFSelect_RetDone
        assert reader.TransferRoots() == 1
        shape = reader.OneShape()
        assert BRepCheck_Analyzer(shape).IsValid(), key
        parts = TopExp_Explorer(shape, TopAbs_SOLID if case["detail"] else TopAbs_FACE)
        assert parts.More()
        parts.Next()
        assert not parts.More()
        if case["detail"]:
            props = GProp_GProps()
            BRepGProp.VolumeProperties_s(shape, props)
            assert abs(props.Mass()-case["volume"]) < 1e-6
            sections(folder/f"{key}.xml", case)
        else:
            wires = TopExp_Explorer(shape, TopAbs_WIRE)
            for _ in range(2):
                assert wires.More()
                wires.Next()
            assert not wires.More()
        print(key, "OK")


if __name__ == "__main__":
    main(Path(sys.argv[1]))
