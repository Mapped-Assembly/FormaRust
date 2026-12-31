"""Challenge the installed workcell entry point before accepting its evidence."""

from __future__ import annotations

import json
import subprocess
from copy import deepcopy
from pathlib import Path
from zipfile import ZIP_DEFLATED, ZipFile

from html_rejections import pin
from instance_motion import Json, digest, encode, write_package
from live_checkpoint import cursor


def inputs(project: Path) -> Json:
    """Read the installed model and declarations for one independent mutation."""
    return {
        p.name: json.loads(p.read_bytes()) if p.suffix == ".json" else p.read_text()
        for p in project.iterdir()
        if p.is_file()
    }


def repin(cell: Json) -> None:
    """Renew all four declarations so preflight must inspect the changed content."""
    pin(cell)
    cell["project.json"]["configuration_sha256"] = cell["machine-package.json"][
        "adapter"
    ]["configuration_sha256"]


def check_batch_replay(service: Path, project: Path, work: Path) -> list[str]:
    """Reject premature dispatch and require faithful replay of saved evidence."""
    dest = work / "batch"
    report = subprocess.check_output(
        [service, "live", "project", project, dest], timeout=90
    )
    result = json.loads(report)
    assert result["accepted"]
    start, end = dest / "start.forma.zip", dest / "final.forma.zip"

    # A push has been observed, but no carton has reached the dock.
    tick = result["tick"] // 2
    mid = work / "pushing.zip"
    subprocess.check_output(
        [service, "live", "resume", start, str(tick), mid], timeout=60
    )
    stock = cursor(mid)["inventory"]
    assert not stock["history"]["events"] and len(stock["reservations"]) == 10
    assert all(item["driver_contact"] for item in stock["batch"]["loads"])
    reservation, hold = next(iter(stock["reservations"].items()))
    dispatch = {
        "owner": hold["owner"],
        "operation": "early",
        "expected_revision": stock["revision"],
        "tick": tick,
        "action": {
            "kind": "dispatch",
            "reservation": reservation,
            "shipment": hold["lot"],
            "destination": "dock",
        },
    }
    after = work / "unconfirmed.zip"
    replies = subprocess.check_output(
        [service, "live", "inventory", mid, after],
        input=encode([{"request": encode({"apply": dispatch})}]).encode(),
        timeout=60,
    )
    (reply,) = json.loads(replies)["inventory_replies"]
    assert not reply["ok"] and reply["error"]["code"] == "EVIDENCE_REQUIRED"
    assert after.read_bytes() == mid.read_bytes()
    resumed = work / "resumed.zip"
    subprocess.check_output(
        [service, "live", "resume", after, str(result["tick"] - tick), resumed],
        timeout=60,
    )
    assert resumed.read_bytes() == end.read_bytes()
    rejected = ["batch_early_dispatch"]

    # Recompute the ZIP manifest after each edit. A failed hash check would
    # never exercise admission of a saved command or replay of its effects.
    with ZipFile(end) as archive:
        files = {name: archive.read(name) for name in archive.namelist()}
    manifest = json.loads(files.pop("package.json"))
    original = json.loads(files.pop("run.json"))
    forged = work / "modified.zip"
    for case in ("goal", "force", "history", "tail"):
        record = deepcopy(original)
        request = record["moves"][0]["request"]
        inventory = record["inventory"]
        diagnostic = "Batch evidence or command history differs from replay"
        if case == "goal":
            request["parameters"]["slide1"] = 90
            diagnostic = "pinned batch goal"
        elif case == "force":
            inventory["batch"]["trace"][0]["measurements"][0]["support_n"] = 0
        elif case == "history":
            events = inventory["history"]["events"]
            events[0]["action"]["id"] = events[1]["action"]["id"]
        else:
            record["remaining"] = [request["parameters"]]
        body = encode(record)
        manifest["files"]["run.json"] = {
            "bytes": len(body.encode()),
            "sha256": digest(body),
        }
        with ZipFile(forged, "w", ZIP_DEFLATED) as archive:
            archive.writestr("package.json", encode(manifest))
            archive.writestr("run.json", body)
            for name, data in files.items():
                archive.writestr(name, data)
        probe = subprocess.run(
            [service, "live", "inspect", forged],
            text=True,
            capture_output=True,
            timeout=60,
        )
        assert probe.returncode == 1 and diagnostic in probe.stderr, (
            case,
            probe.stderr,
        )
        assert not probe.stdout
        rejected.append("batch_replay_" + case)
    return rejected


def check_rejections(service: Path, project: Path, work: Path) -> list[str]:
    """Reject one change at a time to a qualified transfer without publishing results."""
    original = inputs(project)
    source = work / "input"
    output = work / "result"
    rejected: list[str] = []

    def reject(case: str, cell: Json, diagnostic: str, *options: str) -> None:
        """Require a normal CLI error for this field and no partial output."""
        write_package(source, cell)
        result = subprocess.run(
            [service, "live", "project", source, output, *options],
            cwd=work,
            capture_output=True,
            text=True,
            timeout=60,
            check=False,
        )
        assert result.returncode == 1 and diagnostic.lower() in result.stderr.lower(), (
            case,
            result.stderr,
        )
        assert not result.stdout, case
        if case != "existing_output":
            assert not output.exists(), case
        rejected.append(case)

    for name, field, value in (
        ("schema", "schema_id", "forma.workcell-project/999"),
        ("unknown_instance", "instance", "absent"),
        ("wrong_owner", "instance", "east"),
        ("wrong_unit", "unit", "degree"),
        ("out_of_range", "position", 201),
        ("stale_configuration", "configuration_sha256", "0" * 64),
        ("missing_physics", "requires", ["inventory"]),
        ("missing_inventory", "requires", ["physics.interactive"]),
        ("unknown_capability", "requires", ["physics.interactive", "inventory", "xyz"]),
        ("unknown_predicate", "acceptance", "elapsed_time"),
        ("motion_only", "acceptance", "settled_motion"),
        ("forged_verdict", "delivered", True),
    ):
        cell = deepcopy(original)
        cell["project.json"][field] = value
        reject(name, cell, field)

    for name, shifts in (
        ("wrong_resource", {"east": [[0, 2000]]}),
        ("gap", {"west": [[0, 100], [101, 2100]]}),
        ("overlap", {"west": [[0, 1501], [1500, 2000]]}),
        ("short", {"west": [[0, 1500]]}),
    ):
        cell = deepcopy(original)
        cell["project.json"]["requires"].append("factory")
        cell["project.json"]["shifts"] = shifts
        reject(name, cell, "shifts")

    damaged = deepcopy(original)
    damaged["model.xml"] += " "
    reject("changed_asset", damaged, "Invalid artifact path or content hash")

    # Refresh every reference so these failures must come from semantic checks.
    for name, diagnostic in (
        ("missing_actuator", "Missing actuator binding"),
        ("invalid_model", "Expected MJCF root"),
        ("zero_support", "Expected distinct transfer stations"),
    ):
        cell = deepcopy(original)
        config = cell["configuration.json"]
        if name == "missing_actuator":
            del config["bindings"]["axis-west"]["actuator"]
        elif name == "invalid_model":
            cell["model.xml"] = "<invalid/>"
        else:
            config["live_transfer"]["minimum_support_n"] = 0
        repin(cell)
        reject(name, cell, diagnostic)

    line = project.parent / "transfer-line"
    for name, diagnostic in (
        ("replace_goal", "pinned batch goal"),
        ("wrong_owner", "selected machine"),
        ("missing_target", "complete position"),
        ("retry_changes_driver", "Invalid batch station"),
        ("short_dwell", "sufficient dwell"),
        ("no_support", "Invalid batch limits"),
        ("missing_stock", "one piece per reserved lot"),
        ("dispatch_limit", "warehouse capacity"),
    ):
        cell = inputs(line)
        config = cell["configuration.json"]
        batch = config["live_batch"]
        if name == "replace_goal":
            cell["project.json"]["position"]["slide2"] = 90
        elif name == "wrong_owner":
            batch["owner"] = "other"
        elif name == "missing_target":
            del batch["steps"][0]["position"]["slide2"]
        elif name == "retry_changes_driver":
            batch["steps"][0]["clearance"]["slide2"] = 90
        elif name == "short_dwell":
            cell["machine-package.json"]["actions"][0]["completion"]["dwell_s"] = 0.01
        elif name == "no_support":
            batch["minimum_support_n"] = 0
        elif name == "missing_stock":
            config["live_inventory"]["initial"].pop()
        else:
            config["live_inventory"]["warehouse"]["dispatch_per_tick"] = 9
        repin(cell)
        reject("batch_" + name, cell, diagnostic)

    for name, field, value, diagnostic in (
        ("duplicate_payload", "payload", "carton1", "Invalid batch station"),
        ("duplicate_lot", "lot", "carton1", "Invalid batch station"),
        ("driver_as_support", "support", "pusher2", "Invalid batch station"),
        ("unknown_driver", "driver_axis", "absent", "Unknown driver axis"),
        ("wrong_stage", "stage", 1, "Unknown batch stage"),
    ):
        cell = inputs(line)
        cell["configuration.json"]["live_batch"]["loads"][1][field] = value
        repin(cell)
        reject("batch_" + name, cell, diagnostic)

    yard = inputs(project.parent / "shipping-yard")
    incoming = deepcopy(yard)
    incoming["configuration.json"]["live_batch"]["loads"][0]["lot"] = "out1"
    repin(incoming)
    reject("batch_receive_existing_lot", incoming, "new lot")
    # Departure must be observed on the moving carrier, never a static substitute.
    yard["configuration.json"]["live_batch"]["loads"][4]["support"] = "receiving"
    repin(yard)
    reject("batch_static_carrier", yard, "Invalid batch station")
    rejected.extend(check_batch_replay(service, line, work))

    reject("missing_kit", original, "runtime.json", "--html", "absent")
    output.mkdir()
    previous = output / "result.json"
    previous.write_bytes(b"retained")
    reject("existing_output", original, "output")
    assert list(output.iterdir()) == [previous] and previous.read_bytes() == b"retained"
    return rejected
