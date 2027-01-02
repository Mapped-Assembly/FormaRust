"""Challenge the installed workcell entry point before accepting its evidence."""

from __future__ import annotations

import json
import subprocess
from copy import deepcopy
from pathlib import Path
from xml.etree import ElementTree as ET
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


def reject_record(
    service: Path, source: Path, work: Path, body: str, diagnostic: str
) -> None:
    """Renew the ZIP pins so a hash mismatch cannot mask a replay failure."""
    with ZipFile(source) as archive:
        files = {name: archive.read(name) for name in archive.namelist()}
    assert files["run.json"] != body.encode()
    files["run.json"] = body.encode()
    manifest = json.loads(files["package.json"])
    manifest["files"]["run.json"] = {"bytes": len(body.encode()), "sha256": digest(body)}
    files["package.json"] = encode(manifest).encode()
    forged = work / "modified.zip"
    with ZipFile(forged, "w", ZIP_DEFLATED) as archive:
        for name, data in files.items():
            archive.writestr(name, data)
    probe = subprocess.run(
        [service, "live", "inspect", forged],
        text=True,
        capture_output=True,
        timeout=60,
    )
    assert probe.returncode == 1 and diagnostic in probe.stderr, probe.stderr
    assert not probe.stdout


def check_trial_replay(service: Path, projects: Path, work: Path) -> list[str]:
    """Challenge the compiled hardware and the final decisions in both trials."""
    rejected = check_locator_bindings(service, projects / "locator-clear/locator", work)
    for case, diagnostic in (
        ("locator-missing", "Program evidence or commands differ from replay"),
        ("moisture-paired", "Study checkpoint differs from recomputed evidence"),
    ):
        source = projects / case / "native/final.forma.zip"
        with ZipFile(source) as archive:
            body = archive.read("run.json").decode()
        # Preserve all numerical bytes while changing failed verdicts to passes.
        forged = body.replace('"status":"failed"', '"status":"passed"')
        reject_record(service, source, work, forged, diagnostic)
        rejected.append(case + "_forged_verdict")
    return rejected


def reject_project(service: Path, work: Path, cell: Json, diagnostic: str) -> None:
    """Recompute input hashes and require a preflight error with no published output."""
    repin(cell)
    source, output = work / "invalid", work / "output"
    write_package(source, cell)
    reply = subprocess.run(
        [service, "live", "project", source, output],
        text=True,
        capture_output=True,
        timeout=60,
    )
    assert reply.returncode == 1 and diagnostic in reply.stderr, reply.stderr
    assert not reply.stdout and not output.exists()


def check_production_replay(service: Path, projects: Path, work: Path) -> list[str]:
    """Recompute all pins before challenging the proposed route and measured production ledger."""
    rejected = []
    for name, change in (
        ("brackets", "goal"), ("brackets", "no_proof"), ("brackets", "dwell"),
        ("brackets", "weld"), ("brackets", "missing_tool"),
        ("gantry-shelter", "duplicate"), ("gantry-freight", "occupied"),
        ("gantry-freight", "mass"), ("gantry-brackets", "supply"),
    ):
        cell = inputs(projects / f"{name}-clear" / name)
        plan = cell["configuration.json"]["live_production"]
        diagnostic = "Invalid production plan"
        if change == "goal":
            cell["project.json"]["position"]["axis-quill"] += 1
            diagnostic = "Position differs from pinned production goal"
        elif change == "no_proof":
            steps = plan["machining"]["steps"]
            assert steps.pop(-2)["phase"] == "proof"
        elif change == "dwell":
            plan["machining"]["dwell_s"] = 1e22
        elif change == "missing_tool":
            drill = next(op for op in plan["order"]["operations"] if op["id"] == "drill")
            drill["tools"]["jig"] = 2
        elif change == "duplicate":
            join = plan["gantry"]["batches"][0]
            join["inputs"][1] = join["inputs"][0]
        elif change == "occupied":
            manifest = next(u for u in plan["gantry"]["units"] if u["resource"] == "manifest")
            plan["gantry"]["batches"][0]["target_mm"] = manifest["cell_mm"]
        elif change == "supply":
            plan["order"]["stock"]["blank"] += 1
        else:
            diagnostic = "Invalid production geometry"
            model = ET.fromstring(cell["model.xml"])
            if change == "weld":
                ET.SubElement(ET.SubElement(model, "equality"), "weld", body1="bolt-1", body2="blank-1")
            else:
                (parcel,) = model.findall(".//body[@name='parcel-1']/inertial")
                parcel.set("mass", "0.030")
            cell["model.xml"] = ET.tostring(model, encoding="unicode") + "\n"
        reject_project(service, work, cell, diagnostic)
        rejected.append(f"{name}_invalid_{change}")

    for name in ("brackets", "gantry-freight"):
        source = projects / f"{name}-clear/pending/native/start.forma.zip"
        mid = cursor(source)
        state = mid["inventory"]["production"]
        pending = state["reservation"]
        reject_dispatch(service, source, work / f"{name}-after.zip", {
            "owner": pending["machine"], "operation": "early", "expected_revision": state["verified"],
            "tick": mid["tick"], "action": {"kind": "dispatch", "reservation": pending["inputs"][0],
                                            "shipment": pending["output"], "destination": "dock"},
        })
        rejected.append(f"{name}_early_dispatch")

    for name, variant, change in (
        ("brackets", "clear", "cut"), ("brackets", "clear", "scrap"),
        ("brackets", "missing-lock", "proof"), ("brackets", "weak-press", "reservation"),
        ("gantry-brackets", "clear", "lineage"), ("gantry-shelter", "clear", "support"),
        ("gantry-freight", "clear", "stock"), ("gantry-brackets", "slip", "grip"),
    ):
        source = projects / f"{name}-{variant}/native/final.forma.zip"
        record = cursor(source)
        state = record["inventory"]["production"]
        last = state["trace"][-1]
        if change == "cut":
            first = next(s for s in state["trace"] if s["phase"] == "bore")
            first["cutting_ticks"] = 0
        elif change == "scrap":
            state["scrap"].pop()
        elif change == "proof":
            last["parts"][1]["bolt_n"] = 0.3924
        elif change == "reservation":
            state["reservation"] = None
        elif change == "lineage":
            state["receipts"][-1]["bodies"] = state["receipts"][-2]["bodies"]
        elif change == "support":
            last["stacks"][0]["support_n"] = 0
        elif change == "stock":
            state["stock"]["dispatched"] += 1
        else:
            last["minimum_grip_n"] = 0.1
        reject_record(service, source, work, encode(record),
                      "Production evidence or command history differs from replay")
        rejected.append(f"{name}_forged_{change}")
    return rejected


def check_locator_bindings(service: Path, project: Path, work: Path) -> list[str]:
    """Reject repinned hardware that changes the gantry frame or applied load."""
    rejected = []
    for name, original, modified, diagnostic in (
        ("axis", 'axis="1 0 0"', 'axis="-1 0 0"', "Expected aligned XYZ gantry slides"),
        ("cable", 'stiffness="20"', 'stiffness="10"', "Invalid proof load cable"),
    ):
        cell = inputs(project)
        assert original in cell["model.xml"]
        cell["model.xml"] = cell["model.xml"].replace(original, modified, 1)
        reject_project(service, work, cell, diagnostic)
        rejected.append("locator_invalid_" + name)
    return rejected


def reject_dispatch(service: Path, mid: Path, after: Path, dispatch: Json) -> None:
    """An inventory transaction cannot bypass a physical transfer predicate."""
    replies = subprocess.check_output(
        [service, "live", "inventory", mid, after],
        input=encode([{"request": encode({"apply": dispatch})}]).encode(),
        timeout=60,
    )
    (reply,) = json.loads(replies)["inventory_replies"]
    assert not reply["ok"] and reply["error"]["code"] == "EVIDENCE_REQUIRED"
    assert after.read_bytes() == mid.read_bytes()


def check_routing_replay(service: Path, projects: Path, work: Path) -> list[str]:
    """Reject unsupported mechanisms, unauthorized consumption and forged physical evidence."""
    rejected = []
    for name, change in (
        ("warehouse", "goal"), ("warehouse", "weld"), ("warehouse", "quantity"),
        ("warehouse", "dock"), ("warehouse", "dwell"), ("contention", "mass"),
        ("contention", "guide"),
        ("contention", "competitors"), ("contention", "tool"),
    ):
        cell = inputs(projects / f"{name}-clear" / name)
        plan = cell["configuration.json"]["live_routing"]
        diagnostic = "Invalid routing geometry"
        if change == "goal":
            cell["project.json"]["position"]["axis-reach"] += 1
            diagnostic = "Position differs from pinned routing goal"
        elif change == "quantity":
            plan["transport"]["loads"][0]["quantity"] += 1
        elif change == "dock":
            plan["transport"]["loads"][1]["dock"] = plan["transport"]["loads"][0]["dock"]
        elif change == "dwell":
            plan["dwell_s"] = 1e22
            diagnostic = "Invalid routing plan"
        elif change == "competitors":
            plan["separation"]["competitors"].pop()
            diagnostic = "Invalid routing plan"
        elif change == "tool":
            plan["separation"]["sections"][1]["drives"][0]["axis"] = "axis-east-plate"
        else:
            model = ET.fromstring(cell["model.xml"])
            if change == "weld":
                ET.SubElement(ET.SubElement(model, "equality"), "weld", body1="pallet-express", body2="fork")
            elif change == "mass":
                (body,) = model.findall(".//body[@name='steel-plate']/inertial")
                body.set("mass", "0.0007")
            else:
                (guide,) = model.findall(".//joint[@name='feed-plate']")
                guide.set("axis", "0 1 0")
            cell["model.xml"] = ET.tostring(model, encoding="unicode") + "\n"
        reject_project(service, work, cell, diagnostic)
        rejected.append(f"{name}_invalid_{change}")

    for name in ("warehouse", "contention"):
        jam = projects / f"{name}-recovered/jam/native/start.forma.zip"
        mid = cursor(jam)
        stock = mid["inventory"]["routing"]["stock"]
        ((reservation, claim),) = stock["reservations"].items()
        if name == "warehouse":
            action = {"kind": "dispatch", "reservation": reservation,
                      "shipment": "premature", "destination": "order/express"}
        else:
            action = {"kind": "commit", "reservation": reservation,
                      "used": {**claim["amount"], "quantity": 600},
                      "product": "plate", "remainder": "offcut"}
        reject_dispatch(service, jam, work / f"{name}-after.zip", {
            "owner": claim["owner"], "operation": "early", "expected_revision": stock["revision"],
            "tick": mid["tick"], "action": action,
        })
        rejected.append(f"{name}_early_{action['kind']}")

    for name, variant, change in (
        ("warehouse", "blocked", "obstruction"), ("warehouse", "blocked", "reservation"),
        ("warehouse", "missed-pickup", "support"), ("warehouse", "clear", "shipment"),
        ("contention", "missing-clamp", "clamp"), ("contention", "reversed", "owner"),
        ("contention", "blocked", "conflict"), ("contention", "clear", "balance"),
    ):
        source = projects / f"{name}-{variant}/native/final.forma.zip"
        record = cursor(source)
        route = record["inventory"]["routing"]
        stock = route["stock"]
        row = route["trace"][-1]
        if change == "obstruction":
            row["obstruction_n"] = 0
        elif change == "reservation":
            stock["reservations"].clear()
        elif change == "support":
            row["loads"][0]["driver_n"] = 0.35
        elif change == "shipment":
            stock["history"]["events"][-1]["action"]["destination"] = "order/express"
        elif change == "clamp":
            row["clamp_n"] = 1
        elif change == "owner":
            stock["receipts"][0]["command"]["owner"] = "east"
        elif change == "conflict":
            route["conflicts"].clear()
        else:
            stock["lots"]["plate"]["quantity"] += 1
            stock["lots"]["ring"]["quantity"] -= 1
        reject_record(
            service, source, work, encode(record),
            "Routing evidence or command history differs from replay",
        )
        rejected.append(f"{name}_forged_{change}")
    return rejected


def check_lab_replay(service: Path, projects: Path, work: Path) -> list[str]:
    """Reject unphysical metering, invalid assay settings and forged decisions."""
    rejected = []
    for change in ("goal", "standard", "fit", "sample", "pump", "weld", "guide"):
        cell = inputs(projects / "lab-clear/lab")
        plan = cell["configuration.json"]["live_assay"]
        diagnostic = "Invalid metering geometry"
        if change == "goal":
            cell["project.json"]["position"]["axis-reach"] += 1
            diagnostic = "Position differs from pinned assay goal"
        elif change == "standard":
            plan["method"]["steps"][4]["draws"] = [[1, 2000]]
            diagnostic = "Expected ordered standards, independent control and triplicates"
        elif change == "fit":
            plan["method"]["min_r2"] = 0
            diagnostic = "Invalid assay calibration or stock identity"
        elif change == "sample":
            plan["benches"][1]["settings"]["sample"] = "S-17"
        elif change == "pump":
            pumps = plan["benches"][0]["pumps"]
            pumps[0]["axis"], pumps[1]["axis"] = pumps[1]["axis"], pumps[0]["axis"]
        else:
            model = ET.fromstring(cell["model.xml"])
            if change == "weld":
                equality = ET.SubElement(model, "equality")
                ET.SubElement(equality, "weld", body1="S-17", body2="fork")
            else:
                (guide,) = model.findall(".//body[@name='piston-water-1']/joint")
                guide.set("axis", "1 0 0")
            cell["model.xml"] = ET.tostring(model, encoding="unicode") + "\n"
        reject_project(service, work, cell, diagnostic)
        rejected.append("lab_invalid_" + change)

    partial = projects / "lab-mixed/fill/native/start.forma.zip"
    mid = cursor(partial)
    reject_dispatch(service, partial, work / "after.zip", {
        "owner": "lab", "operation": "early", "expected_revision": 0, "tick": mid["tick"],
        "action": {"kind": "dispatch", "reservation": "S-19", "shipment": "S-19", "destination": "dock"},
    })
    rejected.append("lab_early_dispatch")

    for change, variant in (
        ("dose", "mixed"), ("waste", "mixed-held"), ("support", "missed-pickup"),
        ("control", "mixed-held"), ("verdict", "missing-control"), ("tail", "missed-pickup"),
    ):
        source = partial if change == "dose" else projects / f"lab-{variant}/native/final.forma.zip"
        record = cursor(source)
        assay = record["inventory"]["assay"]
        if change == "dose":
            assay["benches"][2]["attempts"][-1]["actual_mg"][3] = 2000
        elif change == "waste":
            bench = assay["benches"][2]
            bench["stock_mg"][3] += 1600
            bench["waste_mg"] -= 1600
        elif change == "support":
            assay["bottles"][0]["fork_n"] = 0.28
        elif change == "control":
            assay["benches"][1]["readings"][-1]["passed"] = True
        elif change == "verdict":
            assay["status"] = "completed"
        else:
            record["remaining"] = [record["moves"][0]["request"]["parameters"]]
        reject_record(
            service, source, work, encode(record),
            "Assay evidence or command history differs from replay",
        )
        rejected.append("lab_forged_" + change)
    return rejected


def check_microquad_replay(service: Path, projects: Path, work: Path) -> list[str]:
    """Challenge passive hardware, early consumption and the saved assembly verdict."""
    clear = projects / "microquad-clear"
    rejected = []
    for change in ("weld", "spring", "guide", "direct_lift", "first_goal", "kit", "skip_proof"):
        cell = inputs(clear / "microquad")
        plan = cell["configuration.json"]["live_assembly"]
        diagnostic = "Invalid assembly geometry"
        if change == "first_goal":
            cell["project.json"]["position"]["axis-lift"] += 1
            diagnostic = "Position differs from pinned assembly goal"
        elif change == "kit":
            plan["kit"][1]["source"] = plan["kit"][0]["source"]
            diagnostic = "one distinct stock item per physical part"
        elif change == "skip_proof":
            del plan["steps"][-2]
            diagnostic = "Invalid assembly limits, tools or phase order"
        else:
            model = ET.fromstring(cell["model.xml"])
            if change == "weld":
                equality = ET.SubElement(model, "equality")
                ET.SubElement(equality, "weld", body1="mount-1", body2="frame")
            elif change == "spring":
                (pin,) = model.findall(".//body[@name='latch-2']/joint")
                pin.set("stiffness", "0")
            elif change == "guide":
                (guide,) = model.findall(".//body[@name='prop-3']/joint")
                guide.set("axis", "1 0 0")
            else:
                # The rig must load the mounts, never the board itself.
                (shoe,) = model.findall(".//geom[@name='shoe-1']")
                shoe.set("conaffinity", "5")
            cell["model.xml"] = ET.tostring(model, encoding="unicode") + "\n"
        reject_project(service, work, cell, diagnostic)
        rejected.append("microquad_invalid_" + change)

    partial = clear / "proof/native/start.forma.zip"
    mid = cursor(partial)
    part = mid["inventory"]["assembly"]["reservations"][0]
    reject_dispatch(service, partial, work / "after.zip", {
        "owner": "microquad", "operation": "early", "expected_revision": 0, "tick": mid["tick"],
        "action": {"kind": "dispatch", "reservation": part, "shipment": part, "destination": "dock"},
    })
    rejected.append("microquad_early_dispatch")

    for variant, change in (
        ("clear", "input_ids"), ("clear", "lineage"), ("clear", "proof"), ("clear", "tail"),
        ("misaligned", "seat"), ("missing-pin", "latch"), ("low-shoe", "verdict"),
    ):
        source = projects / f"microquad-{variant}/native/final.forma.zip"
        record = cursor(source)
        state = record["inventory"]["assembly"]
        if change == "lineage":
            state["lineage"].remove(state["product"])
        elif change == "input_ids":
            state["input_ids"].append(state["product"])
        elif change == "proof":
            state["trace"][-2]["load_n"] = 0
        elif change == "tail":
            record["remaining"] = [record["moves"][0]["request"]["parameters"]]
        elif change == "seat":
            next(s for s in state["seats"] if s["part"] == "header-r")["error_mm"] = 0
        elif change == "latch":
            state["joints"][2]["latch_n"] = 1
        else:
            state["status"] = "completed"
        reject_record(
            service, source, work, encode(record),
            "Assembly evidence or command history differs from replay",
        )
        rejected.append("microquad_forged_" + change)
    return rejected


def check_mill_bindings(service: Path, project: Path, work: Path) -> list[str]:
    """Reject fictitious metering, driven loads and changes to the pinned controls."""
    rejected = []
    for name, diagnostic in (
        ("density", "Invalid mill calibration"),
        ("reused_identity", "Material identities must be fresh"),
        ("radius", "Invalid process calibration"),
        ("fixed_roll", "Invalid process calibration"),
        ("displaced_cutter", "Invalid process calibration"),
        ("driven_skid", "Unsupported native servo semantics"),
        ("first_goal", "Position differs from pinned process goal"),
        ("clearance", "Recovery may only raise the obstruction once"),
    ):
        cell = inputs(project)
        process = cell["configuration.json"]["live_process"]
        recipe = process["materials"]
        if name == "density":
            recipe["linear_density_mg_per_mm"] = 0
        elif name == "reused_identity":
            recipe["output"]["roll"] = recipe["core"]["entity"]["id"]
        elif name == "radius":
            process["equipment"]["feed_radius_mm"] += 10
        elif name == "first_goal":
            cell["project.json"]["position"]["axis-feed-press"] -= 3
        elif name == "clearance":
            push = next(s for s in process["steps"] if s["phase"] == "push")
            push["clearance"]["axis-pusher"] -= 10
        else:
            model = ET.fromstring(cell["model.xml"])
            if name == "fixed_roll":
                (roll,) = model.findall(".//body[@name='roll']")
                (joint,) = roll.findall("joint")
                roll.remove(joint)
            elif name == "displaced_cutter":
                (edge,) = model.findall(".//body[@name='cutter']/geom[1]")
                edge.set("pos", "0 .017 0")
            else:
                (drive,) = model.findall(".//position[@name='servo-pusher']")
                drive.set("joint", "travel")
            cell["model.xml"] = ET.tostring(model, encoding="unicode") + "\n"
        reject_project(service, work, cell, diagnostic)
        rejected.append("mill_invalid_" + name)
    return rejected


def check_mill_replay(service: Path, projects: Path, work: Path) -> list[str]:
    """Challenge gate recovery and replayed quantity claims after renewing all pins."""
    rejected = check_mill_bindings(service, projects / "mill-clear/mill", work)

    jam = projects / "mill-recovered/retry/parent.zip"
    pending = cursor(jam)
    ledger = pending["inventory"]["process"]["ledger"]
    assert "pallet" in ledger["reservations"] and not ledger["loaded"]
    dispatch = {
        "owner": "mill",
        "operation": "early",
        "expected_revision": len(ledger["lifecycle"]["events"]),
        "tick": pending["tick"],
        "action": {
            "kind": "dispatch",
            "reservation": "pallet",
            "shipment": "pallet",
            "destination": "dock",
        },
    }
    reject_dispatch(service, jam, work / "after.zip", dispatch)
    rejected.append("mill_early_dispatch")
    for variant, change in (
        ("clear", "quantity"),
        ("clear", "input_ids"),
        ("clear", "lineage"),
        ("blocked", "shipment"),
        ("recovered", "obstruction"),
        ("wrong-stop", "retry"),
        ("missed-film", "waste"),
    ):
        source = projects / f"mill-{variant}/native/final.forma.zip"
        record = cursor(source)
        process = record["inventory"]["process"]
        ledger = process["ledger"]
        if change == "quantity":
            ledger["cloth_mg"] += 1
            ledger["trim_mg"] -= 1
        elif change == "input_ids":
            ledger["input_ids"] = ["roll"]
        elif change == "lineage":
            ledger["lineage"].remove("yarn")
        elif change == "shipment":
            ledger["shipped"] = True
        elif change == "obstruction":
            (jammed,) = [r for r in process["trace"] if r["motion"] == "timed_out"]
            jammed["obstruction_n"] = 0
        elif change == "retry":
            process["retry"] = True
        else:
            ledger["film_waste_mm"] = 0
        reject_record(
            service, source, work, encode(record),
            "Process evidence or command history differs from replay",
        )
        rejected.append("mill_forged_" + change)
    return rejected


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
    reject_dispatch(service, mid, after, dispatch)
    resumed = work / "resumed.zip"
    subprocess.check_output(
        [service, "live", "resume", after, str(result["tick"] - tick), resumed],
        timeout=60,
    )
    assert resumed.read_bytes() == end.read_bytes()
    rejected = ["batch_early_dispatch"]

    original = cursor(end)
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
        reject_record(service, end, work, encode(record), diagnostic)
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
