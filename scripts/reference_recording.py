"""Project freshly verified native reference reports onto the generic replay schema.

Only the installed runner calls this after the independent transfer audit, locator
replay and EcoIR recomputation. Source joins here cannot certify untrusted reports.
"""

from __future__ import annotations

import gzip
import hashlib
import json
from pathlib import Path
from typing import Any
from xml.etree import ElementTree

Json = dict[str, Any]


def _read(path: Path, digest: str | None = None) -> Json:
    """Read a native result and check its original uncompressed bytes when pinned."""
    raw = path.read_bytes()
    if path.suffix == ".gz":
        raw = gzip.decompress(raw)
    if digest is not None and hashlib.sha256(raw).hexdigest() != digest:
        raise ValueError(f"Stale evidence at {path.name}")
    return json.loads(raw)


def _sample(time: float, value: float, label: str) -> Json:
    """Preserve the source clock and full precision of each reported measurement."""
    return {"time": time, "value": value, "label": label}


def _transfer(folder: Path, benchmark: Json) -> Json:
    """Join contact snapshots, linked receipts and inventory transitions by stock ID."""
    report = _read(folder / "report.json", benchmark["report_sha256"])
    factory = report["factory"]
    proof = report["transfer_evidence"]
    history = factory["ledger"]["history"]
    rows = json.loads((folder / "cartons.json").read_bytes())
    package = _read(folder / "line/machine-package.json")
    task = _read(folder / "line/task.json")
    actions = {a["action_id"]: a for a in package["actions"]}
    commands = {a["action_id"]: a for a in task["actions"]}
    model = ElementTree.parse(folder / "line/model.xml")
    initial = {
        node.attrib["name"]: float(node.attrib["pos"].split()[0]) * 1000
        for node in model.findall("worldbody/body")
    }
    if (
        factory["run_sha256"] != benchmark["run_sha256"]
        or report["status"] != benchmark["status"]
        or len(rows) != len(proof["jobs"])
        or len(rows) != 10
    ):
        raise ValueError("Transfer reports disagree")

    snapshots = [(r, "World observation") for r in report["receipts"]]
    snapshots.append((report["feedback"], "Terminal"))
    entities = []
    for row in rows:
        item, job = row["entity"], row["job"]
        lane = report["machines"][job]
        result = proof["jobs"][job]
        index = result["receipt_index"]
        receipt = None if index is None else report["receipts"][index]
        if (
            result["entity"] != item
            or result["verdict"] != row["verdict"]
            or (receipt is not None) != (result["verdict"] == "verified")
            or (receipt and (receipt["job"] != job or receipt["evidence"] != row["evidence"]))
        ):
            raise ValueError("Transfer and receipt IDs disagree")

        # Every receipt observes the entire world, including cartons that failed.
        # Collapse coincident snapshots without synthesizing a path between them.
        field = f"body:{item}:x_mm"
        recovery = lane["recovery"] or {}
        frames = {0.0: _sample(0, initial[item], "Declared start")}
        decisions = [(recovery.get("feedback"), "Recovery decision"), (receipt, "Dock receipt")]
        for record, label in snapshots + decisions:
            if record:
                t = record["time_s"]
                frames[t] = _sample(t, record["observations"][field], label)
        completion = actions[job]["completion"]
        observed = (receipt or report["feedback"])["observations"]
        details = {
            "audit": row,
            "proof": result,
            "error": lane["error"],
            "recovery": {k: v for k, v in recovery.items() if k != "feedback"},
            "observations": {
                c["observation"]: observed.get(c["observation"]) for c in completion["conditions"]
            },
            "command": commands[job],
            "acceptance": completion,
            "origin": next(x for x in history["initial"] if x["entity"]["id"] == item),
            "events": [e for e in history["events"] if e["action"]["id"] == item],
            "retained": factory["ledger"]["active"].get(item),
            "benchmark": benchmark,
        }
        entities.append(
            {
                "id": item,
                "verdict": result["verdict"],
                "details": details,
                "samples": [frames[t] for t in sorted(frames)],
            }
        )
    summary = (
        "{verified} verified · {failed} failed · {unresolved} unresolved · {virtual} virtual dispatches"
    ).format(**proof)
    mode, lane_id = folder.name.split("-")
    titles = {
        "open": "Open path",
        "jam": "Jammed",
        "clear": "Cleared",
        "miss": "Missed pickup",
        "cancel": "Interrupted",
    }
    title = titles[mode] + (f" · lane {lane_id}" if mode != "open" else "")
    return {"id": folder.name, "title": title, "summary": summary, "entities": entities}


def _locator(folder: Path, verification: Json) -> Json:
    """Read actual body positions at action boundaries and during the proof pull."""
    report = _read(folder / "report.json")
    session = _read(folder / "session.json.gz", report["session_sha256"])
    if (
        report != verification[folder.name.replace("-", "_")]
        or not report["replay"]["passed"]
        or report["start"] != session["baseline"]["identity"]
        or report["end"] != session["final_state"]["observation"]["identity"]
        or hashlib.sha256((folder / "order.json").read_bytes()).hexdigest() != report["order_sha256"]
        or hashlib.sha256((folder / "fixture/model.xml").read_bytes()).hexdigest()
        != verification["model_sha256"]
    ):
        raise ValueError("Locator proof and session disagree")
    seats = report["assembly_evidence"]
    snapshots = [(session["initial"]["observation"], "Initial")]
    for event in session["trace"]["timeline"]:
        tool = event["tool"]
        if tool in ("move_end_effector", "set_gripper", "wait"):
            action = event["result"]
            if action["observation"]["time_s"] > session["baseline"]["time_s"]:
                snapshots.extend(
                    (s, "Pull" if tool != "wait" else "Hold") for s in action["recorded_observations"]
                )
            else:
                snapshots.append((action["observation"], tool.replace("_", " ")))
    if snapshots[-1][0]["identity"] != report["end"]:
        raise ValueError("Incomplete locator trace")

    entities = []
    for item in ("blank", *seats["components"], *seats["loose"]):
        samples = [
            _sample(state["time_s"], state["objects"][item]["body_origin_scene_m"][0] * 1000, label)
            for state, label in snapshots
        ]
        last = snapshots[-1][0]
        details = {
            "load_test": report["status"],
            "violations": report["violations"],
            "ranges": report["ranges"],
            "component": seats["components"].get(item),
            "loose": seats["loose"],
            "occupied": seats["occupied"],
            "retained_s": seats["retained_s"],
            "loaded_stop": report["loaded_stop"],
            "initial": snapshots[0][0]["objects"][item],
            "final": last["objects"][item],
            "final_contacts": last["contact_pairs"],
            "forces_n": last["contact_pair_force_n"],
            "protocol": verification["protocol"],
            "model_sha256": verification["model_sha256"],
            **{
                k: report[k]
                for k in (
                    "authority",
                    "start",
                    "end",
                    "samples",
                    "solver",
                    "replay",
                    "session_sha256",
                    "order_sha256",
                )
            },
        }
        entities.append({"id": item, "verdict": report["status"], "details": details, "samples": samples})
    title = "Both stops seated" if folder.name == "assembled" else "Right socket empty"
    peak = report["ranges"]["x_error_m"][1] * 1000
    return {
        "id": folder.name,
        "title": title,
        "entities": entities,
        "summary": f"{peak:.3f} mm maximum alignment error · {report['samples']} hold samples",
    }


def _moisture(source: Path) -> list[Json]:
    """Show a single common uncovered reference and each native paired result."""
    evidence = _read(source)
    result = evidence["result"]
    document = evidence["request"]["document"]
    parameters = document["model"]["parameters"]
    if result["input"] != document or result["scene"] != document["scene"]:
        raise ValueError("Moisture study input mismatch")
    cases = result["scenarios"]
    reference = [day["uncovered"] for day in cases[0]["daily"]]
    trials = []
    for cover, case in zip(parameters["covers"], cases, strict=True):
        medium = case["medium"]
        if (
            case["id"] != cover["id"]
            or medium["instance_id"] != parameters["medium_instance_id"]
            or [day["uncovered"] for day in case["daily"]] != reference
        ):
            raise ValueError("Moisture trials do not share one control")
        for side in ["covered"] if trials else ["uncovered", "covered"]:
            summary = case["summary"]
            baseline = side == "uncovered"
            name = side if baseline else cover["id"]
            total = summary[side]
            details = {
                "totals": total,
                "medium": medium,
                "scene": result["scene"],
                "daily": [day[side] for day in case["daily"]],
                "comparison": None if baseline else summary,
                "study": document,
            }
            samples = [_sample(0, total["start_storage_l"], "Initial")]
            samples.extend(
                _sample(day["day"], day[side]["end_storage_l"], "End of day") for day in case["daily"]
            )
            label = f"{total['end_storage_l']:.2f} L stored"
            if not baseline:
                label += f" · {summary['retention_delta_l']:+.2f} L vs. open"
            entity = {
                "id": medium["instance_id"],
                "verdict": "reference" if baseline else summary["status"],
                "details": details,
                "samples": samples,
            }
            trials.append(
                {
                    "id": name,
                    "title": name.replace("-", " ").capitalize(),
                    "summary": label,
                    "entities": [entity],
                }
            )
    return trials


def recording(root: Path) -> dict[str, Any]:
    """Join the three installed experiments without awarding or recomputing credit."""
    benchmark = _read(root / "physical/benchmarks.json")
    verification = _read(root / "assembly/verification.json")
    if not verification["verification_passed"] or verification["rust_revision"] != benchmark["revision"]:
        raise ValueError("Mismatched or incomplete reference runs")
    by_trial = {trial["trial"]: trial for trial in benchmark["trials"]}
    order = ["open-1", "jam-2", "clear-2", "miss-2", "cancel-2", "clear-9", "jam-9", "miss-9", "cancel-9"]
    if set(by_trial) != set(order) or len(benchmark["trials"]) != len(order):
        raise ValueError("Incomplete transfer matrix")
    transfers = [_transfer(root / "physical" / name, by_trial[name]) for name in order]
    # Open on a contrasting pair. Entity choice never enters a controller or verifier.
    control = {e["id"]: e["verdict"] for e in transfers[0]["entities"]}
    changed = {e["id"] for e in transfers[1]["entities"] if control[e["id"]] != e["verdict"]}
    for transfer in transfers:
        transfer["entities"].sort(key=lambda e: e["id"] not in changed)
    return {
        "schema": "forma.recording/1",
        "revision": benchmark["revision"],
        "service_sha256": benchmark["service_sha256"],
        "projects": [
            {
                "id": "transfer",
                "title": "Carton transfer",
                "measure": "Carton X",
                "unit": "mm",
                "clock_unit": "s",
                "scope": "MuJoCo dock transfers. Declared starts and sparse observations. Dispatch is virtual.",
                "trials": transfers,
            },
            {
                "id": "assembly",
                "title": "Locator assembly",
                "measure": "Body X",
                "unit": "mm",
                "clock_unit": "s",
                "scope": "MuJoCo alignment pull on a spacer blank. Verdict applies to the whole locator.",
                "trials": [
                    _locator(root / "assembly" / name, verification)
                    for name in ("assembled", "missing-right")
                ],
            },
            {
                "id": "moisture",
                "title": "Moisture retention",
                "measure": "Storage",
                "unit": "L",
                "clock_unit": "day",
                "scope": "Synthetic EcoIR water budget. Cover gains use an illustrative target with no field calibration.",
                "trials": _moisture(root / "retention/retention.json"),
            },
        ],
    }
