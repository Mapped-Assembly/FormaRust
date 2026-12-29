"""Build the steered delivery fixture from the pinned truck loading line."""

from __future__ import annotations

import json
from pathlib import Path
from xml.etree import ElementTree as ET

from verify_truck import generate as generate_truck
from verify_truck import pin

CASES = [("open", 1), ("locked", 1), ("blocked", 2), ("blocked", 9), ("cancel", 1)]


def generate(folder: Path, trial: str, affected: int) -> Path:
    """Use identical controls for normal operation and physical interventions."""
    if (trial, affected) not in CASES:
        raise ValueError("Unknown delivery intervention")
    generate_truck(folder, "open", 1)
    config, package, task = [
        json.loads((folder / f"{name}.json").read_bytes())
        for name in ("configuration", "machine-package", "task")
    ]
    spec = config["truck_dispatch"]
    spec.update(destination="receiving", travel_mm=5400)
    spec["delivery"] = delivery = {
        "target_x_mm": 628,
        "target_y_mm": 5940,
        "receiver_x_mm": 463,
        "rear_axle_mm": -430,
        "wheelbase_mm": 1119,
        "straight_mm": 1200,
        "turn_mm": 2500,
        "steering": {},
        "bays": {},
        "unload_mm": 217,
    }
    root = ET.parse(folder / "model.xml").getroot()
    world = root.find("worldbody")
    truck = world.find("body[@name='truck']")
    motors = root.find("actuator")
    # The deck can heave and yaw but remains level. There are no chassis motors.
    truck.insert(0, ET.Element("joint", name="lateral", type="slide", axis="1 0 0"))
    truck.insert(3, ET.Element("joint", name="yaw", type="hinge", axis="0 0 1"))

    def servo(
        axis: str, label: str, unit: str, lo: int, hi: int, rate: int, **parameters: str
    ) -> None:
        """Declare the same position drive in the runtime and the MJCF model."""
        config["definition"]["axes"].append(
            {
                "axis_id": axis,
                "label": label,
                "unit": unit,
                "minimum": lo,
                "maximum": hi,
                "max_rate": rate,
                "neutral": 0,
            }
        )
        config["bindings"][axis] = {
            "joint": axis,
            "actuator": f"drive_{axis}",
            "control": "position",
        }
        ET.SubElement(
            motors, "position", joint=axis, name=f"drive_{axis}", **parameters
        )

    # Dual rear tires share an axle line so they roll through a bend without
    # imposing the incompatible headings of two fixed axles.
    # The road contact compliance keeps load transfer smooth over the turn.
    # Keep the same 0.70 N per-carton support requirement as the straight run.
    for i in range(1, 7):
        tire = truck.find(f"body[@name='hub{i}']/geom")
        tire.set("solref", ".020 1")
        tire.set("solimp", ".90 .95 .001")
    for i, x in enumerate((-0.083, 0.083, -0.052, 0.052), 1):
        truck.find(f"body[@name='hub{i}']").set("pos", f"{x} -.430 -.076")
    for i in (5, 6):
        hub = truck.find(f"body[@name='hub{i}']")
        axis = f"steer{i}"
        delivery["steering"][f"roll{i}"] = axis
        hub.insert(
            0,
            ET.Element(
                "joint",
                name=axis,
                type="hinge",
                axis="0 0 1",
                range="-38 38",
                armature=".003",
                damping=".05",
            ),
        )
        servo(
            axis,
            f"Steer {i}",
            "degree",
            -36,
            36,
            100,
            kp="22",
            kv=".46",
            ctrlrange="-.65 .65",
            forcerange="-1e-9 1e-9" if trial == "locked" else "-2 2",
        )
    for i in range(1, 11):
        job = f"move{i}"
        offset = spec["lanes"][job]["slot_y_mm"]
        slot = delivery["target_y_mm"] + offset
        axis = f"unload{i}"
        bay = delivery["bays"][job] = {
            "slide": axis,
            "pusher": f"ram{i}",
            "face": f"shoe{i}",
            "bed": f"receive{i}",
            "slot_y_mm": slot,
        }
        ram = ET.SubElement(
            truck, "body", name=bay["pusher"], pos=f".075 {offset / 1000} .015"
        )
        ET.SubElement(
            ram, "joint", name=axis, type="slide", axis="-1 0 0", range="0 .23"
        )
        ET.SubElement(
            ram,
            "geom",
            name=bay["face"],
            type="box",
            size=".008 .024 .011",
            mass=".06",
            rgba=".58 .74 .97 1",
        )
        servo(
            axis,
            f"Unload {i}",
            "mm",
            0,
            230,
            165,
            kp="950",
            kv="10",
            ctrlrange="0 .23",
            forcerange="-2 1.25",
        )
        ET.SubElement(
            world,
            "geom",
            name=bay["bed"],
            type="box",
            pos=f".451 {slot / 1000} -.0055",
            size=".071 .05 .005",
            rgba=".24 .52 .43 1",
        )
        if trial == "blocked" and i == affected:
            ET.SubElement(
                world,
                "geom",
                name="obstruction",
                type="box",
                pos=f".515 {slot / 1000} .019",
                size=".004 .04 .019",
                rgba=".88 .3 .12 1",
            )
    (folder / "model.xml").write_bytes(ET.tostring(root))
    package["definition"] = config["definition"]
    return pin(folder, config, package, task)
