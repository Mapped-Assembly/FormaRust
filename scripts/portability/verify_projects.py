"""Qualify installed projects on native, offline worker and Three.js hosts."""

from __future__ import annotations

import argparse
import hashlib
import json
import math
import os
import shutil
import subprocess
from collections import Counter
from pathlib import Path
from tempfile import TemporaryDirectory
from xml.etree import ElementTree as ET

from instance_motion import Json, write_package
from lab_evidence import lab_evidence, pending_fill
from live_checkpoint import cursor
from microquad_evidence import mechanics, microquad_evidence
from mill_evidence import mill_evidence
from playwright.sync_api import Browser, sync_playwright
from production_evidence import PRODUCTION, RESUME_PRODUCTION, pending_production, production_evidence
from project_hosts import compare_hosts
from project_rejections import (
    check_lab_replay,
    check_microquad_replay,
    check_mill_replay,
    check_production_replay,
    check_rejections,
    check_routing_replay,
    check_trial_replay,
    inputs,
    repin,
)
from routing_evidence import jam_evidence, routing_evidence
from trial_evidence import locator_evidence, moisture_evidence

# Mechanical interventions change only MJCF. Policy and stock controls
# separately vary the pinned inputs and leave the hardware intact.
OBSTACLE = (".//body[@name='barrier2']", "pos", ".085 .12 .021")
GATE = (".//body[@name='gate']", "pos", ".91 0 .02")
SHORT_DRAW = (".//body[@name='sample-3']", "pos", ".189 .079 .099")
ROUTING = ("warehouse", "contention")
PALLET_GATE = (".//body[@name='gate']", "pos", "-.13 0 .064")
PLATE_GATE = (".//body[@name='gate']", "pos", "0.009 -0.0032 0.001")
INTERVENTIONS = {
    "warehouse": {
        "recovered": [PALLET_GATE],
        "blocked": [PALLET_GATE, (".//position[@name='servo-gate']", "forcerange", "-.001 .001")],
        "missed-pickup": [],
        "priority": [],
    },
    "contention": {
        "reversed": [],
        "recovered": [PLATE_GATE],
        "blocked": [PLATE_GATE, (".//position[@name='servo-gate']", "forcerange", "-.00001 .00001")],
        "missing-clamp": [(".//body[@name='clamp']", "pos", "0 0.013 0.0095")],
    },
    "lab": {
        "mixed": [SHORT_DRAW],
        "mixed-held": [SHORT_DRAW],
        "missing-control": [],
        "missed-pickup": [(".//geom[@name='saddle']", "pos", "0 0 -.017")],
        "blocked-drain": [(".//body[@name='drain-1']", "pos", "-.102 .079 .13")],
    },
    "microquad": {
        "missed-drive": [(".//body[@name='drive-2']", "pos", ".097 .0325 .018")],
        "misaligned": [(".//body[@name='header-r']", "pos", ".014 0 .03")],
        "missing-pin": [(".//geom[@name='bolt-3']", "conaffinity", "0")],
        "low-shoe": [(".//geom[@name='shoe-4']", "pos", "-.0325 -.0325 -.01")],
    },
    "yard": {"blocked": [(".//geom[@name='stop']", "pos", ".098 0 .04")]},
    "rotary": {
        "blocked": [(".//body[@name='rotary-stop']", "pos", "-.15 0.081 0")]
    },
    "transfer-line": {
        "recovered": [OBSTACLE],
        "blocked": [
            OBSTACLE,
            (".//position[@name='clear2']", "forcerange", "-.001 .001"),
        ],
        "miss": [(".//body[@name='pusher9']", "pos", "0 .96 .06")],
    },
    "shipping-yard": {
        "blocked": [(".//body[@name='stop']", "pos", "-2.1 1.2 0")],
        "departure-jam": [(".//body[@name='stop']", "pos", "5.4 0 -.95")],
    },
    "mill": {
        "recovered": [GATE],
        "blocked": [GATE, (".//position[@name='servo-gate']", "forcerange", "-.001 .001")],
        "wrong-stop": [(".//body[@name='closer']", "pos", "1.03 0 .19")],
        "narrow": [(".//body[@name='cutter']", "pos", "0 .175 .4")],
        "missed-film": [(".//body[@name='film-press']", "pos", ".53 0 .565")],
        "missed-pack": [(".//body[@name='closer']", "pos", "1.23 0 .45")],
        # A sharper carrier response breaks support during transport even
        # though the skid eventually arrives inside the dock tolerance.
        "slip": [(".//position[@name='servo-pallet']", "kp", "100000")],
    },
    **PRODUCTION,
}


def digest(file: Path) -> str:
    """Hash original bytes, including every checkpoint attachment."""
    return hashlib.sha256(file.read_bytes()).hexdigest()


def intervene(project: Path, variant: str) -> None:
    """Change one physical condition or instruction sequence and renew the pins."""
    cell = inputs(project)
    if (project.name, variant) == ("locator", "missing"):
        # Omit only the second placement. Keep the loose part and proof pull.
        steps = cell["configuration.json"]["live_program"]["steps"]
        assert len(steps) == 23
        del steps[11:21]
    elif (project.name, variant) == ("warehouse", "priority"):
        loads = cell["configuration.json"]["live_routing"]["transport"]["loads"]
        (north,) = [lot for lot in loads if lot["lot"] == "north"]
        north["priority"] = 6
    elif (project.name, variant) == ("contention", "reversed"):
        cell["configuration.json"]["live_routing"]["separation"]["competitors"].reverse()
    elif project.name == "lab" and variant == "missing-control":
        cell["configuration.json"]["live_assay"]["benches"][0]["settings"]["control_mg"] = 0
    else:
        if project.name == "lab" and variant in {"mixed", "mixed-held"}:
            benches = cell["configuration.json"]["live_assay"]["benches"]
            benches[1]["settings"]["detector_bias"] = 0.078
            for lane in (1, 2):
                benches[lane]["settings"]["retry"] = variant == "mixed"
        model = ET.fromstring(cell["model.xml"])
        if (project.name, variant) == ("warehouse", "missed-pickup"):
            # Keep the moving stem and remove the lift attachment.
            (fork,) = model.findall(".//body[@name='fork']")
            for geom in fork.findall("geom"):
                fork.remove(geom)
            ET.SubElement(fork, "geom", name="bare-stem", pos="0 0 -.024",
                          size=".003 .0065 .008", conaffinity="7", rgba=".57 .67 .72 1")
        for selector, attribute, value in INTERVENTIONS[project.name][variant]:
            (item,) = model.findall(selector)
            assert item.get(attribute) not in (None, value)
            item.set(attribute, value)
        cell["model.xml"] = ET.tostring(model, encoding="unicode") + "\n"
    repin(cell)
    write_package(project, cell)


def native(service: Path, kit: Path, project: Path, out: Path) -> Json:
    """Run before installing the viewer. Require identical bytes after adding the kit."""
    with TemporaryDirectory() as tmp:
        root = Path(tmp)
        exe = shutil.copy2(service, root / "forma-service")
        lib = "libmujoco.so.4.1.0"
        search = map(Path, os.environ["LD_LIBRARY_PATH"].split(os.pathsep))
        shutil.copy2(next(p / lib for p in search if (p / lib).is_file()), root / lib)
        shutil.copytree(project, root / "inputs")

        def run(dest: str, *flags: str) -> Json:
            """Use no service, browser tools, legacy packages or checkout on PATH."""
            reply = subprocess.run(
                [exe, "live", "project", "inputs", dest, *flags],
                cwd=root,
                env={"LD_LIBRARY_PATH": tmp, "PATH": tmp},
                capture_output=True,
                text=True,
                timeout=180,
                check=False,
            )
            assert reply.returncode == 0, reply.stderr
            return json.loads(reply.stdout)

        result = run("plain")
        shutil.copytree(kit, root / "kit")
        assert run("export", "--html", "kit") == result
        for name in ("start.forma.zip", "final.forma.zip", "result.json"):
            assert (root / "plain" / name).read_bytes() == (
                root / "export" / name
            ).read_bytes()
        assert not (root / "plain/world.html").exists()
        shutil.copytree(root / "export", out)
    assert result == json.loads((out / "result.json").read_bytes())
    assert result["project_sha256"] == digest(project / "project.json")
    assert result["start_sha256"] == digest(out / "start.forma.zip")
    assert result["final_sha256"] == digest(out / "final.forma.zip")
    return result


def verify_claims(inventory: Json, owner: str) -> None:
    """Compare claims against reservations, the selected instance and the current ticket."""
    if "routing" in inventory or "reservations" in inventory:
        stock = inventory["routing"]["stock"] if "routing" in inventory else inventory
        assert stock["claims"] == {
            key: {**hold, "kind": "transferable_hold"}
            for key, hold in stock["reservations"].items()
        }
        return
    if "production" in inventory:
        state = inventory["production"]
        ticket = state["reservation"] or {}
        inputs, tools = ticket.get("inputs", []), ticket.get("tools", [])
    else:
        (state,) = inventory.values()
        if "process" in inventory:
            state = state["ledger"]
        inputs, tools = state["reservations"], []
    assert len(inputs) + len(tools) == len(state["claims"])
    assert state["claims"] == {
        lot: {"kind": kind, "owner": owner, "lot": lot}
        for kind, lots in (("exclusive_input", inputs), ("exclusive_tool", tools))
        for lot in lots
    }


def batch_evidence(project: Path, variant: str, start: Json, end: Json, result: Json) -> Json:
    """Check each physical load against its authored goal, receipts and final stock."""
    plan = json.loads((project / "configuration.json").read_bytes())["live_batch"]
    stock = end["inventory"]
    batch = stock["batch"]
    assert start["profile"] == end["profile"] == "interactive-batch/1"
    assert stock == result["inventory"]
    assert batch["status"] == ("completed" if result["accepted"] else "blocked")
    assert result["rejection"] == (None if result["accepted"] else "UNCONFIRMED")
    before = start["inventory"]
    assert before["batch"]["status"] == "running" and not before["batch"]["trace"]
    assert not before["history"]["events"]
    evidence = {
        "reserve": "reservation",
        "dispatch": "settled_at_destination",
        "receive": "settled_at_dock",
    }
    for receipt in stock["receipts"]:
        assert receipt["engine"] == receipt["mode"] == "mujoco"
        assert receipt["evidence"] == evidence[receipt["command"]["action"]["kind"]]
    assert all(r["evidence"] == "reservation" for r in before["receipts"])
    trace = batch["trace"]
    moves = end["moves"]
    assert trace[-1]["tick"] == end["tick"]
    for row, move in zip(trace, moves, strict=True):
        goal = plan["steps"][row["stage"]]
        expected = dict(goal["position"])
        if row["clearance"]:
            # A contact on one lane cannot authorize lifting the other nine.
            assert set(trace[0]["obstruction_n"]) == {"lift2"}
            assert trace[0]["obstruction_n"]["lift2"] > 0
            expected["lift2"] = goal["clearance"]["lift2"]
        assert move["request"]["parameters"] == expected
        assert row["motion"] == move["status"]
        assert abs(row["tick"] * end["timestep"] - move["time_s"]) < 1e-8

    line = project.name == "transfer-line"
    if line:
        outbound = {f"carton{i}" for i in range(1, 11)}
        inbound = set()
        failed = {"blocked": {"carton2"}, "miss": {"carton9"}}.get(variant, set())
        retry = variant in {"recovered", "blocked"}
        assert [r["clearance"] for r in trace] == ([False, True] if retry else [False])
        if retry:
            lane = trace[0]["measurements"][1]
            assert lane["lot"] == "carton2" and lane["driver_contact"]
            assert 64 < lane["position_mm"][0] < 66 and not trace[0]["verified"]
        elif variant == "miss":
            assert abs(result["feedback"]["positions"]["slide9"] - 100) < 0.25
    else:
        outbound = {f"out{i}" for i in range(1, 5)}
        inbound = {f"in{i}" for i in range(1, 5)}
        failed = set() if variant == "clear" else outbound
        assert [r["stage"] for r in trace] == list(range(1 if variant == "blocked" else 9))
        truck = result["feedback"]["positions"]["axis-truck"]
        if variant == "blocked":
            assert abs(truck) < 1 and batch["loads"][0]["driver_contact"]
        elif variant == "departure-jam":
            assert 0 < truck < 2000 and any(l["lost_support"] for l in batch["loads"])
        else:
            assert abs(truck - 7000) <= 40

    received = inbound if variant != "blocked" else set()
    shipped = outbound - failed
    assert set(before["lots"]) == outbound
    assert {r["lot"] for r in before["reservations"].values()} == outbound
    assert {r["lot"] for r in stock["reservations"].values()} == failed
    assert set(stock["lots"]) == received | failed
    assert len(stock["reservations"]) == len(failed)
    expected = {("receive", lot) for lot in received} | {("dispatch", lot) for lot in shipped}
    events = stock["history"]["events"]
    assert len(events) == len(expected)
    for event in events:
        action = event["action"]
        expected.remove((action["kind"], action.get("id", action.get("delivery"))))
        if action["kind"] == "dispatch":
            assert event["tick"] == end["tick"]
    assert not expected

    obs = result["feedback"]["observations"]
    assert obs["body_contact_pairs_complete"] == obs["contact_pairs_complete"] == 1
    assert {l["lot"] for l in batch["loads"]} == inbound | outbound
    for spec, load in zip(plan["loads"], batch["loads"], strict=True):
        lot = spec["lot"]
        assert lot == load["lot"] == load["payload"]
        coords = [obs[f"body:{lot}:{axis}_mm"] for axis in "xyz"]
        if lot not in shipped | received:
            assert load["status"] in {"pending", "loaded", "reserved"}
            if line:
                assert load["driver_contact"] == (variant == "blocked")
                assert abs(coords[0] - (65 if variant == "blocked" else 28)) < 1
            continue
        assert load["status"] == ("received" if lot in received else "dispatched")
        assert load["driver_contact"] and load["peak_driver_n"] > 0
        assert not load["lost_support"] and load["support_n"] >= (0.7 if line else 3000)
        assert load["separation_mm"] > (23 if line else 1)
        assert (load["stable_samples"] - 1) * end["timestep"] >= (0.18 if line else 0.15)
        goal = spec.get("departure_mm", spec["destination_mm"])
        for pos, target, limit in zip(coords, goal, plan["tolerance_mm"], strict=True):
            assert abs(pos - target) <= limit
        pair = json.dumps(sorted([lot, spec["support"]]), separators=(",", ":"))
        assert obs[f"body_contact:{pair}"] >= (0.7 if line else 3000)
    return {
        "received": sorted(received),
        "dispatched": sorted(shipped),
        "reserved": sorted(failed),
        "boundaries": [row["tick"] for row in trace],
    }


def fork_recovery(browser: Browser, service: Path, kit: Path, case: Path) -> Json:
    """Fork at the automatic retry and verify inherited and pending request owners."""
    work = case / "retry"
    work.mkdir()
    start = case / "native/start.forma.zip"
    final = case / "native/final.forma.zip"
    terminal = cursor(final)
    process = terminal["inventory"].get("process")
    plan = process or terminal["inventory"]["batch"]
    (jam,) = [row for row in plan["trace"] if row["motion"] == "timed_out"]
    tick = jam["tick"]
    parent, child, result = (work / name for name in ("parent.zip", "child.zip", "end.zip"))
    html = work / "retry.html"

    def live(*args: object) -> Json:
        """Execute one installed CLI operation on a fresh owner."""
        output = subprocess.check_output([service, "live", *map(str, args)], timeout=180)
        return json.loads(output)

    live("resume", start, tick, parent)
    # A normal restart from the jam must match the uninterrupted run.
    resumed = work / "resumed.zip"
    live("resume", parent, terminal["tick"] - tick, resumed)
    assert resumed.read_bytes() == final.read_bytes()
    live("fork", parent, child)
    inherited, fork = cursor(parent), cursor(child)
    assert fork["tick"] == tick and fork["inventory"] == inherited["inventory"]
    assert [move["status"] for move in fork["moves"][-2:]] == ["timed_out", "accepted"]
    history = inherited["moves"][:-1]
    assert history == fork["moves"][:-1] == terminal["moves"][:len(history)]
    pending_id = inherited["moves"][-1]["request"]["request_id"]
    assert pending_id != fork["moves"][-1]["request"]["request_id"]
    if process:
        pending = inherited["inventory"]["process"]
        assert pending["status"] == "running" and pending["retry"]
        assert pending["trace"][-1] == jam
        ledger = pending["ledger"]
        assert ledger["wrapped"] and not ledger["packed"] and not ledger["shipped"]
        events = ledger["lifecycle"]["events"]
        assert [e["operation"] for e in events] == ["cut", "wrap"]
        assert events == process["ledger"]["lifecycle"]["events"][:2]
    (edge,) = fork["lineage"]
    assert edge["fork_tick"] == tick and edge["parent_sha256"] == digest(parent)
    reply = live("resume", child, terminal["tick"] - tick, result)
    end = cursor(result)
    assert end["lineage"] == fork["lineage"]
    for key in ("integration", "inventory", "controls", "tick"):
        assert end[key] == terminal[key]
    live("html", child, kit, html)
    hosts = compare_hosts(browser, html, child, work, False, start_tick=tick)
    assert hosts["lineage"] == fork["lineage"] and hosts["receipts"] == reply["receipts"]
    assert hosts["inventory"] == terminal["inventory"]
    for name in ("headless.zip", "three.zip"):
        assert (work / name).read_bytes() == result.read_bytes()
    assert live("inspect", work / "three.zip")["lineage"] == fork["lineage"]
    assert digest(parent) == edge["parent_sha256"]
    return {
        "fork_tick": tick,
        "exact_resumed_checkpoint": True,
        "parent_sha256": digest(parent),
        "child_sha256": digest(child),
        "final_sha256": digest(result),
        "lineage": fork["lineage"],
        "webgl_draws": hosts["webgl_draws"],
    }


def compare_checkpoints(
    browser: Browser, service: Path, out: Path, result: Json, end: Json, *, start_tick: int = 0
) -> Json:
    """Require both browser hosts to return the exact native save and reopen it."""
    initial = out / "native/start.forma.zip"
    final = out / "native/final.forma.zip"
    transfer = result["acceptance"] == "confirmed_transfer"
    automatic = result["acceptance"] in {
        "confirmed_batch", "measured_process", "verified_assembly", "measured_assay",
        "verified_routing", "verified_production",
    }
    study = result["acceptance"] == "retention_gain"
    worker = out / "wasm"
    worker.mkdir()
    checks = compare_hosts(
        browser, out / "native/world.html", initial, worker, transfer, start_tick=start_tick
    )
    assert checks.pop("final_feedback") == result["feedback"], (
        "Native and worker observations diverged"
    )
    assert checks.pop("inventory") == (result["inventory"] if automatic else None)
    trial = {key: result[key] for key in ("program", "study", "result") if key in result}
    assert checks.pop("trial") == (trial or None)
    assert checks["seed_sha256"] == digest(initial)
    assert checks["checkpoint_sha256"] == result["final_sha256"]
    assert checks["tick"] == result["tick"]
    assert checks["lineage"] == end.get("lineage", [])
    # Worker request snapshots may be keyed by request ID rather than time.
    assert Counter((m["action_id"], m["status"]) for m in checks["moves"]) == Counter(
        (m["request"]["action_id"], m["status"]) for m in ([] if study else end["moves"])
    )
    receipts = checks.pop("receipts")
    for save in ("headless.zip", "three.zip"):
        returned = worker / save
        assert returned.read_bytes() == final.read_bytes(), save
        # Reopen in a fresh native solver. Rebuilding the journal and saving
        # again without advancing time must preserve every byte.
        reopened = worker / f"reopened-{save}"
        reply = json.loads(
            subprocess.check_output(
                [service, "live", "resume", returned, "0", reopened], timeout=180
            )
        )
        assert reply["tick"] == end["tick"] and reply["status"] == "waiting_for_action"
        if study:
            assert reply["study"] == result["study"] and reply["result"] == result["result"]
        else:
            assert reply["revision"] == end["revision"]
            assert reply["positions"] == result["feedback"]["positions"]
            assert reply.get("program") == result.get("program")
        assert reply["receipts"] == receipts
        assert reopened.read_bytes() == final.read_bytes(), save
    return {
        **checks,
        "exact_reopened_checkpoint": True,
        "exact_receipts": True,
        "exact_native_checkpoint": True,
    }


def resume_at(
    browser: Browser, service: Path, kit: Path, case: Path, result: Json, stage: str, tick: int
) -> tuple[Json, Json]:
    """Interrupt one continuous motion and compare all three continuations with the original."""
    work = case / stage
    native = work / "native"
    native.mkdir(parents=True)
    partial, resumed = native / "start.forma.zip", native / "final.forma.zip"
    end = cursor(case / "native/final.forma.zip")
    assert 0 < tick < end["tick"]
    reply = json.loads(subprocess.check_output(
        [service, "live", "resume", case / "native/start.forma.zip", str(tick), partial], timeout=180
    ))
    mid = cursor(partial)
    assert mid["tick"] == tick == reply["tick"] and reply["status"] == "running"
    assert mid["profile"] == end["profile"] and mid["integration"] != end["integration"]
    subprocess.check_output(
        [service, "live", "resume", partial, str(end["tick"] - tick), resumed],
        timeout=180,
    )
    assert resumed.read_bytes() == (case / "native/final.forma.zip").read_bytes()
    subprocess.check_output(
        [service, "live", "html", partial, kit, native / "world.html"], timeout=180
    )
    checks = compare_checkpoints(browser, service, work, result, end, start_tick=tick)
    assert checks["initial_feedback"]["positions"] == reply["positions"]
    return mid, checks


def resume_proof(
    browser: Browser, service: Path, kit: Path, case: Path, result: Json, end: Json
) -> Json:
    """Interrupt a loaded, released kit before the proof dwell can authorize assembly."""
    trace = end["inventory"]["assembly"]["trace"]
    (proof,) = [row for row in trace if row["phase"] == "proof"]
    plan = json.loads((case / "microquad/configuration.json").read_bytes())["live_assembly"]
    dwell = math.ceil(plan["dwell_s"] / end["timestep"]) + 1
    tick = proof["tick"] - proof["settled_ticks"] + dwell // 2
    mid, checks = resume_at(browser, service, kit, case, result, "proof", tick)
    pending = mid["inventory"]["assembly"]
    assert pending["status"] == "running"
    assert pending["phase"] == "proof" and pending["trace"] == trace[:proof["stage"]]
    assert 0 < pending["measurements"]["proof_ticks"] == dwell // 2 < dwell
    assert not pending["verified"] and not pending["lifecycle"]["events"]
    assert pending["held"] == len(pending["reservations"]) == 18
    mechanics(case / "microquad", pending, checks.pop("initial_feedback"), raised=True)
    return checks


def trial(
    browser: Browser,
    service: Path,
    kit: Path,
    source: Path,
    out: Path,
    variant: str,
) -> Json:
    """Require real motion, independent physical evidence and identical return bytes."""
    out.mkdir()
    project = shutil.copytree(source, out / source.name)
    if variant != "clear":
        intervene(project, variant)
    spec = json.loads((project / "project.json").read_bytes())
    result = native(service, kit, project, out / "native")
    initial = out / "native/start.forma.zip"
    final = out / "native/final.forma.zip"
    start, end = cursor(initial), cursor(final)
    assert start["tick"] == 0 and end["tick"] == result["tick"] > 0
    assert start["integration"] != end["integration"]
    batch = spec["acceptance"] == "confirmed_batch"
    assert batch == (source.name in {"transfer-line", "shipping-yard"})
    process = spec["acceptance"] == "measured_process"
    assert process == (source.name == "mill")
    assembly = spec["acceptance"] == "verified_assembly"
    assert assembly == (source.name == "microquad")
    production = spec["acceptance"] == "verified_production"
    assert production == (source.name in PRODUCTION)
    assay = spec["acceptance"] == "measured_assay"
    assert assay == (source.name == "lab")
    routing = spec["acceptance"] == "verified_routing"
    assert routing == (source.name in ROUTING)
    automatic = batch or process or assembly or assay or routing or production
    if automatic:
        (trace,) = [
            end["inventory"][key]["trace"]
            for key in ("batch", "process", "assembly", "production", "assay", "routing")
            if key in end["inventory"]
        ]
        for row, move in zip(trace, end["moves"], strict=True):
            assert row["motion"] == move["status"]
            assert isinstance(row["physical_verified"], bool)
            assert row["verified"] is (move["status"] == "completed" and row["physical_verified"])
    assert len(start["moves"]) == 1
    assert start["moves"][0]["request"] == end["moves"][0]["request"]
    assert end["moves"][0]["request"]["parameters"] == (
        spec["position"] if automatic else {"position": spec["position"]}
    )
    assert start["target"] == end["target"] == result["target"]
    assert start.get("lineage", []) == end.get("lineage", [])
    assert end["target"]["instance_id"] == spec["instance"]
    assert end["target"]["configuration_sha256"] == spec["configuration_sha256"]
    blocked = variant in {"blocked", "departure-jam", "wrong-stop", "weak-press", "weak-quill", "no-spin"}
    assert result["accepted"] == (variant in {"clear", "recovered", "mixed", "priority", "reversed"})
    assert result["acceptance"] == spec["acceptance"]
    assert (
        result["motion"]
        == end["moves"][-1]["status"]
        == ("timed_out" if blocked else "completed")
    )
    transfer = spec["acceptance"] == "confirmed_transfer"
    if automatic or transfer:
        for checkpoint in (start, end):
            verify_claims(checkpoint["inventory"], spec["instance"])
    if not automatic:
        assert len(end["moves"]) == 1
    counts = {}
    if routing:
        counts = routing_evidence(project, variant, start, end, result)
    elif assay:
        counts = lab_evidence(project, variant, start, end, result)
    elif assembly:
        counts = microquad_evidence(project, variant, start, end, result)
    elif production:
        counts = production_evidence(project, variant, start, end, result)
    elif process:
        counts = mill_evidence(project, variant, start, end, result)
    elif batch:
        counts = batch_evidence(project, variant, start, end, result)
    elif transfer:
        stock = end["inventory"]
        assert stock == result["inventory"]
        assert len(start["inventory"]["reservations"]) == 1
        assert stock["transfer"]["driver_contact"]
        if blocked:
            assert result["rejection"] == "UNCONFIRMED"
            for key in ("reservations", "lots", "history", "receipts", "revision"):
                assert stock[key] == start["inventory"][key]
            assert stock["transfer"]["decision"] is None
        else:
            assert not stock["reservations"] and not stock["lots"]
            assert stock["transfer"]["status"] == "delivered"
            assert stock["transfer"]["stable_samples"] >= 10
            (event,) = stock["history"]["events"]
            assert (
                event["action"]["kind"] == "dispatch" and event["tick"] == end["tick"]
            )
    else:
        assert result["inventory"] is None
        feedback = result["feedback"]
        assert feedback["positions"]["axis-pivot-b"] == 0
        force = feedback["observations"].get('contact:["arm","stop"]', 0)
        assert (force > 0) == blocked
        error = abs(feedback["positions"]["axis-pivot-a"] - spec["position"])
        assert (error > 0.1) == blocked

    checks = compare_checkpoints(browser, service, out, result, end)
    if routing and variant == "recovered":
        mid, resumed = resume_at(browser, service, kit, out, result, "jam", counts["jam_tick"])
        jam_evidence(project, mid, end, resumed.pop("initial_feedback"))
        checks["jam_resume"] = resumed
    elif variant == "recovered":
        checks["retry_fork"] = fork_recovery(browser, service, kit, out)
    if assembly and variant == "clear":
        checks["proof_resume"] = resume_proof(browser, service, kit, out, result, end)
    if f"{source.name}-{variant}" in RESUME_PRODUCTION:
        mid, resumed = resume_at(browser, service, kit, out, result, "pending", counts["resume_tick"])
        pending_production(project, mid, end, resumed.pop("initial_feedback"))
        checks["production_resume"] = resumed
    if assay and variant == "mixed":
        trace = end["inventory"]["assay"]["trace"]
        (short,) = [row for row in trace if row["phase"] == "dispense" and row["round"] == 5]
        mid, resumed = resume_at(browser, service, kit, out, result, "fill", short["tick"])
        pending_fill(mid, short, resumed.pop("initial_feedback"))
        checks["fill_resume"] = resumed
    return {
        **checks,
        **counts,
        "acceptance": result["acceptance"],
        "accepted": result["accepted"],
        "motion": result["motion"],
        "rejection": result["rejection"],
        "position": result["feedback"]["positions"][end["target"]["axis"]],
        "unit": spec["unit"],
    }


def verify_trials(
    browser: Browser, service: Path, kit: Path, fixtures: Path, out: Path
) -> Json:
    """Run fresh #124 controls and recover each from a partial native checkpoint."""
    cases = {}
    variants = (
        ("locator", "clear"),
        ("locator", "missing"),
        ("moisture", "paired"),
        ("moisture", "rain-exclusion"),
    )
    for name, variant in variants:
        key = f"{name}-{variant}"
        case = out / key
        case.mkdir(parents=True)
        project = shutil.copytree(fixtures / name, case / name)
        missing = variant == "missing"
        if missing:
            intervene(project, variant)
        adverse = variant == "rain-exclusion"
        if adverse:
            # Only the selected cover changes. Both runs must preserve all
            # five paired balances and reach opposite decisions.
            path = project / "project.json"
            spec = json.loads(path.read_bytes())
            spec["scenario"] = variant
            path.write_bytes(json.dumps(spec, indent=2).encode() + b"\n")
        folder = case / "native"
        result = native(service, kit, project, folder)
        initial, final = folder / "start.forma.zip", folder / "final.forma.zip"
        start, end = cursor(initial), cursor(final)
        assert start["tick"] == 0 and end["tick"] == result["tick"] > 0
        assert result["accepted"] == (not missing and not adverse)
        spec = json.loads((project / "project.json").read_bytes())
        assert result["acceptance"] == spec["acceptance"]
        midpoint = end["tick"] // 2
        partial, resumed = folder / "partial.zip", folder / "resumed.zip"
        for source, ticks, dest in (
            (initial, midpoint, partial),
            (partial, end["tick"] - midpoint, resumed),
        ):
            subprocess.check_output(
                [service, "live", "resume", source, str(ticks), dest], timeout=180
            )
        assert resumed.read_bytes() == final.read_bytes()
        mid = cursor(partial)
        assert mid["tick"] == midpoint
        assert start["profile"] == mid["profile"] == end["profile"]
        if name == "locator":
            assert end["profile"] == "interactive-program/1"
            assert start["integration"] != mid["integration"] != end["integration"]
            assert start["program"]["verdict"] is mid["program"]["verdict"] is None
            assert 0 < mid["program"]["step"] < end["program"]["step"]
            assert result["acceptance"] == "proof_load" and result["program"] == end["program"]
            evidence = locator_evidence(end["program"], missing)
        else:
            assert end["profile"] == "eco-retention/1"
            assert start["result"] is mid["result"] is None
            assert start["accepted"] is mid["accepted"] is None
            selected = "rain-exclusion" if adverse else "nominal"
            assert end["accepted"] == result["accepted"]
            assert end["target"]["scenario"] == spec["scenario"] == selected
            assert end["engine"] == "EcoIR" and end["tick"] == 7
            assert result["acceptance"] == "retention_gain" and result["study"] == end["study"]
            assert result["result"] == end["result"]
            for scenario, completed in zip(
                mid["study"]["scenarios"], end["result"]["scenarios"], strict=True
            ):
                assert scenario["id"] == completed["id"] and scenario["status"] is None
                assert scenario["daily"] == completed["daily"][:midpoint]
            evidence = moisture_evidence(end["result"])
            evidence["scenario"] = selected
            if adverse:
                previous = cursor(out / "moisture-paired/native/final.forma.zip")
                assert end["result"] == previous["result"] and end["study"] == previous["study"]
        cases[key] = {
            **compare_checkpoints(browser, service, case, result, end),
            **evidence,
            "acceptance": result["acceptance"],
            "accepted": result["accepted"],
            "resume_tick": midpoint,
            "exact_resumed_checkpoint": True,
        }
        print(key, result["tick"], result["final_sha256"], flush=True)
    assert len({case["seed_sha256"] for case in cases.values()}) == len(variants)
    return cases


def group_for(name: str) -> str:
    """Keep every intervention together with its nominal project."""
    if name in ROUTING:
        return "routing"
    if name in PRODUCTION:
        return "production"
    if name in ("yard", "rotary", "transfer-line", "shipping-yard"):
        return "logistics"
    return name


GROUPS = sorted({group_for(name) for name in INTERVENTIONS})


def run_cases(
    browser: Browser, service: Path, kit: Path, fixtures: Path, out: Path, only: str | None
) -> Json:
    """Run the same physical trials for serial and matrix acceptance."""
    cases: Json = {}
    for name, variants in INTERVENTIONS.items():
        if only not in (None, group_for(name)):
            continue
        seeds = set()
        for variant in ("clear", *variants):
            key = f"{name}-{variant}"
            case = trial(browser, service, kit, fixtures / name, out / key, variant)
            assert case["seed_sha256"] not in seeds
            seeds.add(case["seed_sha256"])
            cases[key] = case
            print(key, case["tick"], case["checkpoint_sha256"], flush=True)
    return cases


def identity(service: Path, kit: Path, chromium: str) -> Json:
    """Pin reports to the installed native executable, live kit and browser."""
    return {
        "service_sha256": digest(service),
        "runtime": json.loads((kit / "runtime.json").read_bytes()),
        "chromium": chromium,
    }


def write_shard(
    browser: Browser, service: Path, kit: Path, fixtures: Path, out: Path, group: str
) -> None:
    """Export physical evidence only. The clean job runs all rejection and release gates."""
    if group not in GROUPS:
        raise ValueError(group)
    out.mkdir(parents=True)
    cases = run_cases(browser, service, kit, fixtures, out, group)
    report = {**identity(service, kit, browser.version), "group": group, "cases": cases}
    (out / "shard.json").write_text(json.dumps(report), encoding="utf-8")


def collect_cases(shards: Path, out: Path, service: Path, kit: Path, chromium: str) -> Json:
    """Require the complete partition and verify checkpoint bytes before replay."""
    pin = identity(service, kit, chromium)
    cases: Json = {}
    for group in GROUPS:
        folder = shards / f"projects-{group}"
        report = json.loads((folder / "shard.json").read_bytes())
        expected = {
            f"{name}-{variant}" for name, variants in INTERVENTIONS.items()
            if group_for(name) == group for variant in ("clear", *variants)
        }
        if report["group"] != group or any(report[k] != v for k, v in pin.items()):
            raise ValueError(f"Incompatible project evidence for {group}")
        if set(report["cases"]) != expected or cases.keys() & expected:
            raise ValueError(f"Incorrect project coverage for {group}")
        for key, case in report["cases"].items():
            native = folder / key / "native"
            if (digest(native / "start.forma.zip") != case["seed_sha256"]
                    or digest(native / "final.forma.zip") != case["checkpoint_sha256"]):
                raise ValueError(f"Checkpoint mismatch for {key}")
            shutil.move(folder / key, out / key)
            cases[key] = case
    return cases


def verify(
    browser: Browser,
    service: Path,
    kit: Path,
    fixtures: Path,
    out: Path,
    *,
    only: str | None = None,
    shards: Path | None = None,
) -> Json:
    """Test each project and intervention from one installation."""
    out.mkdir(parents=True)
    rejections = []
    if only is None:
        with TemporaryDirectory() as temp:
            rejections = check_rejections(service, fixtures / "yard", Path(temp))
    cases: Json = {}
    summary = [
        "## Renderer independence",
        "",
        "| Project | Tick | Measured outcome | Accepted | Three.js draws | No-view draws | Identical saves and reopens |",
        "| --- | ---: | ---: | --- | ---: | ---: | --- |",
    ]
    if shards is None:
        cases = run_cases(browser, service, kit, fixtures, out, only)
    else:
        assert only is None
        cases = collect_cases(shards, out, service, kit, browser.version)
    if only in (None, "trials"):
        cases.update(verify_trials(browser, service, kit, fixtures, out))
    for name, check in (
        ("production", check_production_replay),
        ("trials", check_trial_replay),
        ("mill", check_mill_replay),
        ("microquad", check_microquad_replay),
        ("lab", check_lab_replay),
        ("routing", check_routing_replay),
    ):
        if only in (None, name):
            with TemporaryDirectory() as temp:
                rejections.extend(check(service, out, Path(temp)))
    for key, case in cases.items():
        draws = case["webgl_draws"]
        if "peak_error_mm" in case:
            outcome = (
                f"{case['peak_error_mm']:.3f} mm peak error over {case['hold_samples']} samples"
            )
        elif "retention_delta_l" in case:
            gains = case["retention_delta_l"]
            selected = case["scenario"]
            outcome = f"{gains[selected]:+.2f} L for {selected}, {gains['transparent-control']:.2f} L full transmission"
        elif "routed_pieces" in case:
            outcome = (
                f"{case['routed_pieces']} pieces dispatched, {len(case['reserved'])} reserved lots"
            )
        elif "committed_mg" in case:
            outcome = (
                f"{case['winner']} won, {case['committed_mg']:,} mg committed, "
                f"{len(case['conflicts'])} conflicts, {len(case['reserved'])} reserved lots"
            )
        elif "assays" in case:
            outcome = (
                f"{case['verified']} verified, {case['held']} held, "
                f"{case['waste_mg']:,} mg waste, {case['cell_mg']:,} mg in cells"
            )
        elif "operations" in case:
            outcome = (
                f"{case['verified']} operations, {case['held']} held, "
                + (f"{case['transfers']} transfers" if "transfers" in case
                   else f"{case['brackets']} brackets, {len(case['scrap'])} loose cores")
            )
        elif "peak_lift_mm" in case:
            if case["accepted"]:
                outcome = (
                    f"{case['verified']} verified, {case['peak_lift_mm']:.2f} mm peak lift, "
                    f"{case['minimum_load_n']:.3f} N minimum proof load"
                )
            else:
                outcome = f"Blocked at {case['phase']} by {case['cause']}, {case['held']} held"
        elif "yield_ppm" in case:
            outcome = (
                f"{case['cloth_mg']:,} mg cloth ({case['yield_ppm'] / 10_000:.2f}% yield), "
                f"{case['trim_mg']:,} mg trim, {case['scrap_mg']:,} mg scrap, "
                f"{case['film_applied_mm']:,} mm film applied, {case['film_waste_mm']:,} mm wasted"
            )
        elif "dispatched" in case:
            outcome = (
                f"{len(case['received'])} received, {len(case['dispatched'])} "
                f"dispatched, {len(case['reserved'])} reserved"
            )
        else:
            outcome = f"{case['position']:.3f} {case['unit']}"
        summary.append(
            f"| {key} | {case['tick']} | {outcome} | "
            f"{case['accepted']} | {draws['three']} | {draws['headless']} | Yes |"
        )
    report = {
        "schema_id": "forma.renderer-independence/1",
        **identity(service, kit, browser.version),
        "rejected_inputs": rejections,
        "cases": cases,
    }
    summary += [
        "",
        "Native, headless WASM and Three.js agree byte for byte. Native also reopened and saved both browser checkpoints.",
        f"The CLI rejected all {len(rejections)} invalid requests without publishing a result.",
    ]
    if only in (None, "trials"):
        summary.append(
            "Both moisture runs check all five synthetic cases. Only the selected cover determines acceptance."
        )
    if only in (None, "production"):
        summary.append(
            "All three hosts reopened the gantry under load and a bracket during retention testing. "
            "Both matched the uninterrupted save. Gantry receipts prove handling of stacked lots."
        )
    if only in (None, "mill"):
        summary.append(
            "The mill checks one roll per run. A failed gate lift retains the work and prevents dispatch."
        )
    if only in (None, "microquad"):
        summary.append(
            "All three hosts also resumed the microquad under load and reproduced the uninterrupted save."
        )
    if only in (None, "lab"):
        summary.append(
            "All three hosts resumed with the 1,600 mg short fill still in the cell. "
            "The failed fill went to waste before retrying the draw."
        )
    if only in (None, "routing"):
        summary.append(
            "All three hosts resumed both obstructed routes with stock still reserved. "
            "Each clearance retry reproduced the uninterrupted save."
        )
    if only is None:
        summary.append(
            "Line dispatch ends at the dock. Yard dispatch requires the loaded truck to depart."
        )
    summary.append("")
    (out / "report.json").write_text(
        json.dumps(report, indent=2) + "\n", encoding="utf-8"
    )
    (out / "summary.md").write_text("\n".join(summary), encoding="utf-8")
    return report


def main() -> None:
    """Run from a build tree using the same comparison as installed release CI."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("service", type=Path)
    parser.add_argument("kit", type=Path)
    parser.add_argument("output", type=Path)
    selection = parser.add_mutually_exclusive_group()
    selection.add_argument(
        "--production-only", action="store_const", dest="only", const="production",
        help="Run bracket manufacturing and all three gantry orders",
    )
    selection.add_argument(
        "--trials-only",
        action="store_const", dest="only", const="trials",
        help="Run only the #124 assembly and material trials",
    )
    selection.add_argument(
        "--mill-only", action="store_const", dest="only", const="mill",
        help="Run only the textile mill and packaging checks",
    )
    selection.add_argument(
        "--microquad-only", action="store_const", dest="only", const="microquad",
        help="Run only the microquad assembly and proof lift checks",
    )
    selection.add_argument(
        "--lab-only", action="store_const", dest="only", const="lab",
        help="Run only the lab transfer, metering and assay checks",
    )
    selection.add_argument(
        "--routing-only", action="store_const", dest="only", const="routing",
        help="Run only the warehouse and stock contention projects",
    )
    args = parser.parse_args()
    fixtures = Path(__file__).resolve().parents[2] / "fixtures/projects126"
    with sync_playwright() as pw:
        browser = pw.chromium.launch(
            executable_path=os.getenv("CHROME_PATH"),
            args=["--enable-unsafe-swiftshader", "--use-angle=swiftshader"],
        )
        verify(
            browser,
            args.service.resolve(),
            args.kit.resolve(),
            fixtures,
            args.output.resolve(),
            only=args.only,
        )
        browser.close()


if __name__ == "__main__":
    main()
