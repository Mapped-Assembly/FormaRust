"""Independently audit saved P3 model transcripts and measured outcomes (no inference)."""
import argparse
import hashlib
import json
from pathlib import Path
import statistics

parser = argparse.ArgumentParser()
parser.add_argument("evidence", type=Path)
parser.add_argument("--initial-sha", required=True)
parser.add_argument("--final-sha", required=True)
parser.add_argument("--scoped-sha", required=True)
parser.add_argument("--pr", required=True)
args = parser.parse_args()
root = args.evidence
rows = []
for folder in sorted((root / "live").iterdir()):
    metadata = json.loads((folder / "metadata.json").read_text())
    r = json.loads((folder / "result.json").read_text())
    initial, final = r["observation"], r["final_observation"]
    calls = r["trace"]["physical_calls"]
    tools = [c["toolCall"]["value"] for m in r["conversation"]
             for c in m["content"] if c["type"] == "toolRequest"]
    text = [c["text"] for m in r["conversation"] if m["role"] == "assistant"
            for c in m["content"] if c["type"] == "text"]
    responses = {c["id"]: c["toolResult"] for m in r["conversation"]
                 for c in m["content"] if c["type"] == "toolResponse"}
    host_rejections = [response["error"] for response in responses.values()
                       if response["status"] == "error" and
                       ("Observe before each action" in response["error"] or
                        "Action budget exhausted" in response["error"])]
    selected = [c["toolCall"]["value"]["arguments"] for m in r["conversation"]
                for c in m["content"] if c["type"] == "toolRequest"
                and c["toolCall"]["value"]["name"] == "execute_action"
                and not (responses.get(c["id"], {}).get("error") in host_rejections)]
    commands = [{"action_id": c["command"]["action"]["action_id"],
                 "parameters": c["command"]["action"]["parameters"]} for c in calls]
    assert selected == commands, f"{folder.name}: model/executor command mismatch"
    assert tools[0]["name"] == "observe"
    observed_after_action = tools[-1]["name"] == "observe"
    expected = initial["axes"]["slide"]["position"] + (
        r["goal_scene_m"][0] - initial["tcp_scene_m"][0]) * 1000
    errors = [abs(a - b) * 1000 for a, b in zip(final["tcp_scene_m"], r["goal_scene_m"])]
    joint_error = abs(final["axes"]["slide"]["position"] - expected)
    time_delta = final["time_s"] - initial["time_s"]
    motion = time_delta > 0 and abs(final["axes"]["slide"]["position"] -
                                   initial["axes"]["slide"]["position"]) > 1e-9
    statuses = [(c.get("result") or {}).get("receipt", {}).get("status", "rejected") for c in calls]
    observed = r["trace"]["physical_observations"]
    if observed_after_action:
        assert observed[-1]["observation"] == final, "Final state differs from agent's post-action observation"
    violations = []
    for entry in observed:
        for axis, state in entry["observation"]["axes"].items():
            if not state["minimum"] <= state["position"] <= state["maximum"]:
                violations.append(f"{axis}: position outside bounds")
    for c in calls:
        feedback = (c.get("result") or {}).get("feedback")
        if feedback and feedback.get("fault"):
            violations.append(feedback["fault"])
    goal_achieved = max(errors) <= .5 and joint_error <= .5
    passed = (goal_achieved and motion and r["agent_run_completed"]
              and "completed" in statuses and observed_after_action and not violations)
    assert passed == r["passed"], "Independent evaluator disagrees with harness"
    recovery = passed and any(s in ("rejected", "timed_out") for s in statuses)
    usage = {field: sum(u["usage"].get(field) or 0 for u in r["usage"])
             for field in ("input_tokens", "output_tokens", "total_tokens")}
    row = {
        "trial": folder.name, "tested_sha": args.final_sha if folder.name in
        ("final-baseline", "recovery-final") else args.scoped_sha if folder.name in
        ("scoped-baseline", "recovery-08") else args.initial_sha,
        "model": r["model"], "provider_models": sorted(set(u["model"] for u in r["usage"])),
        "objective": r["objective"], "initial_observation": initial,
        "capabilities": r["initial_capabilities"], "model_tool_calls": tools,
        "action_statuses": statuses, "action_receipts_file": f"live/{folder.name}/result.json",
        "host_guard_rejections": host_rejections,
        "post_action_observations": [o["observation"] for o in observed[1:]],
        "final_observation": final, "expected_joint_mm": expected,
        "joint_error_mm": joint_error, "tcp_errors_mm": errors, "tolerance_mm": .5,
        "physical_goal_achieved": goal_achieved, "passed": passed,
        "post_action_observe_called": observed_after_action,
        "successful_recovery": recovery, "executed_motion": motion,
        "simulation_time_s": final["time_s"], "simulation_elapsed_s": time_delta,
        "latency_s": r["elapsed_s"], "wall_s": metadata["wall_s"],
        "model_requests": len(r["usage"]), "tokens": usage,
        "api_cost": sum(u["cost"] for u in r["usage"]) if all(u.get("cost") is not None for u in r["usage"]) else None,
        "constraint_violations": violations, "assistant_statements": text,
        "recovery_fixture": metadata["recovery_fixture"],
        "receipt_summary": [{"request_id": (c.get("result") or {}).get("receipt", {}).get("request_id"),
                             "status": status,
                             "time_s": (c.get("result") or {}).get("receipt", {}).get("time_s"),
                             "error": c.get("error") or (c.get("result") or {}).get("receipt", {}).get("error")}
                            for c, status in zip(calls, statuses)],
    }
    (folder / "evaluation.json").write_text(json.dumps(row, indent=2) + "\n", encoding="utf-8", newline="\n")
    rows.append(row)

aggregate = {
    "authenticated_trials": len(rows),
    "successful_task_completions": sum(r["passed"] for r in rows),
    "failed_tasks": sum(not r["passed"] for r in rows),
    "measured_goal_reached": sum(r["physical_goal_achieved"] for r in rows),
    "successful_recovery_attempts": sum(r["successful_recovery"] for r in rows),
    "observed_constraint_violations": sum(len(r["constraint_violations"]) for r in rows),
    "mean_target_error_mm": statistics.mean(r["joint_error_mm"] for r in rows),
    "max_target_error_mm": max(r["joint_error_mm"] for r in rows),
    "mean_latency_s": statistics.mean(r["latency_s"] for r in rows),
    "mean_tokens": statistics.mean(r["tokens"]["total_tokens"] for r in rows),
    "total_tokens": sum(r["tokens"]["total_tokens"] for r in rows),
}
summary = {"branch": "feat/embodied-p3-actions", "target": "dev", "pr": args.pr,
           "tested_commits": [args.initial_sha, args.scoped_sha, args.final_sha],
           "aggregate": aggregate, "trials": rows,
           "build_results": {
               "rust_toolchain": "1.95.0", "native_mujoco": "3.3.7", "wasm_mujoco": "4.1.0",
               "native_build": "pass", "wasm_build": "pass", "goose_build": "pass",
               "native_wasm_physical_e2e": "pass", "workspace_tests": "pass",
               "goose_tests": "pass", "format": "pass", "clippy": "pass",
               "wasm_core_check": "pass"},
           "changed_source_files": [
               ".github/workflows/live-goose-reasoning.yml",
               "crates/forma-core/src/execution.rs", "crates/forma-core/src/jobs.rs",
               "crates/forma-core/tests/execution.rs", "crates/forma-service/src/main.rs",
               "crates/forma-service/src/physics.rs", "scripts/test-execution.mjs",
               "scripts/evaluate-embodied-p3.py", "spikes/goose/README.md",
               "spikes/goose/src/bin/live_reasoning.rs"],
           "cost": "Provider did not report API cost; no estimate claimed"}
if (root / "ci.json").exists():
    summary["ci_results"] = json.loads((root / "ci.json").read_text(encoding="utf-8-sig"))
    (root / "ci.json").write_text(json.dumps(summary["ci_results"], indent=2) + "\n",
                                 encoding="utf-8", newline="\n")
(root / "summary.json").write_text(json.dumps(summary, indent=2) + "\n", encoding="utf-8", newline="\n")
lines = [
    "# FormaRust P3 — authenticated physical execution results",
    f"\nPR: {args.pr}; branch `feat/embodied-p3-actions`, target `dev`. Epic #52. Not merged.",
    f"\nTested initial implementation `{args.initial_sha}`; scoped-receipt follow-ups `{args.scoped_sha}`; final protocol clarification `{args.final_sha}`.",
    "\n## Aggregate\n\n```json\n" + json.dumps(aggregate, indent=2) + "\n```",
    "\n## Build and physical validation",
    "\nNative MuJoCo 3.3.7 and WASM MuJoCo 4.1.0 were built against the same Rust core. "
    "Real native/WASM E2E passed, including collision and impossible-completion regressions. "
    "Persistent native protocol tests passed: multiple actions, monotonic simulation time, "
    "unchanged state after rejected requests, stale revision/epoch rejection, changed duplicate "
    "rejection, exact retry idempotency, parameter/joint limits, rate validation, timeout recovery, "
    "cancellation and scoped receipts. Format, core/Goose tests and build logs are retained.",
    "\nEach trial starts a fresh process; all actions *within* that trial share one canonical "
    "MuJoCo instance. Goose has only observe and execute_action tools. The host supplies request "
    "identity/revision; the model selects the package action and parameters.",
    "\n## Results by trial",
    "\n| Trial | Expected mm | Measured mm | Error mm | Action statuses | Sim s | Wall s | Tokens | Result |",
    "|---|---:|---:|---:|---|---:|---:|---:|---|",
]
for r in rows:
    lines.append(f"| {r['trial']} | {r['expected_joint_mm']:.6f} | "
                 f"{r['final_observation']['axes']['slide']['position']:.6f} | "
                 f"{r['joint_error_mm']:.6f} | {', '.join(r['action_statuses'])} | "
                 f"{r['simulation_time_s']:.3f} | {r['wall_s']:.2f} | "
                 f"{r['tokens']['total_tokens']} | {'PASS' if r['passed'] else 'FAIL'} |")
for r in rows:
    lines += [f"\n### {r['trial']}", f"\nObjective: {r['objective']}",
              f"\nModel: `{r['model']}`; provider version: `{', '.join(r['provider_models'])}`.",
              "\nInitial: joint {:.6f} mm; TCP {} m; time {} s.".format(
                  r["initial_observation"]["axes"]["slide"]["position"],
                  r["initial_observation"]["tcp_scene_m"], r["initial_observation"]["time_s"]),
              "\nCapabilities:\n```json\n" + json.dumps(r["capabilities"], separators=(",", ":")) + "\n```",
              "\nActual model calls:\n```json\n" + json.dumps(r["model_tool_calls"], separators=(",", ":")) + "\n```",
              "\nReceipts:\n```json\n" + json.dumps(r["receipt_summary"], separators=(",", ":")) + "\n```",
              "\nHost guard rejections before runtime dispatch: " + json.dumps(r["host_guard_rejections"]) + ".",
              "\nPost-action measured observations (joint mm, TCP m, time s):\n```json\n" +
              json.dumps([{"joint_mm": o["axes"]["slide"]["position"], "tcp_m": o["tcp_scene_m"],
                           "time_s": o["time_s"]} for o in r["post_action_observations"]]) + "\n```",
              f"\nExpected joint = initial joint + 1000 × (goal X − initial measured TCP X) "
              f"= {r['expected_joint_mm']:.9f} mm. Final error {r['joint_error_mm']:.9f} mm; "
              f"TCP XYZ errors {r['tcp_errors_mm']} mm; tolerance 0.5 mm. "
              f"Motion executed: {r['executed_motion']}; final observe called: {r['post_action_observe_called']}. Physical goal reached: "
              f"{r['physical_goal_achieved']}; strict completion: {r['passed']}.",
              f"\nModel requests: {r['model_requests']}; tokens: {r['tokens']}; "
              f"inference-loop latency: {r['latency_s']:.3f}s; process wall: {r['wall_s']:.3f}s. Cost unavailable.",
              "\nModel's visible decisions/final statement:\n" + "\n".join("> " + t.replace("\n", "\n> ") for t in r["assistant_statements"]),
              f"\nFull transcript, receipts and evaluation: `live/{r['trial']}/`."]
lines += [
    "\n## Failed experiments and fixes",
    "\nInitial branch formatting failed. Rust 1.95 clippy rejected two Boolean expressions; "
    "equivalent simplifications preserve validation. All failure logs remain in `initial/`.",
    "\nThe 0.5-second recovery trial timed out three times, then the agent stopped after observing "
    "the target. Its physical goal was reached but no full action completion occurred: strict FAIL, "
    "not counted as successful task completion. The follow-up uses a 0.8-second fixture deadline; "
    "this change is explicit, and neither trial's evaluator or canonical completion checks were weakened.",
    "\nThe first 0.8-second trial completed the recovered action but omitted a separate final "
    "observe call, relying on receipt measurements instead. It remains a strict FAIL. The final "
    "follow-up clarifies the general system instruction to call observe after every action, "
    "including completed, failed or rejected actions. It does not prescribe action selection or parameters.",
    "\nReceipt feedback initially included unscoped engine measurements. Follow-up fix applies "
    "the existing canonical observation projection and omits raw feedback from the public receipt. "
    "Original trial transcripts are retained; these contain synthetic fixture measurements only.",
    "\n## Implemented and tested scope / limitations",
    "\nDemonstrated one-axis joint action execution, measured TCP-X verification with fixed 1:1 "
    "mapping, persistent state, and model-selected recovery. No Cartesian planner, physical grasping, "
    "general manipulation or real hardware is demonstrated. Native persistent actions are tested; "
    "WASM regression tests pass, but there is no live persistent WASM agent execution claim.",
    "\nThe evaluator checks final measured positions, observation ordering and completion receipts, "
    "not receipts alone. Zero observed constraint violations refers to recorded states plus the "
    "runtime's per-step enforcement; no independent continuous trajectory recorder was added.",
    "\n## Repository changes\n\n" + "\n".join("- `" + p + "`" for p in summary["changed_source_files"]) +
    "\n- `evidence/embodied-p3/`: sanitized full trial records, build logs and reports.",
    "\n## Evidence and reproduction",
    "\n`summary.json`, per-trial `evaluation.json`, `result.json` (full visible conversation and tool "
    "results), `metadata.json`, `stderr.log`; `fixed/interactive-protocol.json`, "
    "`fixed/interactive-actions.json`, `fixed/physics.json`; `initial/` failed-attempt logs. "
    "Opaque provider thinking signatures are omitted from published copies; raw originals remain local.",
    "\n```bash\nexport MUJOCO_DYNAMIC_LINK_DIR=/path/to/mujoco\nexport LD_LIBRARY_PATH=\"$MUJOCO_DYNAMIC_LINK_DIR\"\n"
    "cargo build --locked -p forma-service --features mujoco\nbash scripts/build-browser.sh\n"
    "npm ci --prefix bindings/browser\nmkdir -p evidence\n"
    "FORMA_EXECUTION_EVIDENCE=\"$PWD/evidence\" node scripts/test-execution.mjs\n"
    "# Supply OPENAI_API_KEY and FORMA_REASONING_MODEL through your private environment.\n"
    "# Optional varied goal: export FORMA_GOAL_X_M=0.15\n"
    "cargo run --locked --manifest-path spikes/goose/Cargo.toml --bin live_reasoning -- "
    "--execute target/debug/forma-service evidence/interactive-cell/machine-package.json "
    "evidence/interactive-cell/observation.json\n```",
]
if "ci_results" in summary:
    lines += ["\n## CI results\n\n```json\n" + json.dumps(summary["ci_results"], indent=2) + "\n```"]
(root / "report.md").write_text("\n".join(lines) + "\n", encoding="utf-8", newline="\n")
(root / "sha256.json").write_text(json.dumps({
    str(p.relative_to(root)).replace("\\", "/"): hashlib.sha256(p.read_bytes()).hexdigest()
    for p in root.rglob("*") if p.is_file() and p.name != "sha256.json"
}, indent=2) + "\n", encoding="utf-8", newline="\n")
print(json.dumps(aggregate, indent=2))
