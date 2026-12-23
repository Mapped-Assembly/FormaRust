"""Measure regenerated collision surfaces using a free MuJoCo sphere."""

import argparse
from pathlib import Path
from xml.etree import ElementTree

import mujoco


def check(path: Path, radius: float, points: list[tuple[float, float, bool]]) -> None:
    """Test contact at each prescribed (X, Z) center, in millimeters."""
    root = ElementTree.parse(path).getroot()
    world = root.find("worldbody")
    assert world is not None
    probe = ElementTree.SubElement(world, "body", name="probe")
    ElementTree.SubElement(probe, "freejoint")
    ElementTree.SubElement(probe, "geom", type="sphere", size=str(radius / 1000))
    model = mujoco.MjModel.from_xml_string(ElementTree.tostring(root, encoding="unicode"))
    data = mujoco.MjData(model)
    for x, z, contact in points:
        data.qpos[:3] = [x / 1000, 0, z / 1000]
        mujoco.mj_forward(model, data)
        assert bool(data.ncon) == contact, (path, x, z, data.ncon)
    print(path.name, len(points), "contact checks passed")


def main() -> None:
    """Probe the floor, both walls, land and cylindrical band before and after edits."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path)
    folder = parser.parse_args().directory
    for suffix, floor, radius in [("", 4, 12), ("-edit", 3, 15)]:
        check(folder / f"cover{suffix}.xml", 1, [
            (0, floor + 1.1, False), (0, floor + 0.9, True),
            (0.9, 5.5, False), (1.1, 5.5, True),
            (-0.9, 5.5, False), (-1.1, 5.5, True),
            (5, 7.1, False), (5, 6.9, True),
        ])
        for name, z, depth in [("engraving", 30, -1.5), ("grip", 7.5, 1.5)]:
            surface = radius + depth
            check(folder / f"{name}{suffix}.xml", 0.6, [
                (surface + 0.7, z, False), (surface + 0.5, z, True),
                (radius + 0.7, 3, False), (radius + 0.5, 3, True),
            ])


if __name__ == "__main__":
    main()
