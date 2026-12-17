"""Exercise a shared crossing and independent bypass on one native solver."""

from __future__ import annotations

import hashlib
import json
import subprocess
import sys
from pathlib import Path
from typing import Any
from xml.etree import ElementTree as ET

from verify_rolling import advance, command, fixture, supply


def crossing(folder: Path, jam: bool = False) -> None:
    """Turn the second row across the first, with a third route clear of both."""
    fixture(folder, 0 if jam else None, count=3)
    tasks = json.loads((folder / "tasks.json").read_bytes())
    package = json.loads((folder / "machine-package.json").read_bytes())
    config = json.loads((folder / "configuration.json").read_bytes())
    model = ET.parse(folder / "model.xml")
    deck = model.find(".//body[@name='deck']")
    assert deck is not None
    deck.remove(deck.find("geom[@name='bed1']"))
    deck.find("geom[@name='bed0']").attrib.update(
        pos=".08 0 -.005", size=".15 .15 .005"
    )
    # Second feed travels south through the first feed at (87,0) mm.
    for body, pos, axis in [
        ("feed1", ".087 .063 .014", "0 -1 0"),
        ("take1", ".059 -.0603 .014", "1 0 0"),
        ("carton1", ".087 .035 .015", None),
    ]:
        node = model.find(f".//body[@name='{body}']")
        node.set("pos", pos)
        if axis:
            node.find("joint").set("axis", axis)
            geom = node.find("geom")
            x, y, z = geom.get("size").split()
            geom.attrib.update(size=f"{y} {x} {z}", pos="0 0 0")
    for spec in package["actions"]:
        if spec["action_id"] in ("load1", "unload1"):
            x = 87 if spec["action_id"] == "load1" else 182
            for condition in spec["completion"]["conditions"]:
                key = condition["observation"]
                for name, target in (("x_mm", x), ("y_mm", -60)):
                    if key.endswith(name):
                        condition["value"] = target + (
                            -3 if condition["operator"] == "gte" else 3
                        )
    data = ET.tostring(model.getroot())
    (folder / "model.xml").write_bytes(data)
    config["artifacts"][0]["sha256"] = hashlib.sha256(data).hexdigest()
    data = json.dumps(config, sort_keys=True, separators=(",", ":")).encode()
    (folder / "configuration.json").write_bytes(data)
    pin = hashlib.sha256(data).hexdigest()
    package["adapter"]["configuration_sha256"] = pin
    for task, zones in zip(
        tasks,
        [["intersection", "aisle"], ["aisle", "intersection"], ["bypass"]],
        strict=True,
    ):
        task["path_zones"] = zones
        task["configuration_sha256"] = pin
    for name, value in (("machine-package", package), ("tasks", tasks)):
        (folder / f"{name}.json").write_text(json.dumps(value, indent=2))


def run(
    service: Path, folder: Path, mode: str, commands: list[dict[str, Any]]
) -> list[dict[str, Any]]:
    """Collect flushed records from a fresh or resumed journal."""
    r = subprocess.run(
        command(service, folder, mode, "journal"),
        input="".join(json.dumps(c) + "\n" for c in commands),
        capture_output=True,
        check=False,
        text=True,
        timeout=120,
    )
    assert r.returncode == 0, r.stderr
    return [json.loads(line) for line in r.stdout.splitlines()]


def verify(service: Path, root: Path) -> None:
    """Check lock ordering, contention, rerouting, collision veto and restart."""
    folder = root / "crossing"
    crossing(folder)
    close = {"op": "zone", "id": 3, "zone": "intersection", "closed": True}
    _, a, b, rejected, c, d = run(
        service,
        folder,
        "new",
        [supply(1, 0), supply(2, 1), close, supply(3, 2), advance(4, 2000)],
    )
    assert rejected["status"] == "rejected"
    assert a["state"]["paths"]["owners"] == b["state"]["paths"]["owners"]
    assert c["state"]["slots"]["carton2"]["status"] == "running"
    assert d["state"]["slots"]["carton0"]["status"] == "returning"
    assert d["state"]["paths"]["owners"]["zone/intersection"] == "carton0"
    assert d["state"]["paths"]["waiting"][0]["request"]["sequence"] == 2
    assert not d["receipts"]
    ready, e, f = run(service, folder, "resume", [advance(5, 1000), advance(6, 3000)])
    assert ready["state"] == d["state"]
    assert e["state"]["paths"]["owners"]["zone/intersection"] == "carton1"
    assert not f["state"]["paths"]["owners"] and not f["state"]["paths"]["waiting"]
    receipts = {r["delivery"]["sequence"]: r for r in e["receipts"] + f["receipts"]}
    assert len(e["receipts"]) + len(f["receipts"]) == len(receipts) == 3
    assert receipts[1]["end_s"] <= receipts[2]["start_s"] + 1e-8
    assert receipts[3]["start_s"] < receipts[1]["end_s"]
    for r in receipts.values():
        assert r["status"] == "dispatched" and len(r["execution"]["receipts"]) == 2
    print(
        "Crossing serialized through retraction and restart, bypass concurrent",
        flush=True,
    )

    folder = root / "reroute"
    crossing(folder)
    route = {
        "op": "route",
        "id": 2,
        "slots": ["carton0", "carton2"],
        "lot": "external",
        "destination": "truck",
    }
    _, _, selected, waiting, _, done = run(
        service,
        folder,
        "new",
        [
            dict(close, id=1),
            route,
            supply(3, 1),
            dict(close, id=4, closed=False),
            advance(5, 4000),
        ],
    )
    assert selected["state"]["slots"]["carton2"]["entity"] == "2/carton2"
    assert waiting["state"]["paths"]["waiting"][0]["choices"] == ["carton1"]
    assert {r["delivery"]["sequence"] for r in done["receipts"]} == {2, 3}
    print(
        "Closed zone routed to alternate inlet and reopened for queued work", flush=True
    )

    folder = root / "withdraw"
    crossing(folder)
    withdraw = {"op": "withdraw", "id": 3, "delivery": 1}
    _, _, queued, refused, cancelled, finished = run(
        service,
        folder,
        "new",
        [
            supply(1, 1),
            supply(2, 0),
            withdraw,
            dict(withdraw, delivery=2),
            advance(4, 3000),
        ],
    )
    assert queued["state"]["paths"]["waiting"][0]["reasons"]["carton0"].startswith(
        "zone/"
    )
    assert (
        refused["status"] == "rejected" and not cancelled["state"]["paths"]["waiting"]
    )
    assert [r["delivery"]["sequence"] for r in finished["receipts"]] == [1]

    for shared in (False, True):
        folder = root / ("axis" if shared else "missing-zone")
        crossing(folder)
        tasks = json.loads((folder / "tasks.json").read_bytes())
        tasks[1]["path_zones"] = ["other"]
        (folder / "tasks.json").write_text(json.dumps(tasks))
        if shared:
            pkg = folder / "machine-package.json"
            value = json.loads(pkg.read_bytes())
            # This route also controls the first slide, holding it at home.
            next(a for a in value["actions"] if a["action_id"] == "load1")["targets"][
                "feed0"
            ] = 0
            pkg.write_text(json.dumps(value))
        _, _, b, d = run(
            service, folder, "new", [supply(1, 0), supply(2, 1), advance(3, 1000)]
        )
        state = d["state"]
        if shared:
            assert b["state"]["paths"]["waiting"] and not state["blocked"]
            assert state["paths"]["owners"]["axis/feed0"] == "carton0"
        else:
            stop = state["paths"]["interlock"]
            assert state["blocked"] and stop["reason"] == "predicted_contact"
            assert stop["time_s"] > state["time_s"] and stop["force_n"] > 0
            assert set(stop["pair"]) == {"carton0", "carton1"} and not d["receipts"]
            assert (
                state["fault_feedback"]["observations"].get(
                    'body_contact:["carton0","carton1"]', 0
                )
                == 0
            )
    print(
        "Shared axis excluded competing commands, undeclared crossing stopped before contact",
        flush=True,
    )

    folder = root / "jam"
    crossing(folder, jam=True)
    *_, fault = run(
        service, folder, "new", [supply(1, 0), supply(2, 1), advance(3, 4000)]
    )
    assert fault["state"]["blocked"] and not fault["receipts"]
    assert fault["state"]["paths"]["owners"]["zone/intersection"] == "carton0"
    assert fault["state"]["paths"]["waiting"][0]["request"]["sequence"] == 2
    print("Jammed load retained the reservation", flush=True)


if __name__ == "__main__":
    if not __debug__:
        raise RuntimeError("Verification requires assertions")
    verify(Path(sys.argv[1]).resolve(), Path(sys.argv[2]))
