"""Classify a fixed P5 run, keeping physical success distinct from replay/recovery."""
import argparse
import gzip
import hashlib
import json
import math
from pathlib import Path
import shutil

parser=argparse.ArgumentParser()
parser.add_argument("raw",type=Path)
parser.add_argument("output",type=Path)
parser.add_argument("--sha",required=True)
args=parser.parse_args()
out=args.output
out.mkdir(parents=True,exist_ok=True)
live=json.loads((args.raw/"live/summary.json").read_text())
frozen=json.loads((args.raw/"frozen-suite.json").read_text())
rows=[]
base="https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-p5-benchmark/evidence/embodied-p5/"

def sanitized(data):
    return data.replace("/mnt/c/Users/isaya/code_projects/mapped-assembly/runtime-integration/FormaRust","/workspace/FormaRust").replace("/home/isayah","/home/user")

def copy_text(source,dest):
    dest.parent.mkdir(parents=True,exist_ok=True)
    dest.write_text(sanitized(source.read_text()),encoding="utf-8")

for original in live["trials"]:
    row=dict(original)
    seed=str(row["seed"])
    folder=args.raw/"live"/seed
    dest=out/"live"/seed
    dest.mkdir(parents=True,exist_ok=True)
    row["recoveries"]=[]
    row["physical_faults"]=[]
    row["classification"]=[]
    for path in folder.glob("*"):
        if path.is_file():
            if path.name in ("session.stdout","journal.jsonl"):
                data=sanitized(path.read_text()).encode()
                (dest/(path.name+".gz")).write_bytes(gzip.compress(data,mtime=0))
            elif path.suffix==".gif":
                shutil.copyfile(path,dest/path.name)
            elif path.name!="render-input.json":
                copy_text(path,dest/path.name)
    try:
        session=json.loads((folder/"session.stdout").read_text())
    except (OSError,ValueError):
        row["classification"].append("missing_session_evidence" if folder.exists() else row["stage"])
        rows.append(row)
        continue
    trace=session["trace"]
    timeline=trace["timeline"]
    calls=[]
    pending=[]
    for index,entry in enumerate(timeline):
        result=entry.get("result") or {}
        command=entry.get("command")
        receipt=result.get("receipt") or {}
        if command:
            calls.append(dict(index=index,tool=entry["tool"],command=command,receipt=receipt,
                              completion=result.get("completion"),error=entry.get("error"),
                              status=result.get("status"),cartesian_error_m=result.get("cartesian_error_m")))
        status=receipt.get("status")
        if status=="faulted" or result.get("status")=="faulted":
            row["physical_faults"].append({"index":index,"receipt":receipt})
        # A failed command followed by a new physical attempt is recovery effort;
        # completing that action is not sufficient to claim task recovery.
        failed_grasp=command and command.get("op")=="set_gripper" and status in ("timed_out","timeout")
        rejected=entry.get("error") and command and command.get("op") in ("check_reachability","move_end_effector","set_gripper","wait")
        if failed_grasp or rejected or status in ("timed_out","timeout"):
            pending.append(dict(failed_index=index,kind="failed_grasp" if failed_grasp else
                                "IK_rejection" if command.get("op")=="check_reachability" else
                                "gripper_command_rejection" if command.get("op")=="set_gripper" else "rejected_or_timed_out_action",
                                failure=entry.get("error") or receipt))
        elif command and command.get("op") in ("move_end_effector","set_gripper","wait") and pending:
            for failure in pending:
                failure.update(retry_index=index,retry_command=command,retry_status=status,
                               retry_action_completed=status=="completed",
                               overall_task_succeeded=bool(row.get("passed")))
                row["recoveries"].append(failure)
            pending=[]
    row["unrecovered_failures"]=pending
    goal=json.loads((folder/"goal.json").read_text())
    initial=session["initial"]["observation"]
    for recovery in row["recoveries"]:
        recovery["observed_failure_feedback"]=any(e.get("tool")=="observe"
            for e in timeline[recovery["failed_index"]+1:recovery["retry_index"]])
        if recovery["kind"]!="failed_grasp":continue
        regrasp=next((i for i in range(recovery["failed_index"]+1,len(timeline))
            if ((timeline[i].get("result") or {}).get("receipt") or {}).get("status")=="completed"
            and (timeline[i].get("result") or {}).get("completion",{})
            and (timeline[i]["result"]["completion"]).get("contact_object")==goal["object_id"]),None)
        recovery["subsequent_regrasp_index"]=regrasp
        best=dwell=0.0
        previous=None
        if regrasp is not None:
            for entry in timeline[regrasp:]:
                if (entry.get("command") or {}).get("action",{}).get("action_id")=="open_gripper":break
                result=entry.get("result") or {}
                samples=list(result.get("recorded_observations") or [])
                if result.get("observation"):samples.append(result["observation"])
                for obs in samples:
                    obj=obs["objects"][goal["object_id"]]["body_origin_scene_m"]
                    forces=obs["gripper_contact_force_n"].get(goal["object_id"])
                    held=(forces is not None and min(forces)>=goal["minimum_side_force_n"]
                          and obj[1]-initial["objects"][goal["object_id"]]["body_origin_scene_m"][1]>=goal["minimum_lift_m"]
                          and math.dist(obj,obs["tcp_scene_m"])<=goal["maximum_object_tcp_distance_m"])
                    if previous and obs["time_s"]==previous[0]:continue
                    dt=obs["time_s"]-previous[0] if previous else 0
                    dwell=dwell+dt if held and previous and previous[1] and 0<dt<=goal["maximum_sample_gap_s"] else 0
                    best=max(best,dwell)
                    previous=(obs["time_s"],held)
        recovery["subsequent_retained_lift_s"]=best
        recovery["grasp_recovery_verified"]=best>=goal["retention_seconds"]-1e-9
    if row["physical_faults"]:
        row["classification"].append("physical_guard_fault")
    if any(x["kind"]=="failed_grasp" for x in row["recoveries"]+pending):
        row["classification"].append("failed_grasp_attempt")
    if row.get("interruption") or "deadline" in str(session.get("failure","")).lower():
        row["classification"].append(row.get("interruption") or "timeout")
    if "budget" in str(session.get("failure","")).lower():
        row["classification"].append("session_budget_or_terminal_stop")
    evaluation=row.get("evaluation") or {}
    if not row.get("passed"):
        row["classification"].extend("evaluator:"+x for x in evaluation.get("failures",[]))
    else:
        row["classification"].append("physical_success")
    row["inference_requests_started"]=trace.get("inference_requests")
    row["reported_tokens"]=trace.get("reported_tokens")
    row["physical_checks_passed"]=bool(evaluation.get("checks")) and all(v for key,v in evaluation.get("checks",{}).items()
                                     if key not in ("protocol_completed","no_terminal_fault")) and not row["physical_faults"]
    row["completed_provider_responses"]=len(session.get("usage",[]))
    row["tokens"]={key:sum((u["usage"].get(key) or 0) for u in session.get("usage",[]))
                  for key in ("input_tokens","cache_read_input_tokens","output_tokens","total_tokens")}
    row["tool_attempts"]=trace.get("tool_attempts")
    row["mutation_attempts"]=trace.get("mutation_attempts")
    row["initial"]=session.get("initial",{}).get("observation")
    row["final"]=session.get("final_state",{}).get("observation") if session.get("final_state") else None
    row["final_error"]=session.get("final_error")
    row["commands"]=calls
    (dest/"actions.json").write_text(json.dumps(calls,indent=2)+"\n",encoding="utf-8")
    (dest/"recovery.json").write_text(json.dumps({"attempts":row["recoveries"],"unrecovered":pending},indent=2)+"\n")
    rows.append(row)

n=12
k=sum(bool(r.get("passed")) for r in rows)
z=1.959963984540054
p=k/n
den=1+z*z/n
center=(p+z*z/(2*n))/den
spread=z*math.sqrt(p*(1-p)/n+z*z/(4*n*n))/den
summary=dict(tested_sha=args.sha,planned=n,attempted=live["attempted"],completed=live["completed"],
             passed=k,success_rate=k/n,wilson_95=[center-spread,center+spread],
             replay_passed=sum(bool((r.get("replay") or {}).get("passed")) for r in rows),
             estimated_cost_usd=live["estimated_cost_usd"],approved_monitored_allocation_usd=25,
             cost_is_billing_receipt=False,fixtures_unchanged=True,
             recoveries=[{"seed":r["seed"],**attempt} for r in rows for attempt in r["recoveries"]],
             trials=rows)
summary["physical_checks_passed"]=sum(r.get("physical_checks_passed",False) for r in rows)
summary["verified_grasp_recoveries"]=sum(a.get("grasp_recovery_verified",False)
                                        for r in rows for a in r["recoveries"])
summary["failure_partition"]={
    "strict_success":k,
    "physical_guard_fault":sum(bool(r["physical_faults"]) for r in rows),
    "reported_token_budget":sum(not r["physical_faults"] and (r.get("reported_tokens") or 0)>=1_000_000 for r in rows),
    "protocol_only":sum(not r.get("passed") and r.get("physical_checks_passed",False) for r in rows)}
for name in ("frozen-suite.json","evaluator-tests.json","reference-replay-summary.json"):
    if (args.raw/name).exists():copy_text(args.raw/name,out/name)
for name in ("manifest.json","allocation.json"):
    copy_text(args.raw/"live"/name,out/"live"/name)
reference_rows=[]
for attempt in sorted(args.raw.glob("reference-attempt-*")):
    for folder in sorted(attempt.iterdir()):
        if not folder.is_dir():continue
        dest=out/"references"/attempt.name/folder.name
        dest.mkdir(parents=True,exist_ok=True)
        for file in folder.iterdir():
            if file.name=="session.json":
                (dest/"session.json.gz").write_bytes(gzip.compress(file.read_bytes(),mtime=0))
            elif file.is_file():copy_text(file,dest/file.name)
        evaluation=json.loads((folder/"evaluation.json").read_text())
        reference_rows.append(dict(attempt=attempt.name,seed=int(folder.name),evaluation=evaluation))
summary["reference_attempts"]=reference_rows
for category in ("build-initial","regressions"):
    for file in (args.raw/category).glob("*"):
        if file.is_file():copy_text(file,out/"checks"/category/file.name)
(out/"summary.json").write_text(json.dumps(summary,indent=2)+"\n",encoding="utf-8")
lines=[
    "# P5 — seeded autonomous container benchmark",
    f"\nTested source: `{args.sha}`. PR #60 remains draft. Original seeds **5101–5112**, no replacement or layout changes.",
    f"\n## Results\n\n**{k}/12 strict benchmark successes (physical + protocol)**, {summary['attempted']}/12 attempted, "
    f"{summary['completed']}/12 completed records. **{summary['replay_passed']}/12 replay successes**. "
    f"Wilson 95% interval: **{100*(center-spread):.1f}%–{100*(center+spread):.1f}%**. "
    "This is a small fixed benchmark, not a reliability guarantee.",
    f"\n{summary['physical_checks_passed']}/12 passed all measured physical criteria; protocol compliance "
    "is still required for strict success. Missing post-action observation is not waived. "
    f"**{summary['verified_grasp_recoveries']} feedback-driven grasp recoveries** established a new bilateral grasp "
    "and at least 0.5 s retained lift after a failed grasp; these are distinct from whole-task success.",
    "\nFailure partition: `"+json.dumps(summary["failure_partition"])+"`. "
    "Seeds 5102 and 5106 exhausted the unchanged 1,000,000 reported-token threshold; "
    "5112 met measured physical criteria but omitted the required explicit observation after its final wait. "
    "Neither failure is upgraded to a strict pass. Seed 5107's invalid gripper parameter was rejected "
    "before execution; its corrected retry subsequently faulted. This is command recovery, not a failed physical grasp.",
    f"\nApproved allocation: **US$25 monitored**, not a hard cap. Estimated reported-token cost: "
    f"**US${summary['estimated_cost_usd']:.4f}** at published GPT-5.5 standard pricing. "
    "No billing reconciliation is claimed. Usage and interruption metadata are retained.",
    "\n## Preflight and independent scoring",
    "\nAll twelve original fixtures passed canonical physical feasibility before inference. "
    "25 reference attempts are retained: the first 90 mm strategy exposed IK and penetration failures; "
    "the 70 mm strategy passed 11/12; wrist-aligned reference manipulation passed seed 5111. "
    "This changed the reference approach only, not a fixture, guard, solver, or agent. "
    "Accepted reference sequences also replayed without inference.",
    "\nThe evaluator passed a real canonical containment case and nine adversarial cases: outside, "
    "over-rim, floor intersection, missing support, unknown support, insufficient tool clearance, "
    "tilted-corner wall intersection, distractor displacement and missing dense samples. "
    "Synthetic negative evidence is explicitly test data, never counted as physical execution.",
    "\nThe generic Goose agent, model configuration, tool logic and physical guards are unchanged. "
    "The agent receives only the objective, tool schemas and scoped observations. The canonical "
    "reference, waypoints and hidden goal contract are not included in its input.",
    "\n## Per-seed results",
    "\n| Seed | Family | Physical | Replay | Lift mm | Retention s | Settling s | Responses | Seconds | Est. US$ |",
    "|---|---|---|---|---:|---:|---:|---:|---:|---:|"]
for row in rows:
    metrics=(row.get("evaluation") or {}).get("metrics",{})
    lines.append(f"| {row['seed']} | {row['family']} | {'PASS' if row.get('passed') else 'FAIL'} | "
                 f"{'PASS' if (row.get('replay') or {}).get('passed') else 'FAIL/not established'} | "
                 f"{metrics.get('maximum_lift_m',0)*1000:.3f} | {metrics.get('retention_s',0):.3f} | "
                 f"{metrics.get('final_settling_s',0):.3f} | {row.get('completed_provider_responses','unknown')} | "
                 f"{row.get('wall_s',0):.2f} | {row.get('estimated_cost_usd',0):.4f} |")
for row in rows:
    seed=row["seed"]
    scenario=json.loads((args.raw/"preflight-v1"/str(seed)/"scenario.json").read_text())
    object_id=scenario["object_id"]
    lines += [f"\n### Seed {seed} — {row['family']}",f"\nObjective: **{scenario['objective']}**",
              f"\nClassification: `{row['classification']}`.",
              "\nIndependent evaluation:\n```json\n"+json.dumps(row.get("evaluation"),indent=2)+"\n```",
              "\nReplay:\n```json\n"+json.dumps(row.get("replay"),indent=2)+"\n```",
              f"\nTokens: `{row.get('tokens')}`. Inference prepares: {row.get('inference_requests_started')}; "
              f"completed provider responses: {row.get('completed_provider_responses')}. "
              f"Wall latency: {row.get('wall_s')} s. Agent failure: `{row.get('failure')}`.",
              f"\nPhysical criteria alone passed: `{row.get('physical_checks_passed')}`; "
              f"reported tokens: `{row.get('reported_tokens')}`. `no_terminal_fault` in the original "
              "evaluator also fails on terminal session budgets; actual physical faults are listed separately below.",
              "\nRecovery attempts (action completion is distinct from task success):\n```json\n"+
              json.dumps(row["recoveries"],indent=2)+"\n```",
              "\nPhysical faults:\n```json\n"+json.dumps(row["physical_faults"],indent=2)+"\n```"]
    for label in ("initial","final"):
        obs=row.get(label)
        state=None if not obs else dict(time_s=obs["time_s"],tcp_scene_m=obs["tcp_scene_m"],
                    payload=obs["objects"][object_id],forces=obs["gripper_contact_force_n"].get(object_id))
        lines.append(f"\n{label} observation:\n```json\n{json.dumps(state,separators=(',',':'))}\n```")
    lines += [f"\nFinal observation error: `{row.get('final_error')}`. Faulted current states are not "
              "replaced with stale success claims.",
              f"\n[All actual calls/receipts]({base}live/{seed}/actions.json), "
              f"[full observations and conversation]({base}live/{seed}/session.stdout.gz), "
              f"[journal]({base}live/{seed}/journal.jsonl.gz), [goal]({base}live/{seed}/goal.json)."]
    if (out/"live"/str(seed)/"execution.gif").exists():
        lines.append(f"\n![Seed {seed} recorded execution](https://github.com/Mapped-Assembly/FormaRust/raw/refs/heads/feat/embodied-p5-benchmark/evidence/embodied-p5/live/{seed}/execution.gif)")
lines += [
    "\n## Recovery accounting and limitations",
    "\nEvery failed grasp, rejected IK query, timeout, guard fault and subsequent attempt is retained. "
    "Recovery records pair a failed command with subsequent physical action; a completed retry is not "
    "automatically successful grasp recovery. Inspect the linked transcripts and the independent task "
    "score. Seeds in the grasp-recovery category do not guarantee that the model attempts recovery.",
    "\nContainment uses all eight oriented-box corners via projected extents, measured floor contact, "
    "low velocities, retained lift, released contact, tool clearance and sampled settling. TCP clearance "
    "is not whole-gripper clearance. Dense samples do not prove continuous-time contact or that a "
    "distractor never moved between samples. No artificial attachments, live pose mutation or weakened "
    "physical guards were used.",
    "\nAn interrupted/failed agent still gets independent evaluation and replay where evidence permits. "
    "No seeds are dropped from the twelve-seed denominator. Replay proves repeatability of the measured "
    "command stream, including failures; it does not turn a failed physical task into a success.",
    "\n## Builds, reproduction and artifacts",
    "\nNative/WASM builds, workspace tests/clippy and Goose tests/clippy passed. The first browser "
    "regression launch lacked installed npm dependencies; its failure log is retained. Installing the "
    "pinned dependencies restored native/WASM physical regressions. See [checks]("+base+"checks).",
    "\nUse `docs/embodied-p5-benchmark.md`. The frozen suite, approved allocation and source hashes are "
    "recorded before inference. Large uncompressed traces and downloaded mesh assets remain outside "
    "Git; compressed sanitized transcripts and all failures are published. GIFs replay actual recorded "
    "joint and free-body poses in a rendering-only model, without physics stepping or interpolation.",
    "\nMachine-readable results: [summary.json]("+base+"summary.json). "
    "Pricing source: https://developers.openai.com/api/docs/models/gpt-5.5 ."]
(out/"report.md").write_text("\n".join(lines)+"\n",encoding="utf-8")
print(json.dumps({k:v for k,v in summary.items() if k not in ("trials","reference_attempts","recoveries")},indent=2))
