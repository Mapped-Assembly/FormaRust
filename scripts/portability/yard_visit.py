"""A 20 ft container with independent contact trials at one shared dock."""

from pathlib import Path
from xml.etree import ElementTree as ET

from html_cells import BLUE, MINT, NAVY, RED, STEEL, WHITE, YELLOW, geom, yard
from instance_motion import digest, encode, write_package

DOCK = -1.1
SLOTS = (0.8, 2.2, 3.6, 5.0)


def pallet(body: ET.Element, x: float, color: str) -> None:
    """Place the wrapped load relative to its physical or staged carrier."""
    for y in [-0.41, 0, 0.41]:
        geom(body, (x, y, -0.43), (0.55, 0.065, 0.07), ".48 .29 .15 1")
    geom(body, (x, 0, -0.335), (0.55, 0.5, 0.025), ".77 .56 .34 1")
    for z in [-0.11, 0.29]:
        for dx in [-0.26, 0.26]:
            geom(body, (x + dx, 0, z), (0.25, 0.47, 0.19), color)
    for dx in [-0.35, 0.35]:
        geom(body, (x + dx, 0, 0.09), (0.024, 0.476, 0.40), NAVY)


def handoff(
    folder: Path, index: int, blocked: bool = False, *, drive_kp: int = 360000
) -> int:
    """Stage one pallet and return the millimetre drive target."""
    outbound = index >= 4
    slot = 7 - index if outbound else index
    label = ("out" if outbound else "in") + str(slot + 1)
    start, end = (DOCK, SLOTS[slot]) if outbound else (SLOTS[slot], DOCK)
    sign = 1 if outbound else -1
    drive = start - sign * 0.65
    goal = round(abs(end - start) * 1000) + 20
    cell = yard(False)
    cfg = cell["configuration.json"]
    scene = cell["observation.json"]["scene"]
    cfg["instance_controls"]["scene_id"] = scene["id"] = "dock-01"
    cell["observation.json"]["scene"]["room_width_depth_height_m"] = [14, 6, 9]
    root = ET.fromstring(cell["model.xml"])
    world = root.find("worldbody")
    for name, x, y in [("west", drive, 0), ("east", -2.8, 2)]:
        arm = world.find(f"body[@name='link-{name}']")
        arm.set("pos", f"{x} {y} 0")
        for part in arm.findall("geom"):
            arm.remove(part)
        joint = arm.find("joint")
        joint.set("axis", f"{sign} 0 0")
        joint.set("range", "0 7")
        ET.SubElement(
            arm, "geom", type="box", size=".08 .41 .30", mass="180", rgba=BLUE
        )
        geom(arm, (0, 0, 0.33), (0.092, 0.48, 0.04), YELLOW)
        geom(arm, (0, 0, -0.38), (0.09, 0.51, 0.06), NAVY)
        servo = root.find(f"actuator/position[@joint='axis-{name}']")
        servo.attrib.update(
            kp=str(drive_kp) if name == "west" else "360000", kv="17500"
        )
        obj = next(o for o in scene["instances"] if o["id"] == name)
        obj["transform"]["translation_m"] = [x, 0, -y]
    for axis in cfg["definition"]["axes"]:
        axis.update(maximum=7000, max_rate=1500)
    cell["machine-package.json"]["definition"] = cfg["definition"]
    for action in cell["machine-package.json"]["actions"]:
        action["parameters"]["position"]["maximum"] = 7000
        action["rates"] = {k: 1200 for k in action["rates"]}
        action["completion"].update(tolerance=2, timeout_s=8, dwell_s=1.0)
    bed = world.find("body[@name='bed']")
    bed.clear()
    bed.attrib.update(name="bed", pos="0 0 0")
    ET.SubElement(
        bed,
        "geom",
        name="base",
        type="box",
        pos="1.5 0 -.56",
        size="4.8 .82 .06",
        friction=".18 .001 .001",
        rgba=STEEL,
    )
    cargo = world.find("body[@name='carton']")
    cargo.set("pos", f"{start} 0 0")
    cargo.find("joint[@name='travel']").set("damping", "3100")
    for part in cargo.findall("geom"):
        cargo.remove(part)
    ET.SubElement(
        cargo,
        "geom",
        name="load",
        type="box",
        size=".55 .5 .5",
        mass="400",
        friction=".18 .001 .001",
        rgba="0 0 0 0",
    )
    pallet(cargo, 0, MINT if outbound else YELLOW)
    geom(bed, (1.5, 0.2, -0.77), (5, 2.5, 0.14), NAVY)
    geom(bed, (3.029, 0, -0.60), (3.029, 1.219, 0.09), BLUE)
    geom(bed, (3.029, 1.18, 0.66), (3.029, 0.04, 1.20), BLUE)
    geom(bed, (6.02, 0, 0.66), (0.038, 1.21, 1.2), BLUE)
    for i in range(30):
        geom(bed, (0.12 + 0.2 * i, 1.13, 0.66), (0.04, 0.035, 1.19), ".12 .49 .70 1")
    for x in [0, 6.0]:
        for y in [-1.18, 1.18]:
            geom(bed, (x, y, 0.66), (0.055, 0.055, 1.21), YELLOW)
    geom(bed, (3, -1.18, -0.45), (3, 0.04, 0.07), BLUE)
    for k, x in enumerate(SLOTS):
        if k > slot:
            pallet(bed, x, MINT if outbound else YELLOW)
        geom(bed, (x, -0.91, -0.49), (0.53, 0.025, 0.02), WHITE)
    for y in [-0.78, 0.78]:
        geom(bed, (DOCK, y, -0.47), (0.62, 0.06, 0.04), MINT)
    for k in range(26):
        geom(bed, (-3 + 0.35 * k, -1.75, -0.62), (0.11, 0.04, 0.01), YELLOW)
    if blocked:
        ET.SubElement(
            bed,
            "geom",
            name="stop",
            type="box",
            pos="-.35 0 -.10",
            size=".06 .56 .40",
            rgba=RED,
        )
    transfer = cfg["live_transfer"]
    transfer.update(
        id="move-" + label,
        lot=label,
        destination_mm=[round(end * 1000), 0, 0],
        destination="container" if outbound else "dock",
        tolerance_mm=95,
        minimum_support_n=3000,
    )
    entry = cfg["live_inventory"]["initial"][0]
    entry["source"] = "arrival-" + label
    entry["entity"].update(
        id=label,
        components=[{"material": "freight-400kg", "unit": "piece", "quantity": 1}],
    )
    xml = cell["model.xml"] = ET.tostring(root, encoding="unicode")
    cfg["artifacts"][0]["sha256"] = digest(xml)
    pin = digest(encode(cfg))
    cell["machine-package.json"]["adapter"]["configuration_sha256"] = pin
    cell["observation.json"]["identity"]["configuration_sha256"] = pin
    write_package(folder, cell)
    return goal
