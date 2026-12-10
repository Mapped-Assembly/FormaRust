"""Publish bounded, sanitized autonomous-session evidence without inference or physics."""
import argparse
import gzip
import hashlib
import json
from pathlib import Path
import shutil

parser = argparse.ArgumentParser()
parser.add_argument("raw", type=Path)
parser.add_argument("output", type=Path)
parser.add_argument("--sha", required=True)
parser.add_argument("--evaluator-sha", required=True)
args = parser.parse_args()
out = args.output
out.mkdir(parents=True, exist_ok=True)
base = "https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-p4-session/evidence/embodied-agent-session/"
rows = []

def sanitize(text):
    return text.replace("/mnt/c/Users/isaya/code_projects/mapped-assembly/runtime-integration/FormaRust", "/workspace/FormaRust").replace("/home/isayah", "/home/user")

for folder in sorted(args.raw.iterdir()):
    if not (folder / "metadata.json").exists():
        continue
    dest = out / folder.name
    dest.mkdir(exist_ok=True)
    metadata = json.loads((folder / "metadata.json").read_text())
    row = dict(name=folder.name, metadata=metadata, tested_sha=args.sha if
               folder.name.startswith("committed-") or folder.name in ("operator-cancellation-fixed","operator-cancellation-inference") else
               "6e6067d46d99eba1d22398fa1cf96bc9661f9f40" if folder.name=="initial-autonomous" else
               "intermediate working tree before early-cancellation fix")
    row["trial_kind"] = "cancellation control" if folder.name.startswith("operator-cancellation") else "autonomous placement"
    for name in ("metadata.json", "objective.txt", "goal.json", "evaluation.json", "replay.json", "stderr.log"):
        if (folder / name).exists():
            (dest/name).write_text(sanitize((folder/name).read_text()), encoding="utf-8")
    for file in folder.glob("replay-before-*.json"):
        shutil.copyfile(file,dest/file.name)
    for name in ("session.json", "journal.jsonl"):
        if (folder/name).exists():
            data = sanitize((folder/name).read_text()).encode()
            (dest/(name+".gz")).write_bytes(gzip.compress(data,mtime=0))
    for name in ("evaluation", "replay"):
        row[name] = json.loads((folder/(name+".json")).read_text()) if (folder/(name+".json")).exists() else None
    try:
        session = json.loads((folder/"session.json").read_text())
    except (ValueError, FileNotFoundError):
        row.update(session_available=False, failure="Interrupted before a session summary was emitted",
                   model_requests=None, usage=None, physical_outcome="not established")
        rows.append(row)
        continue
    trace = session["trace"]
    timeline = trace["timeline"]
    usage = session.get("usage", [])
    row.update(session_available=True, failure=session.get("failure"),
               final_error=session.get("final_error"),final_state_available=session.get("final_state") is not None,
               model_requests_started=trace.get("inference_requests"),
               completed_provider_responses=len(usage),
               usage={key:sum(u["usage"].get(key,0) or 0 for u in usage)
                      for key in ("input_tokens","output_tokens","total_tokens","cache_read_input_tokens")},
               elapsed_s=session["elapsed_s"], tool_attempts=trace["tool_attempts"],
               mutation_attempts=trace["mutation_attempts"], protocol_completed=session["protocol_completed"],
               limits=session["limits"])
    observations=[session["initial"]["observation"]]
    commands=[]
    for entry in timeline:
        result=entry.get("result")
        if isinstance(result,dict):
            observations.extend(result.get("recorded_observations") or [])
            if result.get("observation"):
                observations.append(result["observation"])
        command=entry.get("command")
        if command:
            commands.append(dict(tool=entry["tool"],command=command,error=entry.get("error"),
                receipt=(result or {}).get("receipt"),completion=(result or {}).get("completion"),
                reachable=(result or {}).get("reachable"),
                measured_error_m=(result or {}).get("cartesian_error_m"),
                status=(result or {}).get("status")))
    if session.get("final_state"):
        observations.append(session["final_state"]["observation"])
    first,last=observations[0],observations[-1]
    highest=max(observations,key=lambda o:o["objects"]["cube"]["body_origin_scene_m"][1])
    row.update(initial=first,peak_lift_observation=highest,final=last,commands=commands,
               observed_samples=len(observations),
               physical_faults=[e for e in commands if e["status"]=="faulted" or
                                (e["receipt"] or {}).get("status")=="faulted"])
    (dest/"actions.json").write_text(json.dumps(commands,indent=2)+"\n",encoding="utf-8")
    if (folder/"execution.gif").exists() and (folder.name.startswith("committed-") or folder.name == "varied-placement"):
        shutil.copyfile(folder/"execution.gif",dest/"execution.gif")
    rows.append(row)

for folder_name in ("build-initial","checks-before-journal","checks","controls"):
    source=args.raw/folder_name
    if source.exists():
        dest=out/"checks"/folder_name
        dest.mkdir(parents=True,exist_ok=True)
        for file in source.iterdir():
            if file.is_file() and file.suffix in (".log",".json"):
                (dest/file.name).write_text(sanitize(file.read_text()),encoding="utf-8")
summary=dict(tested_sha=args.sha,pr=58,draft=True,model="gpt-5.5",trials=rows,
             evaluator_sha=args.evaluator_sha,
             autonomous_placement_passes=sum(bool(r.get("evaluation") and r["evaluation"]["passed"]) for r in rows),
             replay_passes=sum(bool(r.get("replay") and r["replay"]["passed"]) for r in rows),
             llm_input="Natural-language objective, generic tool schemas and measured scoped observations only",
             evaluator_goal_exposed_to_agent=False,
             cost="Not returned by provider; no dollar estimate claimed. Cancelled requests may have unreported usage.")
summary["autonomous_placement_attempts"]=sum(r["trial_kind"]=="autonomous placement" for r in rows)
summary["cancellation_controls"]=sum(r["trial_kind"]=="cancellation control" for r in rows)
(out/"summary.json").write_text(json.dumps(summary,indent=2)+"\n",encoding="utf-8")
lines=[
    "# P4 — autonomous SO-101 manipulation validation",
    f"\nTested implementation: `{args.sha}`. PR #58 remains **draft**, targeting `dev`.",
    f"\nEvaluator/replay/report revision: `{args.evaluator_sha}`. No runtime changes after the tested implementation.",
    "\n## Result",
    f"\n**{summary['autonomous_placement_passes']}/{summary['autonomous_placement_attempts']} independently verified autonomous placement trials**, "
    f"plus {summary['cancellation_controls']} intentional cancellation controls; "
    f"**{summary['replay_passes']} successful no-inference replays**. All attempts, including cancellation "
    "failures, are retained below. The agent independently selected multi-joint moves, grasp positions "
    "and gripper actions from live measurements; no reference controller, movement sequence, coordinates "
    "or evaluator goal contract was provided to it.",
    "\n## Implementation and validation",
    "\nNative runtime and Goose compiled. Workspace tests/clippy, MuJoCo-feature clippy, native/WASM "
    "execution regressions, Goose tests/clippy and adversarial evidence checks passed. Real SO-101 and "
    "gantry tool integration tests verify rejected waits/actions, required re-observation, stale identity "
    "rejection and successful recovery. Unit tests cover tool/mutation/request/token budgets and terminal "
    "transport failures. Logs: [checks]("+base+"checks).",
    "\nCorrections: formatting; terminal budget enforcement; explicit 4096-token output limit, "
    "80-request limit and reported-token stopping threshold; bounded native reads; no retry after ambiguous "
    "transport failure; Ctrl-C registered before native startup; append-only evidence journal; "
    "exact replay comparison for integer revisions and comparison of final rejection errors.",
    "\nThe first replay of the guard-fault trial exposed mismatched JSON string quoting in the replay "
    "checker. Its failed result is retained as `committed-baseline/replay-before-error-quoting-fix.json`. "
    "After matching the native error serialization, all commands and the final rejection replayed identically.",
    "\n## Every attempted session",
    "\n| Attempt | Exit | Independent outcome | Replay | Provider responses | Wall seconds |",
    "|---|---:|---|---|---:|---:|"
]
for r in rows:
    evaluation=r.get("evaluation")
    replay=r.get("replay")
    lines.append(f"| {r['name']} | {r['metadata']['exit_code']} | "
                 f"{'PASS' if evaluation and evaluation['passed'] else 'FAIL / not established'} | "
                 f"{'PASS' if replay and replay['passed'] else 'not established'} | "
                 f"{r.get('completed_provider_responses','unknown')} | {r['metadata']['wall_s']:.3f} |")
for r in rows:
    name=r["name"]
    lines += [f"\n### {name}",f"\nObjective: **{r['metadata']['objective']}**",
              f"\nType: {r['trial_kind']}. Source: `{r['tested_sha']}`. Fixture: `{r['metadata']['fixture']}`.",
              f"\n[Full sanitized session]({base}{name}/session.json.gz), "
              f"[metadata]({base}{name}/metadata.json), [stderr]({base}{name}/stderr.log)."]
    if not r["session_available"]:
        lines += ["\nEarly SIGINT terminated this attempt before evidence summary/handler registration. "
                  "Exit -2 is preserved as a failed cancellation-control experiment, not a physical success. "
                  "The handler registration was moved before native startup and retested."]
        continue
    lines += [f"\nIndependent evaluator:\n```json\n{json.dumps(r['evaluation'],indent=2)}\n```",
              f"\nDeterministic replay:\n```json\n{json.dumps(r['replay'],indent=2)}\n```",
              f"\nUsage: `{json.dumps(r['usage'])}`. Completed provider responses: "
              f"{r['completed_provider_responses']}; inference prepares started: "
              f"{r.get('model_requests_started')}. Elapsed: {r['elapsed_s']:.3f} s. "
              f"Failure: `{r['failure']}`. Physical guard faults: **{len(r['physical_faults'])}**.",
              f"\nFinal state available: `{r['final_state_available']}`. Final observe error: `{r['final_error']}`. "
              "When final state is unavailable, the final entry below is only the **last valid recorded sample**, "
              "not a claim about the faulted state.",
              "\nInitial / peak-lift / final (or last-valid) object observations:"]
    for label in ("initial","peak_lift_observation","final"):
        o=r[label]
        state=dict(time_s=o["time_s"],tcp_scene_m=o["tcp_scene_m"],cube=o["objects"]["cube"],
                   forces=o.get("gripper_contact_force_n"),target=o["objects"]["target"]["body_origin_scene_m"])
        lines += [f"\n**{label}**\n```json\n{json.dumps(state,separators=(',',':'))}\n```"]
    lines += ["\nActual native commands and physical execution receipts:",
              "\n| Tool | Agent-derived command/parameters | Receipt/status |",
              "|---|---|---|"]
    for c in r["commands"]:
        receipt=c["receipt"] or {}
        status=json.dumps(dict(status=c["status"],receipt=receipt,completion=c["completion"],
                              error=c["error"],measured_error_m=c["measured_error_m"]),separators=(",",":"))
        lines.append(f"| {c['tool']} | `{json.dumps(c['command'],separators=(',',':'))}` | `{status}` |")
    lines += [f"\nAll tool calls (including reads), results, messages and dense intermediate observations "
              f"are retained in [session.json.gz]({base}{name}/session.json.gz). "
              f"The compact [actions.json]({base}{name}/actions.json) includes every native mutation/IK command."]
    if (out/name/"execution.gif").exists():
        lines += ["\nRecorded measured state replay (not generated imagery or interpolated trajectories):",
                  f"\n![{name}](https://github.com/Mapped-Assembly/FormaRust/raw/refs/heads/feat/embodied-p4-session/evidence/embodied-agent-session/{name}/execution.gif)"]
lines += [
    "\n## Physical validity",
    "\nThe pinned P3 SO-101 fixture uses native MuJoCo 3.3.7, real mesh collisions, contacts, friction "
    "and gravity. Initial variant placements are authored before startup. No teleportation, attachments, "
    "welds, live pose writes or weakened validation were used. Penetration and joint guards remain unchanged. "
    "Every evaluator/replay invocation is independent of inference and uses the preserved command stream.",
    "\n## Limitations and budget semantics",
    "\nThese are tabletop SO-101 demonstrations, not arbitrary-task or hardware reliability claims. "
    "The model sees structured state and package capabilities, not camera vision. Tool-Z IK is not a "
    "full six-DOF or collision-free path planner. Dense samples establish sampled retention/settling, not "
    "continuous-time guarantees. Replay is deterministic for this pinned binary/fixture; floating values "
    "are compared with abs 1e-8 / rel 1e-9 tolerance; integers and structure are exact.",
    "\nThe 1,000,000 reported-token stop is checked before new inference and can be crossed by the last "
    "response; it is not a hard monetary cap. Cancelled in-flight requests may be billed without returned "
    "usage. API cost was not returned. Native calls are synchronous but bounded to a 15-second read "
    "timeout, so Ctrl-C may be delayed while a call finishes. An external 300-second process-group "
    "watchdog protects the full trial. Append-only journals preserve interrupted commands.",
    "\n## Reproduction and evidence",
    "\nFollow `docs/embodied-agent-session.md`: build native and Goose, prepare the pinned P3 fixture, "
    "configure the authorized model/key in environment variables, run `live_reasoning --session`, "
    "then independently run evaluator and replay. Varied placement uses "
    "`prepare-so101-manipulation.py ... --cube-xy .21 .015 --target-xy .22 -.08`.",
    "\nLarge uncompressed sessions/journals and meshes are outside Git. Published gzip traces are "
    "sanitized and lossless relative to the published content; manifest hashes are in `sha256.json`. "
    "The GIF renderer loads recorded joint/free-body poses into a separate rendering-only model and "
    "does not step physics. Summary: [summary.json]("+base+"summary.json).",
]
(out/"report.md").write_text("\n".join(lines)+"\n",encoding="utf-8")
print(json.dumps({k:v for k,v in summary.items() if k!="trials"},indent=2))
