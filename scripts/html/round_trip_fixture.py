"""Finite, physically stocked return trips in the ten-lane delivery world."""

from __future__ import annotations

import json
from copy import deepcopy
from pathlib import Path
from xml.etree import ElementTree as ET

from delivery_fixture import generate as generate_delivery
from verify_truck import pin


def generate(folder: Path, trial: str = "open", trips: int = 3) -> Path:
    """Fit one reversible feed comb and enough distinct cartons for each trip."""
    if trial not in ("open", "blocked", "cancel") or trips not in (2, 3):
        raise ValueError("Unknown return trial or trip count")
    generate_delivery(folder, "open", 1)
    config, package, task = [
        json.loads((folder / f"{name}.json").read_bytes())
        for name in ("configuration", "machine-package", "task")
    ]
    spec = config["truck_dispatch"]
    # Leave each delivery where it landed. Fill each bay from far to near.
    spec["delivery"].update(receiver_x_mm=395, unload_mm=285)
    spec["round_trips"] = {
        "feeder": "feed",
        "pitch_mm": 45,
        "reloads": [
            {"feed_mm": stroke, "fingers": {}, "stock": {}}
            for stroke in (36, -36)[: trips - 1]
        ],
    }
    initial = task["factory"]["project"]["initial"]
    root = ET.parse(folder / "model.xml").getroot()
    world = root.find("worldbody")
    motors = root.find("actuator")
    truck = world.find("body[@name='truck']")
    axes = config["definition"]["axes"]
    for axis in axes:
        if axis["axis_id"].startswith("unload"):
            axis["maximum"] = 300
    axes.append(
        {
            "axis_id": "feed",
            "label": "Reload comb",
            "unit": "mm",
            "minimum": -40,
            "maximum": 40,
            "max_rate": 100,
            "neutral": 0,
        }
    )
    config["bindings"]["feed"] = {
        "joint": "feed",
        "actuator": "drive_feed",
        "control": "position",
    }
    # Both sets of fingers are part of one sliding rail. Adjacent lane
    # fingers maintain 6 mm of separation throughout the signed stroke.
    comb = ET.SubElement(world, "body", name="comb")
    ET.SubElement(
        comb, "joint", name="feed", type="slide", axis="0 1 0", range="-.04 .04"
    )
    ET.SubElement(
        comb,
        "geom",
        name="rail",
        type="box",
        pos=".065 .54 .05",
        size=".006 .61 .005",
        mass=".5",
        rgba=".45 .58 .65 1",
    )
    ET.SubElement(
        motors,
        "position",
        joint="feed",
        name="drive_feed",
        kp="9000",
        kv="140",
        ctrlrange="-.04 .04",
        forcerange="-20 20",
    )
    for i in range(1, 11):
        y = 120 * (i - 1)
        job = f"move{i}"
        # The narrow pusher clears the queued cartons on either side.
        world.find(f"body[@name='pusher{i}']/geom").set("size", ".008 .018 .012")
        world.find(f"geom[@name='bed{i}']").set("size", ".104 .056 .005")
        bed = world.find(f"geom[@name='receive{i}']")
        bed.set("pos", f".431 {bed.attrib['pos'].split()[1]} -.0055")
        bed.set("size", ".091 .05 .005")
        truck.find(f"body[@name='ram{i}']/joint").set("range", "0 .3")
        motors.find(f"position[@name='drive_unload{i}']").set("ctrlrange", "0 .3")
        for batch, reload in enumerate(spec["round_trips"]["reloads"], 1):
            n = 10 * batch + i
            side = -1 if reload["feed_mm"] > 0 else 1
            payload, geom, finger = f"carton{n}", f"box{n}", f"finger{n}"
            reload["fingers"][job] = finger
            reload["stock"][job] = {"payload": payload, "payload_geom": geom}
            stock = deepcopy(initial[i - 1])
            stock["source"] = f"lot{n}"
            stock["entity"]["id"] = payload
            initial.append(stock)
            carton = deepcopy(world.find(f"body[@name='carton{i}']"))
            carton.set("name", payload)
            carton.set("pos", f".065 {(y + side * 35) / 1000} .015")
            carton.find("geom").set("name", geom)
            carton.find("geom").set(
                "rgba", ".99 .53 .28 1" if batch == 1 else ".96 .84 .35 1"
            )
            world.append(carton)
            ET.SubElement(
                comb,
                "geom",
                name=finger,
                type="box",
                pos=f".065 {(y + side * 54) / 1000} .026",
                size=".012 .003 .022",
                mass=".025",
                rgba=".42 .72 .78 1",
            )
    if trial == "blocked":
        # A physical end stop on the common rail prevents the first refill.
        ET.SubElement(
            world,
            "geom",
            name="feed_stop",
            type="box",
            pos=".065 1.16 .05",
            size=".014 .006 .011",
            rgba=".91 .23 .09 1",
        )
    (folder / "model.xml").write_bytes(ET.tostring(root))
    return pin(folder, config, package, task)
