"""Generate and run predeclared P5 SO-101 holdout scenarios.

Uses the existing P4 agent and native service. Scene generation occurs before
startup, and evaluation goals are never passed to the agent. All attempts,
including invalid fixtures and interrupted sessions, remain in the denominator.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import math
import os
from pathlib import Path
import random
import shutil
import signal
import subprocess
import sys
import time
from typing import Any

Json = dict[str, Any]
SCRIPTS = Path(__file__).resolve().parent
SEEDS = tuple(range(5101, 5113))
FAMILIES = ("baseline",)*4 + ("shape",)*4 + ("obstacle",)*2 + ("grasp_recovery",)*2


def save(path: Path, value: Any) -> None:
    """Persist machine-readable evidence."""
    path.write_text(json.dumps(value, indent=2, allow_nan=False) + "\n", encoding="utf-8")


def sha(path: Path) -> str:
    """Hash an immutable artifact."""
    return hashlib.sha256(path.read_bytes()).hexdigest()


def usage_cost(journal: Path) -> tuple[float, list[Json]]:
    """Standard GPT-5.5 list-price estimate, not billing reconciliation.

    Source: https://developers.openai.com/api/docs/models/gpt-5.5
    $5 input / $0.50 cached input / $30 output per million tokens.
    Apply documented long-context multipliers if any request exceeds 272K.
    """
    records = []
    if journal.exists():
        for line in journal.read_text().splitlines():
            try:
                event = json.loads(line)
            except ValueError:
                continue  # An incomplete append is reconsidered on the next read.
            if event.get("event") == "usage":
                records.append(event["value"])
    long = any(r["usage"]["input_tokens"] > 272000 for r in records)
    total = 0.0
    for record in records:
        u = record["usage"]
        cached = u.get("cache_read_input_tokens", 0) or 0
        total += ((u["input_tokens"]-cached)*5 + cached*.5)*(2 if long else 1)/1e6
        total += u["output_tokens"]*30*(1.5 if long else 1)/1e6
    return total, records


def scenario(seed: int) -> Json:
    """Sample reproducible candidate layouts independently of agent behavior."""
    rng = random.Random(seed)
    family = FAMILIES[SEEDS.index(seed)]
    xy = [round(rng.uniform(.205, .23), 4), round(rng.uniform(.015, .04), 4)]
    dest = [round(rng.uniform(.19, .22), 4), round(rng.uniform(-.105, -.08), 4)]
    half = [.015, .015, .015]
    yaw = 0.0
    mass = .025
    if family in ("shape", "grasp_recovery"):
        half = [round(rng.uniform(.012, .017), 4), round(rng.uniform(.012, .017), 4),
                round(rng.uniform(.012, .016), 4)]
        yaw = round(rng.uniform(-.35, .35), 5)
        mass = round(rng.uniform(.018, .035), 5)
    if family == "grasp_recovery":
        yaw = round(rng.uniform(.50, .75) * rng.choice([-1, 1]), 5)
    # Generic IDs and semantic colors: no privileged target-specific ID.
    ids = [f"part-{n:04x}" for n in rng.sample(range(65536), 3)]
    rng.shuffle(ids)
    color, rgba, other_color, other_rgba = rng.choice([
        ("orange", "1 .35 .08 1", "blue", ".2 .4 .9 1"),
        ("blue", ".2 .4 .9 1", "orange", "1 .35 .08 1"),
    ])
    distractors = [
        {"id": ids[1], "name": f"{other_color} block", "rgba": other_rgba,
         "xy": [.27, .10], "half_m": [.015]*3, "mass_kg": .025},
        {"id": ids[2], "name": "purple block", "rgba": ".6 .2 .75 1",
         "xy": [.285, -.12], "half_m": [.013]*3, "mass_kg": .020},
    ]
    obstacles = []
    if family == "obstacle":
        obstacles = [{"id": "obstacle-1", "name": "gray rigid obstacle",
                      "xy": [.215, -.025], "half_m": [.012, .012, .018]}]
    return {"seed": seed, "family": family, "object_id": ids[0], "object_xy": xy,
            "target_xy": dest, "target_name": f"{color} block", "target_rgba": rgba,
            "object_half_m": half, "yaw_rad": yaw, "mass_kg": mass,
            "bin_inner_half_m": [.042, .042], "floor_m": .004, "wall_m": .003,
            "wall_height_m": .040, "distractors": distractors, "obstacles": obstacles,
            "objective": f"Pick up the {color} block and place it inside the green open-top container. Release it, leave the gripper clear, and leave the other blocks undisturbed."}


def goal(spec: Json) -> Json:
    """Construct the hidden, independently scored physical goal."""
    return {"kind": "container_placement", "object_id": spec["object_id"],
            "target_id": "target", "up_axis_index": 1, "minimum_lift_m": .035,
            "minimum_side_force_n": .01, "horizontal_tolerance_m": .0594,
            "height_tolerance_m": .006, "resting_center_offset_m": spec["floor_m"] + spec["object_half_m"][2],
            "retention_seconds": .5, "settle_seconds": .5, "maximum_sample_gap_s": .021,
            "maximum_linear_speed_m_s": .01, "maximum_angular_speed_rad_s": .1,
            "maximum_object_tcp_distance_m": .05, "object_half_native_m": spec["object_half_m"],
            "container_inner_half_m": spec["bin_inner_half_m"], "containment_tolerance_m": .001,
            "floor_height_m": spec["floor_m"], "wall_height_m": spec["wall_height_m"],
            "payload_geom": spec["object_id"] + "_geom", "floor_geom": "bin_floor",
            "minimum_support_force_n": .01, "minimum_tool_clearance_m": .05,
            "untouched_objects": [x["id"] for x in spec["distractors"]],
            "maximum_distractor_displacement_m": .003}


def run(command: list[str], folder: Path, name: str, *, seconds: int,
        env: dict[str, str] | None = None, allocation: float | None = None) -> Json:
    """Execute one bounded subprocess and persist stdout, stderr and exit status."""
    start = time.monotonic()
    result: Json = {"command": command}
    child = None

    def stop_child() -> None:
        """Never leave a paid inference child running after its monitor fails."""
        if child is not None and child.poll() is None:
            os.kill(child.pid, signal.SIGINT)
            try:
                child.wait(timeout=20)
            except subprocess.TimeoutExpired:
                os.killpg(child.pid, signal.SIGKILL)
                child.wait()

    with (folder / f"{name}.stdout").open("w") as out, (folder / f"{name}.stderr").open("w") as err:
        try:
            child = subprocess.Popen(command, stdout=out, stderr=err, env=env, start_new_session=True)
            while child.poll() is None:
                cost, _ = usage_cost(folder/"journal.jsonl") if allocation is not None else (0, [])
                if time.monotonic()-start >= seconds or (allocation is not None and cost >= allocation):
                    result["interruption"] = "allocation" if time.monotonic()-start < seconds else "timeout"
                    stop_child()
                    break
                time.sleep(.2)
            result["exit_code"] = child.returncode
        except Exception as exc:
            stop_child()
            result["exit_code"] = child.returncode if child is not None else None
            result["error"] = str(exc)
            result["interruption"] = "monitor_error"
        finally:
            stop_child()
    result["wall_s"] = time.monotonic() - start
    save(folder / f"{name}.status.json", result)
    return result


def run_trial(spec: Json, args: argparse.Namespace, folder: Path) -> Json:
    """Prepare, execute, evaluate and replay a single declared seed."""
    folder.mkdir()
    fixture = folder / "fixture"
    save(folder / "scenario.json", spec)
    save(folder / "goal.json", goal(spec))
    (folder / "objective.txt").write_text(spec["objective"] + "\n", encoding="utf-8")
    row: Json = {"seed": spec["seed"], "family": spec["family"], "passed": False,
                 "model": os.environ.get("FORMA_REASONING_MODEL"), "stage": "prepare"}
    if args.prepared_suite:
        previous = args.prepared_suite/str(spec["seed"])
        original = json.loads((previous/"scenario.json").read_text())
        if original != spec:
            raise ValueError("Frozen scenario differs from preregistered seed")
        shutil.copytree(previous/"fixture", fixture)
        prep = {"exit_code":0}
    else:
        prep = run([sys.executable, str(SCRIPTS / "prepare-so101-manipulation.py"),
                str(args.source), str(fixture), "--scenario", str(folder / "scenario.json")],
                   folder, "prepare", seconds=120)
    if prep["exit_code"] != 0:
        return row
    row["fixture_sha256"] = {p.relative_to(fixture).as_posix(): sha(p)
                              for p in sorted(fixture.rglob("*")) if p.is_file()}
    if args.prepared_suite:
        expected = args.frozen_hashes[spec["seed"]]
        if row["fixture_sha256"] != expected:
            raise ValueError("Frozen fixture hashes changed")
    if args.prepare_only:
        row["stage"] = "prepared_not_executed"
        return row
    row["stage"] = "live"
    env = os.environ.copy()
    env["FORMA_SESSION_JOURNAL"] = str(folder / "journal.jsonl")
    boundary_budget = getattr(args, "budget_at_request_boundary", False)
    if boundary_budget:
        env["FORMA_INFERENCE_ALLOCATION_USD"] = str(args.trial_allocation)
    else:
        env.pop("FORMA_INFERENCE_ALLOCATION_USD", None)
    mode = "--settled-session" if getattr(args, "settle_before_inference", False) else "--session"
    command = [str(args.agent), mode, str(args.binary), str(fixture / "machine-package.json"),
               str(fixture / "observation.json"), str(folder / "objective.txt")]
    if getattr(args, "vision", False):
        command.append("--vision")
    result = run(command, folder, "session", seconds=300, env=env,
                  allocation=None if boundary_budget else args.trial_allocation)
    row["estimated_cost_usd"], _ = usage_cost(folder/"journal.jsonl")
    row["monitored_allocation_usd"] = args.trial_allocation
    row["allocation_monitor"] = "between_provider_requests" if boundary_budget else "external_SIGINT"
    row["interruption"] = result.get("interruption")
    row["exit_code"] = result["exit_code"]
    row["wall_s"] = result["wall_s"]
    session = folder / "session.stdout"
    row["stage"] = "evaluation"
    run([sys.executable, str(SCRIPTS / "evaluate-embodied-session.py"), str(session),
         str(folder / "goal.json"), str(folder / "evaluation.json")],
        folder, "evaluate", seconds=60)
    if (folder / "evaluation.json").is_file():
        row["evaluation"] = json.loads((folder / "evaluation.json").read_text())
        row["passed"] = row["evaluation"].get("passed") is True and row["exit_code"] == 0
    row["stage"] = "replay"
    run([sys.executable, str(SCRIPTS / "replay-embodied-session.py"), str(args.binary),
         str(fixture), str(session), str(folder / "replay.json")],
        folder, "replay", seconds=300)
    if (folder / "replay.json").is_file():
        row["replay"] = json.loads((folder / "replay.json").read_text())
    try:
        recorded = json.loads(session.read_text())
        row["session_sha256"] = sha(session)
        for key in ("usage", "limits", "failure", "elapsed_s", "protocol_completed"):
            if key in recorded:
                row[key] = recorded[key]
        row["physical_fault"] = any((c.get("result") or {}).get("status") == "faulted"
                                   for c in recorded.get("trace", {}).get("physical_calls", []))
        row["spending_uncertain"] = recorded.get("trace", {}).get("inference_requests", 0) > len(recorded.get("usage", []))
    except (OSError, ValueError):
        row["session_unavailable"] = True
        row["spending_uncertain"] = True
    row["stage"] = "complete"
    return row


def main() -> None:
    """Run the entire fixed suite; never silently drop an unsuccessful seed."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path, help="Pinned upstream SO-101 asset directory")
    parser.add_argument("binary", type=Path, help="Native forma-service binary")
    parser.add_argument("agent", type=Path, help="Goose live_reasoning binary")
    parser.add_argument("output", type=Path, help="New evidence directory")
    parser.add_argument("--prepare-only", action="store_true", help="No provider calls; author all fixtures")
    parser.add_argument("--seed", type=int, choices=SEEDS, help="Explicit single-seed smoke test, not full suite")
    parser.add_argument("--allow-live-inference", action="store_true", help="Explicitly authorize provider calls")
    parser.add_argument("--vision", action="store_true",
                        help="Allow up to four scoped stills in a vision-capable session")
    parser.add_argument("--settle-before-inference", action="store_true",
                        help="Require measured startup convergence on stationary scenes")
    parser.add_argument("--allocation-usd", type=float, help="Operator-approved monitored allocation; not a hard cap")
    parser.add_argument("--budget-at-request-boundary", action="store_true",
                        help="Use the Goose host allocation gate between provider requests instead of cost-triggered SIGINT")
    parser.add_argument("--prepared-suite", type=Path, help="Frozen prepare-only suite to execute unchanged")
    parser.add_argument("--feasibility", type=Path, help="Successful per-seed canonical feasibility evidence")
    args = parser.parse_args()
    for name in ("source", "binary", "agent", "output"):
        setattr(args, name, getattr(args, name).resolve())
    if not args.prepare_only:
        if not args.allow_live_inference:
            parser.error("Live inference requires explicit --allow-live-inference")
        if not os.environ.get("OPENAI_API_KEY") or not os.environ.get("FORMA_REASONING_MODEL"):
            parser.error("Configure the authorized provider environment first")
        if os.environ["FORMA_REASONING_MODEL"] != "gpt-5.5":
            parser.error("Pricing monitor is pinned to the authorized GPT-5.5 configuration")
        if not args.allocation_usd or not math.isfinite(args.allocation_usd) or args.allocation_usd <= 0:
            parser.error("Supply an explicit positive finite monitored USD allocation")
        if not args.prepared_suite or not args.feasibility:
            parser.error("Paid runs require frozen fixtures and feasibility evidence")
    args.output.mkdir(parents=True, exist_ok=False)
    seeds = [args.seed] if args.seed else list(SEEDS)
    specs = [scenario(seed) for seed in seeds]
    args.frozen_hashes = {}
    if args.prepared_suite:
        prepared = json.loads((args.prepared_suite/"summary.json").read_text())
        args.frozen_hashes = {r["seed"]:r["fixture_sha256"] for r in prepared["trials"]}
        for seed in seeds:
            proof = json.loads((args.feasibility/str(seed)/"evaluation.json").read_text())
            if not proof["passed"]:
                parser.error(f"Physical feasibility not established for seed {seed}")
            provenance = json.loads((args.feasibility/str(seed)/"provenance.json").read_text())
            if provenance["fixture_sha256"] != args.frozen_hashes[seed]:
                parser.error(f"Feasibility fixture mismatch for seed {seed}")
    manifest = {"seeds": seeds, "scenarios": specs, "generator_version": 1,
                "mode": "prepare_only" if args.prepare_only else "live",
                "full_suite": args.seed is None,
                "source_commit": subprocess.check_output(["git", "rev-parse", "HEAD"],
                                                         cwd=SCRIPTS, text=True).strip()}
    if not args.prepare_only:
        manifest["vision"] = args.vision
        manifest["settle_before_inference"] = args.settle_before_inference
        manifest["binary_sha256"] = sha(args.binary)
        manifest["agent_sha256"] = sha(args.agent)
    save(args.output / "manifest.json", manifest)
    save(args.output/"allocation.json", {"approved_usd":args.allocation_usd,
         "pricing_url":"https://developers.openai.com/api/docs/models/gpt-5.5",
         "rates_per_million":{"input":5,"cached_input":.5,"output":30},
         "monitor":"Sequential trials; reserve $1 for in-flight/unreported usage; SIGINT at per-trial allocation",
         "hard_monetary_cap":False})
    rows: list[Json] = []
    for spec in specs:
        folder = args.output / str(spec["seed"])
        try:
            spent = sum(r.get("estimated_cost_usd",0) for r in rows)
            args.trial_allocation = max(0,(args.allocation_usd-spent-1)/(len(seeds)-len(rows))) if not args.prepare_only else None
            if not args.prepare_only and any(r.get("spending_uncertain") for r in rows):
                rows.append({"seed":spec["seed"],"family":spec["family"],"passed":False,
                             "stage":"unattempted_unreported_usage"})
                continue
            if not args.prepare_only and args.trial_allocation < .25:
                rows.append({"seed":spec["seed"],"family":spec["family"],"passed":False,
                             "stage":"unattempted_allocation_exhausted"})
                continue
            row = run_trial(spec, args, folder)
        except Exception as error:
            row = {"seed": spec["seed"], "family": spec["family"], "passed": False,
                   "stage": "runner_error", "error": str(error)}
        rows.append(row)
        save(args.output / "summary.json", {"planned": len(seeds), "attempted": len(rows),
             "passed": sum(r["passed"] for r in rows), "trials": rows})
        print(json.dumps({"seed": row["seed"], "stage": row["stage"], "passed": row["passed"]}), flush=True)
    save(args.output/"summary.json", {"planned":len(seeds),
         "attempted":sum(not r["stage"].startswith("unattempted") for r in rows),
         "completed":sum(r["stage"]=="complete" for r in rows),
         "passed":sum(r["passed"] for r in rows),"trials":rows,
         "estimated_cost_usd":sum(r.get("estimated_cost_usd",0) for r in rows)})
    if not args.prepare_only and not all(r["passed"] for r in rows):
        raise SystemExit(1)


if __name__ == "__main__":
    main()
