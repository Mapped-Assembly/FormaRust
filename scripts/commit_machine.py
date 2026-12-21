"""Add a mechanical summing slide and three friction-held peak markers to a press."""

import json
import xml.etree.ElementTree as ET
from pathlib import Path
from tempfile import TemporaryDirectory

from embodied_p8 import Json
from run_exploration import package


def slide(world: ET.Element, name: str, x: float, y: float, friction: float = 0) -> None:
    """Mount a light 4 mm carriage on an X guide in the instrument bank."""
    body = ET.SubElement(world, "body", name=name, pos=f"{x} {y} .15")
    ET.SubElement(
        body,
        "joint",
        name=name,
        type="slide",
        axis="1 0 0",
        damping=".2",
        frictionloss=str(friction),
    )
    ET.SubElement(
        body,
        "geom",
        name=name + "Face",
        type="box",
        mass=".01",
        size=".002 .002 .002",
        pos="0 0 0",
    )


def instrument(cell: Path, folder: Path, coefficients: list[int]) -> Json:
    """Couple passive joints using linear transmissions. Only contact can advance a marker."""
    spec = json.loads((cell / "cell.json").read_text())
    xml = ET.parse(cell / "cell.xml")
    world = xml.find("worldbody")
    assert world is not None
    slide(world, "sumSlide", 0, 0.12)
    tendon = ET.SubElement(xml.getroot(), "tendon")
    fixed = ET.SubElement(tendon, "fixed", name="difference")
    ET.SubElement(fixed, "joint", joint="sumSlide", coef="1")
    equality = ET.SubElement(xml.getroot(), "equality")
    ET.SubElement(equality, "tendon", tendon1="difference", solref=".004 1")
    for i, (op, scale) in enumerate(zip(spec["capabilities"], coefficients, strict=True)):
        joint = world.find(f"body[@name='{op['body']}']/joint")
        assert joint is not None
        source = joint.attrib["name"]
        ET.SubElement(fixed, "joint", joint=source, coef=str(-scale))
        # 6 mm lost motion separates a reversible probe from peak recording.
        y = 0.14 + i * 0.01
        slide(world, f"driver{i}", 0, y)
        slide(world, f"mark{i}", 0.010, y, 1)
        ET.SubElement(equality, "joint", joint1=f"driver{i}", joint2=source, solref=".004 1")
    with TemporaryDirectory() as tmp:
        path = Path(tmp)
        xml.write(path / "cell.xml")
        (path / "cell.json").write_text(json.dumps(spec))
        return package(path, folder)
