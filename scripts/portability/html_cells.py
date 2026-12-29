"""Author the two independent physical fixtures for offline HTML qualification."""

import json
import math
from pathlib import Path
from tempfile import TemporaryDirectory
from xml.etree import ElementTree as ET

from instance_motion import Json, digest, encode, fixture, write_package
from transfer_recovery import workcell

NAVY = "0.095 0.16 0.23 1"
BLUE = "0.10 0.40 0.59 1"
YELLOW = "1 0.58 0.09 1"
STEEL = "0.48 0.62 0.71 1"
WHITE = ".84 .91 .94 1"
RED = ".90 .17 .11 1"
MINT = ".14 .76 .64 1"


def geom(
    body: ET.Element,
    pos: tuple[float, ...],
    size: tuple[float, ...],
    color: str,
    kind: str = "box",
) -> None:
    """Add a visible non-contact detail rigidly attached to the specified body."""
    ET.SubElement(
        body,
        "geom",
        type=kind,
        pos=" ".join(map(str, pos)),
        size=" ".join(map(str, size)),
        rgba=color,
        mass="0",
        contype="0",
        conaffinity="0",
    )


def yard(obstructed: bool) -> Json:
    """Use the measured one-carton profile with an optional rigid dock stop."""
    with TemporaryDirectory() as tmp:
        path = Path(tmp)
        workcell(path)
        cell = {
            p.name: p.read_text() if p.suffix == ".xml" else json.loads(p.read_bytes())
            for p in path.iterdir()
        }
    root = ET.fromstring(cell["model.xml"])
    world = root.find("worldbody")
    bed = world.find("body[@name='bed']")
    bed.find("geom").set("rgba", STEEL)
    cargo = world.find("body[@name='carton']")
    cargo.find("geom").set("rgba", YELLOW)
    for x in [-0.013, 0.013]:
        geom(cargo, (x, 0, 0), (0.0015, 0.0204, 0.0254), NAVY)
    geom(cargo, (0, -0.0203, 0.006), (0.008, 0.0004, 0.006), WHITE)
    for name, y in [("west", 0), ("east", 0.15)]:
        arm = world.find("body[@name='link-" + name + "']")
        arm.set("pos", f"-1 {y} 0")
        arm.find("geom").set("rgba", BLUE)
        geom(arm, (0.074, 0, 0.002), (0.006, 0.043, 0.028), MINT)
        geom(arm, (0, 0, 0.021), (0.045, 0.012, 0.002), NAVY)
        geom(bed, (-0.18, y, -0.02), (0.14, 0.052, 0.025), NAVY)
        for side in [-1, 1]:
            geom(bed, (-0.11, y + side * 0.047, 0.011), (0.19, 0.002, 0.002), YELLOW)
    geom(bed, (0, 0.02, -0.053), (0.34, 0.265, 0.025), NAVY)
    geom(bed, (0, 0.02, -0.024), (0.333, 0.258, 0.006), STEEL)
    geom(bed, (0.10, 0, 0.009), (0.028, 0.034, 0.0006), MINT)
    for x in range(-14, 16):
        geom(bed, (x * 0.021, -0.091, -0.017), (0.006, 0.002, 0.001), WHITE)
    for x, y, color in [
        (-0.19, -0.164, BLUE),
        (0.05, -0.164, RED),
        (0.208, 0.16, BLUE),
        (0.208, 0.049, YELLOW),
    ]:
        geom(bed, (x, y, 0.026), (0.097, 0.042, 0.042), color)
        for k in range(12):
            geom(bed, (x + 0.015 * k - 0.0825, y, 0.069), (0.003, 0.041, 0.0015), color)
            geom(
                bed,
                (x + 0.015 * k - 0.0825, y - 0.042, 0.025),
                (0.003, 0.0015, 0.04),
                color,
            )
        for side in [-1, 1]:
            geom(bed, (x + side * 0.097, y, 0.025), (0.002, 0.043, 0.043), NAVY)
    for x in [-0.29, 0.31]:
        for y in [-0.215, 0.24]:
            geom(bed, (x, y, 0.005), (0.013, 0.013, 0.024), YELLOW)
            geom(bed, (x, y, 0.012), (0.014, 0.014, 0.004), NAVY)
    if obstructed:
        ET.SubElement(
            bed,
            "geom",
            name="stop",
            type="box",
            pos=".098 0 .04",
            size=".01 .045 .03",
            rgba=RED,
        )
    cell["model.xml"] = ET.tostring(root, encoding="unicode")
    return cell


def rotary(wide: bool, *, stop: bool | None = None) -> Json:
    """Build two independent hinges and optionally park or engage a fixed stop."""
    cell = fixture("hinge", ("pivot-a", "pivot-b"), 0)
    root = ET.fromstring(cell["model.xml"])
    world = root.find("worldbody")
    base = ET.SubElement(world, "body", name="base")
    geom(base, (0, 0, -0.06), (0.34, 0.19, 0.024), NAVY)
    geom(base, (0, 0, -0.034), (0.33, 0.18, 0.004), STEEL)
    for name, x, color in [("pivot-a", -0.15, YELLOW), ("pivot-b", 0.15, BLUE)]:
        arm = world.find("body[@name='link-" + name + "']")
        arm.set("pos", f"{x} 0 0")
        arm.find("geom").set("rgba", color)
        geom(base, (x, 0, -0.026), (0.136, 0.005), NAVY, "cylinder")
        geom(base, (x, 0, -0.019), (0.118, 0.002), STEEL, "cylinder")
        for i in range(24):
            a = i * math.pi / 12
            geom(
                base,
                (x + 0.127 * math.cos(a), 0.127 * math.sin(a), -0.018),
                (0.003, 0.002),
                WHITE,
                "cylinder",
            )
        geom(arm, (0.06, 0, 0.018), (0.073, 0.023, 0.012), color)
        geom(arm, (0, 0, 0.025), (0.034, 0.016), NAVY, "cylinder")
        geom(arm, (0, 0, 0.044), (0.022, 0.004), STEEL, "cylinder")
        geom(arm, (0.111, 0, 0.034), (0.019, 0.018), NAVY, "cylinder")
        for side in [-1, 1]:
            geom(
                arm,
                (0.111, side * (0.024 if wide and name == "pivot-a" else 0.016), 0.062),
                (0.015, 0.004, 0.016),
                MINT,
            )
    if stop is not None:
        # Only the post's Y coordinate changes between these two trials.
        # A smooth roller resists the normal load without tangential friction.
        sweep = world.find("body[@name='link-pivot-a']/geom")
        sweep.set("name", "arm")
        sweep.set("solref", ".008 1.5")
        sweep.set("condim", "1")
        post = ET.SubElement(
            world,
            "body",
            name="rotary-stop",
            pos=f"-.15 {0.081 if stop else 0.155} 0",
        )
        ET.SubElement(
            post,
            "geom",
            name="stop",
            type="cylinder",
            size=".008 .03",
            condim="1",
            solref=".008 1.5",
            rgba=RED,
        )
        cell["observation.json"]["scope"]["geoms"] = ["arm", "stop"]
    cell["model.xml"] = ET.tostring(root, encoding="unicode")
    return cell


def write_cell(folder: Path, kind: str, variant: bool = False) -> None:
    """Pin the model, physical body locations and logical revision together."""
    if kind == "yard":
        cell = yard(variant)
    elif kind == "rotary":
        cell = rotary(variant)
    elif kind == "rotary-blocked":
        cell = rotary(False, stop=variant)
    else:
        raise ValueError(f"Unknown HTML workcell {kind}")
    config = cell["configuration.json"]
    scene = cell["observation.json"]["scene"]
    controls = config["instance_controls"]
    controls["scene_id"] = scene["id"] = (
        "shipping-yard" if kind == "yard" else "rotary-cell"
    )
    positions = (
        [[-1, 0, 0], [-1, 0, -0.15]]
        if kind == "yard"
        else [[-0.15, 0, 0], [0.15, 0, 0]]
    )
    for obj, xyz in zip(scene["instances"], positions, strict=True):
        obj["transform"]["translation_m"] = xyz
    config["artifacts"][0]["sha256"] = digest(cell["model.xml"])
    pin = digest(encode(config))
    cell["machine-package.json"]["adapter"]["configuration_sha256"] = pin
    cell["observation.json"]["identity"]["configuration_sha256"] = pin
    write_package(folder, cell)
