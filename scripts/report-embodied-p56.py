"""Summarize measured P5.6 evidence without inference or changing evaluator criteria."""
import argparse
from collections import Counter
import gzip
import importlib.util
import json
import math
from pathlib import Path


def load(path):
    if path.exists():
        return json.loads(path.read_text())
    return json.loads(gzip.decompress(Path(str(path) + ".gz").read_bytes()))


def wilson(k, n=12):
    z = 1.959963984540054
    d = 1 + z*z/n
    c = (k/n + z*z/(2*n))/d
    s = z*math.sqrt(k/n*(1-k/n)/n + z*z/(4*n*n))/d
    return [c-s, c+s]


def measured_peak(records, key):
    values = [r[key] for r in records if isinstance(r.get(key), (int, float))
              and not isinstance(r[key], bool) and math.isfinite(r[key])]
    return max(values, default=None)


def measure(folder, row, evaluator):
    session = load(folder / "session.stdout")
    goal = load(folder / "goal.json")
    timeline = session["trace"]["timeline"]
    samples = evaluator.samples(session)
    faults, grasps, failures, recoveries = [], [], [], []
    plans, executions, replans = [], [], []
    pending_plan_failure = None
    last_plan = None
    for i, entry in enumerate(timeline):
        r = entry.get("result") or {}
        command = entry.get("command") or {}
        receipt = r.get("receipt") or {}
        status = receipt.get("status") or r.get("status")
        if status == "faulted":
            faults.append(dict(index=i, receipt=receipt))
        if entry.get("tool") == "plan_trajectory":
            plans.append(dict(index=i, status=r.get("status"), physics_steps=r.get("physics_steps"),
                              selected_index=r.get("selected_index")))
            last_plan = (i, entry)
            if r.get("status") != "plan_found":
                pending_plan_failure = i
        if entry.get("tool") == "execute_planned_step":
            observed_after = any(e.get("tool") == "observe" and e.get("result")
                                 for e in timeline[i+1:i+2])
            step = dict(index=i, status=status, observed_after=observed_after)
            executions.append(step)
            if pending_plan_failure is not None and last_plan is not None:
                replans.append(dict(failed_plan_index=pending_plan_failure,
                     revised_plan_index=last_plan[0], **step,
                     successful_step=status == "completed" and observed_after))
                pending_plan_failure = None
        if command.get("action", {}).get("action_id") == "close_gripper":
            if status == "completed" and (r.get("completion") or {}).get("contact_object") == goal["object_id"]:
                grasps.append(i)
            elif status in ("timed_out", "timeout", "faulted") or entry.get("error"):
                failures.append(i)
    # Reuse the original retained-lift measurements on the suffix after regrasp.
    for failed in failures:
        regrasp = next((i for i in grasps if i > failed), None)
        if regrasp is None:
            continue
        observed = any(e.get("tool") == "observe" and e.get("result") for e in timeline[failed+1:regrasp])
        best = dwell = 0.
        previous = None
        for entry in timeline[regrasp:]:
            if (entry.get("command") or {}).get("action", {}).get("action_id") == "open_gripper":
                break
            r = entry.get("result") or {}
            observations = list(r.get("recorded_observations") or [])
            if r.get("observation"):
                observations.append(r["observation"])
            for obs in observations:
                obj = obs["objects"][goal["object_id"]]["body_origin_scene_m"]
                forces = obs["gripper_contact_force_n"].get(goal["object_id"])
                held = (forces is not None and min(forces) >= goal["minimum_side_force_n"]
                        and obj[1]-samples[0]["objects"][goal["object_id"]]["body_origin_scene_m"][1] >= goal["minimum_lift_m"]
                        and math.dist(obj, obs["tcp_scene_m"]) <= goal["maximum_object_tcp_distance_m"])
                dt = obs["time_s"]-previous[0] if previous else 0
                if previous and dt == 0:
                    continue
                dwell = dwell+dt if held and previous and previous[1] and 0 < dt <= goal["maximum_sample_gap_s"] else 0
                best = max(best, dwell)
                previous = (obs["time_s"], held)
        recoveries.append(dict(failed_index=failed, regrasp_index=regrasp, observed_feedback=observed,
                               retained_lift_s=best, verified=observed and best >= goal["retention_seconds"]-1e-9))
    holds = [s["grasp_hold"] for s in samples if s.get("grasp_hold")]
    evaluation = load(folder / ("post-interrupt-evaluation.json" if
                      (folder / "post-interrupt-evaluation.json").exists() else "evaluation.json"))
    replay = load(folder / ("post-interrupt-replay.json" if
                  (folder / "post-interrupt-replay.json").exists() else "replay.json"))
    strict = evaluation["passed"] and row.get("exit_code") == 0
    physical = bool(evaluation["checks"]) and all(v for k, v in evaluation["checks"].items()
                 if k not in ("protocol_completed", "no_terminal_fault")) and not faults
    guard_faults = [f for f in faults if any(text in str(f["receipt"].get("error", ""))
                    for text in ("Physical penetration limit", "Native joint excursion limit"))]
    return dict(seed=int(folder.name), strict_success=strict, physical_success=physical,
        replay_passed=replay["passed"], faults=faults, physical_guard_faults=guard_faults,
        collision_penetration_failures=[f for f in faults if "penetration limit" in str(f["receipt"].get("error", ""))],
        other_terminal_faults=[f for f in faults if f not in guard_faults],
        grasp_count=len(grasps), failed_grasp_count=len(failures), recoveries=recoveries,
        metrics=evaluation["metrics"], evaluation_failures=evaluation["failures"],
        planning=dict(calls=plans, executions=executions, replans=replans),
        holding=dict(sampled_statuses=dict(Counter(h["status"] for h in holds)),
            loss_observed=any(h.get("loss_latched") for h in holds),
            peak_translation_mm=measured_peak(holds, "peak_translation_mm"),
            peak_rotation_deg=measured_peak(holds, "peak_rotation_deg")),
        tokens={k: sum(u["usage"].get(k) or 0 for u in session.get("usage", []))
                for k in ("input_tokens", "cache_read_input_tokens", "output_tokens", "total_tokens")},
        inference_requests=session["trace"].get("inference_requests"),
        reported_responses=len(session.get("usage", [])),
        estimated_cost_usd=row.get("estimated_cost_usd", 0), wall_s=row.get("wall_s"),
        recorded_simulation_s=samples[-1]["time_s"]-samples[0]["time_s"],
        failure=session.get("failure"), interruption=row.get("interruption"))


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("root", type=Path)
    a = p.parse_args()
    spec = importlib.util.spec_from_file_location("evaluator", Path(__file__).with_name("evaluate-embodied-session.py"))
    evaluator = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(evaluator)
    reference_rows = []
    for folder in sorted((a.root / "references").glob("*/attempt/*")):
        if not folder.is_dir():
            continue
        row = dict(attempt=folder.parent.parent.name, seed=int(folder.name))
        if not (folder / "independent-evaluation.json").exists():
            row.update(physical_passed=False, replay_passed=False, interrupted_without_complete_recording=True)
        else:
            ev = load(folder / "independent-evaluation.json")
            rp = load(folder / "replay.json")
            row.update(physical_passed=ev["passed"], replay_passed=rp["passed"],
                       evaluation_failures=ev["failures"])
        reference_rows.append(row)
    (a.root / "references" / "summary.json").write_text(json.dumps(reference_rows, indent=2) + "\n")
    cohorts = {}
    for experiment in ("A", "B"):
        suite = a.root / f"live-{experiment}"
        summary_file = suite / ("cohort-summary.json" if (suite / "cohort-summary.json").exists() else "summary.json")
        summary = load(summary_file) if summary_file.exists() else dict(trials=[])
        by_seed = {r["seed"]: r for r in summary["trials"]}
        rows = []
        for seed in range(5101, 5113):
            row = by_seed.get(seed, {})
            try:
                rows.append(measure(suite / str(seed), row, evaluator))
            except (OSError, ValueError, KeyError) as error:
                rows.append(dict(seed=seed, strict_success=False, physical_success=False,
                    replay_passed=False, unavailable=str(error), runner=row))
        k = sum(r["strict_success"] for r in rows)
        cohorts[experiment] = dict(trials=rows, attempted=summary.get("attempted", 0),
            completed=summary.get("completed", 0), strict_success=k, physical_success=sum(r["physical_success"] for r in rows),
            replay_passed=sum(r["replay_passed"] for r in rows), wilson_95=wilson(k),
            estimated_cost_usd=sum(r.get("estimated_cost_usd", 0) for r in rows),
            wall_s=sum(r.get("wall_s") or 0 for r in rows),
            tokens={key: sum(r.get("tokens", {}).get(key, 0) for r in rows)
                    for key in ("input_tokens", "cache_read_input_tokens", "output_tokens", "total_tokens")},
            physical_guard_failures=sum(bool(r.get("physical_guard_faults")) for r in rows),
            collision_penetration_failures=sum(bool(r.get("collision_penetration_failures")) for r in rows),
            other_terminal_failures=sum(bool(r.get("other_terminal_faults")) for r in rows),
            grasp_successes=sum(r.get("grasp_count", 0) for r in rows),
            retained_lift_seeds=sum(r.get("metrics", {}).get("retention_s", 0) >= .5-1e-9 for r in rows),
            verified_grasp_recoveries=sum(x["verified"] for r in rows for x in r.get("recoveries", [])),
            planner_calls=sum(len(r.get("planning", {}).get("calls", [])) for r in rows),
            executed_planned_steps=sum(len(r.get("planning", {}).get("executions", [])) for r in rows),
            successful_replanned_steps=sum(x["successful_step"] for r in rows for x in r.get("planning", {}).get("replans", [])))
    (a.root / "summary.json").write_text(json.dumps(cohorts, indent=2) + "\n")
    lines = ["# P5.6 — autonomous embodied agent benchmark", "",
             "Original seeds 5101–5112; GPT-5.5; approved combined monitored allocation **$15**.",
             "Baseline: strict **1/12**, physical **2/12**. Original evidence is unchanged.", "",
             "| Metric | A: frozen fixtures | B: V3 hold-2n |", "|---|---:|---:|"]
    for field in ("attempted", "completed", "strict_success", "physical_success", "replay_passed", "physical_guard_failures", "collision_penetration_failures",
                  "other_terminal_failures", "grasp_successes", "retained_lift_seeds",
                  "verified_grasp_recoveries", "planner_calls", "executed_planned_steps",
                  "successful_replanned_steps", "estimated_cost_usd", "wall_s"):
        lines.append(f"| {field} | {cohorts['A'][field]} | {cohorts['B'][field]} |")
    for key in cohorts["A"]["tokens"]:
        lines.append(f"| {key} | {cohorts['A']['tokens'][key]} | {cohorts['B']['tokens'][key]} |")
    lines += ["", "**Budget accounting:** interrupted requests in A/5101 and A/5102 have no usage records.",
              "The operator approved a **$4 total reserve within the original $15 total** to continue the other seeds.",
              "Reported-token cost above excludes this reserve; the reserve is not a billing receipt.",
              "See `continuation-2/status.json` for reported cost plus reserved cost.", ""]
    lines += ["", "## Per-seed comparison", "",
              "| Seed | Baseline strict / physical | A strict / physical / replay | B strict / physical / replay |",
              "|---|---|---|---|"]
    for i, seed in enumerate(range(5101, 5113)):
        cells = []
        for e in ("A", "B"):
            r = cohorts[e]["trials"][i]
            if "unavailable" in r:
                cells.append(r.get("runner", {}).get("stage", "unattempted"))
            else:
                cells.append(" / ".join("PASS" if r[k] else "FAIL" for k in ("strict_success", "physical_success", "replay_passed")))
        lines.append(f"| {seed} | {'PASS' if seed == 5103 else 'FAIL'} / {'PASS' if seed in (5103, 5112) else 'FAIL'} | {' | '.join(cells)} |")
    lines += ["", "## Independent feasibility attempts", "",
              "These are credential-free reference runs, not autonomous successes. Interrupted attempts remain in the record.",
              "", "| Attempt | Seed | Physical | Replay |", "|---|---|---|---|"]
    for r in reference_rows:
        lines.append(f"| {r['attempt']} | {r['seed']} | {r['physical_passed']} | {r['replay_passed']} |")
    lines += ["", "## Interpretation and limitations", "",
        "- Strict and physical successes retain the original independent evaluator criteria; replay is separate.",
        "- Counts have denominator 12 per experiment; unattempted/missing records earn no success.",
        "- `summary.json` contains per-seed usage, timings, faults, grasp recovery, holding and planner details, plus Wilson 95% intervals.",
        "- Successful replanned steps mean a failed planner query followed by a revised plan, completed dispatch and explicit fresh observation. This is not necessarily completion of the task or of a multi-leg route.",
        "- V3 slip reports use measured relative pose and cumulative peaks. A has no persistent-hold telemetry; missing slip reports are unknown, not zero.",
        "- Contact is not automatically a collision failure. Physical guard faults and controller faults are reported separately; sampled observations do not certify continuous clearance.",
        "- Costs are reported-token list-price estimates, not billing reconciliation. The allocation monitor is not a hard billing cap.",
        "- A/5101 and A/5102 were interrupted under external monitoring. With explicit operator approval, the other 22 trials use an optional host-side request-boundary allocation stop. Planning and physics are unchanged, but the execution budget control is not uniform across all trials.",
        "- These are historically studied layouts, including V3 tuning inputs, not unseen holdouts. One stochastic run per seed cannot establish general reliability.",
        "", "## Media", "",
        "Execution GIFs are rendered from recorded simulation states with the existing MuJoCo renderer. No generated or interpolated motion.", ""]
    for e in ("A", "B"):
        gifs = sorted((a.root / f"live-{e}").glob("*/execution.gif"))
        for gif in gifs:
            lines.append(f"- [Experiment {e}, seed {gif.parent.name}]({gif.relative_to(a.root).as_posix()})")
    (a.root / "report.md").write_text("\n".join(lines) + "\n")


if __name__ == "__main__":
    main()
