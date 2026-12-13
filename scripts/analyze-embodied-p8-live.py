"""Derive P8 metrics and optional OI playback strictly from recorded evidence."""
from __future__ import annotations

import argparse
from collections import Counter
import gzip
import hashlib
import json
import math
from pathlib import Path

from embodied_p8 import EVAL, save, score
from embodied_playback import events, module


def load(path):
    raw = gzip.decompress(path.read_bytes()) if path.suffix == ".gz" else path.read_bytes()
    return json.loads(raw)


def measure(folder, row):
    session = load(folder / "goose.json.gz")
    rubric = load(folder / "rubric.json")
    evaluation = score(session, rubric)
    assert evaluation == row["evaluation"], "Independent evaluation changed"
    trace = session["trace"]
    timeline = trace["timeline"]
    samples = EVAL["samples"](session)
    failures, faults, closures, recovery = [], [], [], []
    reclosures, previous_close = [], None
    for i, entry in enumerate(timeline):
        result = entry.get("result") or {}
        receipt = result.get("receipt") or {}
        status = receipt.get("status") or result.get("status")
        action = (entry.get("command") or {}).get("action") or {}
        if action.get("action_id") == "open_gripper":
            previous_close = None
        if entry.get("error") or status in ("faulted", "timed_out", "timeout"):
            failures.append({"index": i, "tool": entry.get("tool"), "status": status,
                             "error": entry.get("error"), "receipt": receipt})
        if status == "faulted":
            faults.append(failures[-1])
        if action.get("action_id") == "close_gripper":
            closures.append({"index": i, "status": status,
                             "object": (result.get("completion") or {}).get("contact_object")})
            if previous_close is not None:
                reclosures.append({"previous_close_index": previous_close, "index": i,
                                   "status": status,
                                   "observed_feedback": any(e.get("tool") == "observe" and e.get("result")
                                                            for e in timeline[previous_close + 1:i])})
            previous_close = i
    # A recovery requires failed closure, feedback, regrasp and a measured
    # retained lift before release. A later successful close alone is insufficient.
    for failed in closures:
        if failed["status"] == "completed":
            continue
        again = next((c for c in closures if c["index"] > failed["index"] and c["status"] == "completed" and c["object"]), None)
        if not again:
            continue
        observed = any(e.get("tool") == "observe" and e.get("result")
                       for e in timeline[failed["index"] + 1:again["index"]])
        key, previous, dwell, best = again["object"], None, 0.0, 0.0
        for entry in timeline[again["index"]:]:
            if ((entry.get("command") or {}).get("action") or {}).get("action_id") == "open_gripper":
                break
            result = entry.get("result") or {}
            observations = list(result.get("recorded_observations") or [])
            if result.get("observation"):
                observations.append(result["observation"])
            for obs in observations:
                pos = obs["objects"][key]["body_origin_scene_m"]
                force = (obs.get("gripper_contact_force_n") or {}).get(key)
                held = bool(force and min(force) >= .01 and
                            pos[1] - samples[0]["objects"][key]["body_origin_scene_m"][1] >= .035 and
                            math.dist(pos, obs["tcp_scene_m"]) <= .045)
                dt = obs["time_s"] - previous[0] if previous else 0
                if previous and dt == 0:
                    continue
                dwell = dwell + dt if held and previous and previous[1] and 0 < dt <= .025 else 0
                best = max(best, dwell)
                previous = obs["time_s"], held
        recovery.append({"failed_index": failed["index"], "regrasp_index": again["index"],
                         "observed_feedback": observed, "retained_lift_s": best,
                         "verified": observed and best >= .5 - 1e-9})
    usage = session.get("usage", [])
    tokens = {k: sum(u["usage"].get(k) or 0 for u in usage)
              for k in ("input_tokens", "cache_read_input_tokens", "output_tokens", "total_tokens")}
    budget = trace.get("inference_budget") or {}
    guards = [f for f in faults if any(t in str(f) for t in ("penetration limit", "joint excursion limit"))]
    planning = [e for e in timeline if e.get("tool") == "plan_trajectory"]
    placements = evaluation.get("placements", {})
    base = placements.get("base", placements.get("sender", {}))
    metrics = base.get("metrics", {"maximum_lift_m": 0, "retention_s": 0})
    classifications = []
    limits = session["limits"]
    if not row["passed"]:
        if trace.get("reported_tokens", 0) >= limits["reported_tokens"]:
            classifications.append("reported_token_limit")
        if trace.get("inference_requests", 0) >= limits["requests"]:
            classifications.append("inference_request_limit")
        if session["elapsed_s"] >= limits["wall_seconds"]:
            classifications.append("wall_time_limit")
        if budget.get("estimated_cost_usd", 0) >= budget.get("allocation_usd", float("inf")):
            classifications.append("inference_allocation")
        if guards:
            classifications.append("physical_guard_fault")
        if not placements and rubric["team"]:
            classifications.append("handoff_not_completed")
        if not classifications:
            classifications.append("physical_or_protocol_acceptance")
    physical_checks = {
        f"{name}.{check}": passed
        for name, placement in placements.items()
        for check, passed in placement["checks"].items()
        if check not in ("protocol_completed", "no_terminal_fault")
    }
    physical_checks.update({k: v for k, v in evaluation["checks"].items() if k not in placements})
    return {
        "seed": row["seed"], "family": row["family"], "strict_success": row["passed"],
        "evaluation": evaluation, "replay": row["replay"],
        "failure": session.get("failure"), "protocol_completed": session["protocol_completed"],
        "runner_status": row["status"], "runner_error": row.get("error"),
        "final_state_available": session.get("final_state") is not None,
        "final_error": session.get("final_error"),
        "failure_classifications": classifications,
        "physical_checks": physical_checks,
        "physical_checks_passed": bool(placements) and all(physical_checks.values()) and not faults,
        "tokens": tokens, "estimated_cost_usd": budget.get("estimated_cost_usd"),
        "inference_requests": trace["inference_requests"], "reported_responses": len(usage),
        "usage_complete": trace["inference_requests"] == len(usage),
        "wall_s": session["elapsed_s"], "trial_wall_s": row["elapsed_s"],
        "recorded_simulation_s": samples[-1]["time_s"] - samples[0]["time_s"],
        "tool_counts": dict(Counter(e.get("tool", "protocol") for e in timeline)),
        "tool_calls": trace["tool_attempts"], "recorded_events": len(timeline),
        "limits": session["limits"], "faults": faults, "physical_guard_faults": guards,
        "tool_failures": failures, "grasp_attempts": closures, "recoveries": recovery,
        "reclosures_without_release": reclosures,
        "planner_statuses": dict(Counter((e.get("result") or {}).get("status", "error") for e in planning)),
        "handoff": session.get("handoff"),
        "holding_statuses": dict(Counter((s.get("grasp_hold") or {}).get("status", "unavailable") for s in samples)),
        "holding_loss_observed": any((s.get("grasp_hold") or {}).get("loss_latched") for s in samples),
        "model": session["model"], "objective": session["objective"],
        "metrics": metrics, "timeline": events(session),
        "model_sha256": hashlib.sha256((folder / "fixture/model.xml").read_bytes()).hexdigest(),
    }, samples


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path)
    parser.add_argument("--playback", help="Case directory name to render")
    parser.add_argument("--oi", type=Path)
    args = parser.parse_args()
    summary = load(args.root / "holdout/summary.json")
    rows = []
    for row in summary["rows"]:
        if row["mode"] != "goose" or "evaluation" not in row:
            continue
        folder = args.root / "holdout" / f"{row['seed']}-{row['family']}"
        info, samples = measure(folder, row)
        save(folder / "analysis.json", info)
        rows.append(info)
        if args.playback == folder.name:
            exporter = module("export-embodied-playback.py")
            output = args.root / "playback" / folder.name
            output.mkdir(parents=True, exist_ok=True)
            scene = exporter.project(folder / "fixture", samples, load(folder / "rubric.json")["first"])
            exporter.bundle(args.oi.resolve(), info, scene, output / "index.html")
            html = output / "index.html"
            html.write_text(html.read_text().replace("<strong>SO-101</strong>", "<strong>P8 Gantry</strong>"))
            exporter.capture(output.resolve(), info, scene["frames"])
            save(output / "summary.json", info)
            (output / "NOTICE.txt").write_text(
                f"OpenIndustries {exporter.OI_PIN}; actual recorded P8 gantry states.\n"
                + (args.oi / "node_modules/three/LICENSE").read_text()
            )
    save(args.root / "analysis.json", {"trials": rows})
    print(json.dumps([{k: r[k] for k in (
        "seed", "family", "strict_success", "failure", "estimated_cost_usd",
        "tool_calls", "wall_s", "recorded_simulation_s", "usage_complete"
    )} for r in rows], indent=2))


if __name__ == "__main__":
    main()
