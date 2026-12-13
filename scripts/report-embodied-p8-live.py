"""Publish the frozen P8 live cohort without dropping failed attempts."""
from __future__ import annotations

from collections import Counter
import json
from pathlib import Path
import statistics

ROOT = Path("evidence/embodied-p8/live")


def main():
    rows = json.loads((ROOT / "analysis.json").read_text())["trials"]
    summary = json.loads((ROOT / "holdout/summary.json").read_text())
    frozen = json.loads((ROOT / "freeze.json").read_text())
    assert len(rows) == 10
    successes = sum(r["strict_success"] for r in rows)
    cost = sum(r["estimated_cost_usd"] for r in rows)
    passed_rows = [r for r in rows if r["strict_success"]]
    avg = lambda key: statistics.mean(r[key] for r in rows)
    families = ("selection", "counterweight", "assembly", "handoff", "team_stack")
    lines = [
        "# P8 live embodied-agent generalization results", "",
        f"**Autonomous strict success: {successes}/10 ({successes * 10}%).** "
        f"Privileged scripted holdout reference: {summary['results']['reference']['successes']}/10.",
        "", "## Protocol and provenance", "",
        f"- Source commit: `{frozen['commit']}` (merged #77; parent epic #52).",
        "- GPT-5.5, Rust 1.95.0, MuJoCo 3.3.7, canonical native FormaRust service.",
        "- Ten first attempts: seeds 8201/8202 across five families. No retries or agent optimization.",
        "- Both roles share physical state, action history, deadline and allocation; "
        "the receiver starts a fresh conversation and observes the existing scene.",
        "- Public objectives and scoped observations only; private rubrics and scripted "
        "reference commands are not supplied to Goose.",
        "- User-approved allocation: $2/case, $20 nominal, with final-request overshoot risk.",
        "- Unchanged limits: 240 s, 100 tool attempts, 40 mutation attempts, 80 inference "
        "requests, 4096 output tokens/request, 1,000,000 cumulative reported tokens.",
        "- Development reference passed 4/4 before inference. All 10 live and 10 holdout "
        "reference recordings independently scored and natively replayed.",
        "- The trial-4 postprocessing error and host-only continuation are documented "
        "below; the original error remains in the evidence.",
        "", "Evidence: [protocol](../evidence/embodied-p8/live/protocol.md), "
        "[freeze](../evidence/embodied-p8/live/freeze.json), "
        "[runner summary](../evidence/embodied-p8/live/holdout/summary.json), "
        "[derived measurements](../evidence/embodied-p8/live/analysis.json), "
        "[audit](../evidence/embodied-p8/live/audit.json).",
        "", "## Success by family", "",
        "| Family | Live | Scripted |", "|---|---:|---:|",
    ]
    for family in families:
        selected = [r for r in rows if r["family"] == family]
        k = sum(r["strict_success"] for r in selected)
        lines.append(f"| {family} | {k}/2 ({k * 50}%) | 2/2 |")
    lines += ["", "## Per-seed results", "",
              "| Seed | Family | Strict | Estimated USD | Tools | Agent wall s | Recorded sim s | Failure class |",
              "|---|---|---|---:|---:|---:|---:|---|"]
    for row in rows:
        lines.append(f"| {row['seed']} | {row['family']} | {'pass' if row['strict_success'] else 'fail'} | "
                     f"{row['estimated_cost_usd']:.6f} | {row['tool_calls']} | {row['wall_s']:.2f} | "
                     f"{row['recorded_simulation_s']:.3f} | {', '.join(row['failure_classifications']) or '—'} |")
    for seed in (8201, 8202):
        lines.append(f"\nSeed {seed}: {sum(r['strict_success'] for r in rows if r['seed'] == seed)}/5.")
    amortized = f"${cost / successes:.6f}" if successes else "undefined (no successes)"
    successful_mean = f"${statistics.mean(r['estimated_cost_usd'] for r in passed_rows):.6f}" if passed_rows else "undefined"
    tokens = {k: sum(r["tokens"][k] for r in rows) for k in rows[0]["tokens"]}
    lines += [
        "", "## Cost, calls and timing", "",
        f"- Total reported-token estimate: **${cost:.6f}**; per trial: **${cost / 10:.6f}**.",
        f"- Cohort cost per successful task (failures included): **{amortized}**.",
        f"- Mean inference cost among successful trials only: {successful_mean}.",
        f"- Average tool attempts: **{avg('tool_calls'):.1f}**; agent wall time: "
        f"**{avg('wall_s'):.2f} s**; recorded simulated time: **{avg('recorded_simulation_s'):.3f} s**.",
        f"- Average full trial time including evaluation/replay: {avg('trial_wall_s'):.2f} s.",
        f"- Reported tokens: {tokens['input_tokens']:,} input "
        f"({tokens['cache_read_input_tokens']:,} cached), {tokens['output_tokens']:,} output.",
        f"- Usage complete for {sum(r['usage_complete'] for r in rows)}/10 sessions; "
        f"{sum(r['inference_requests'] for r in rows)} requests and "
        f"{sum(r['reported_responses'] for r in rows)} usage records.",
        "",
        "Costs use the frozen runner's $5/M input, $0.50/M cached input and $30/M output "
        "rates and long-context rule. These are estimates, not reconciled billing. "
        "Token counts include repeated context, not unique information. Wall measurements "
        "come from a shared WSL host with some overlapping offline compilation/rendering.",
        "", "## Physical failures and recoveries", "",
        f"- Strictly successful trials: {successes}/10. "
        f"Trials satisfying recorded physical checks when protocol/terminal flags are "
        f"excluded: {sum(r['physical_checks_passed'] for r in rows)}/10 "
        "(diagnostic only; not credited as autonomous successes).",
        f"- Recorded physical guard faults: {sum(len(r['physical_guard_faults']) for r in rows)}.",
        f"- Grasp closures: {sum(len(r['grasp_attempts']) for r in rows)}; "
        f"failed/noncompleted closures: {sum(c['status'] != 'completed' for r in rows for c in r['grasp_attempts'])}.",
        f"- Post-failure regrasp attempts: {sum(len(r['recoveries']) for r in rows)}; "
        f"verified recoveries: {sum(c['verified'] for r in rows for c in r['recoveries'])}.",
        f"- Additional closure attempts without an intervening release: "
        f"{sum(len(r['reclosures_without_release']) for r in rows)} "
        "(a recovery-attempt proxy, not a verified recovery).",
        "",
        "Recovery requires observed feedback, regrasp and a measured 35 mm lift retained "
        "for 0.5 s before release; a later close alone is not counted. Lack of a runtime "
        "holding-status field is not evidence that no slip occurred.",
    ]
    for row in rows:
        for fault in row["physical_guard_faults"]:
            diagnostic = fault["receipt"].get("fault_diagnostic") or {}
            pen = diagnostic.get("penetration") or {}
            lines.append(f"\n- {row['seed']}/{row['family']}, event {fault['index']}: "
                         f"{fault['receipt'].get('error')}; "
                         f"measured penetration {pen.get('measured_max_mm')} mm, "
                         f"limit {pen.get('limit_mm')} mm. Recorded diagnostic is retained.")
    classes = Counter(c for r in rows for c in r["failure_classifications"])
    plans = Counter()
    for row in rows:
        plans.update(row["planner_statuses"])
    lines += [
        "", "## Observable reasoning and planning failures", "",
        f"Failure classifications (may overlap): `{dict(classes)}`.",
        f"Planner response counts: `{dict(plans)}`.",
        "",
        "8201/assembly established the requested physical stack, but cumulative reported "
        "tokens reached 1,011,525 before protocol completion. It remains a strict failure. "
        "The budget's generic terminal message is distinguished from a physical fault "
        "using counters, receipts and independently measured placements.",
        "",
        "8201/handoff staged the correct object, then the receiver's transport ended in "
        "a floor penetration fault. The renderer stops at recorded valid states; it does "
        "not invent final feedback or render the rejected sample as accepted state. "
        "Private internal model reasoning is unavailable; causal claims are limited to "
        "observable decisions, commands, receipts and measurements.",
        "",
        "In 8201/handoff, events 48–60 include repeated `contact_review_required` "
        "responses and a `no_plan_found` response. Event 61 then directly calls "
        "`move_end_effector` toward green and faults. In 8201/team_stack, the receiver "
        "first closes with `position: 25`, lifts, receives a `no_plan_found` result "
        "and a `predicted_physical_fault` preview, then closes again with `position: 0` "
        "at event 61 and faults against the floor. These are concrete planning and "
        "grasp-recovery decisions to investigate, not evidence that the planner or "
        "runtime should accept unsafe contact.",
        "", "## Multi-agent handoff performance", "",
        "| Case | Handoff boundary recorded | Sender physical checks | Receiver physical checks | Strict task |",
        "|---|---|---|---|---|",
    ]
    for row in rows:
        if row["family"] not in ("handoff", "team_stack"):
            continue
        values = []
        for role in ("sender", "receiver"):
            placement = row["evaluation"].get("placements", {}).get(role)
            values.append("unavailable" if not placement else
                          str(all(v for k, v in placement["checks"].items()
                                  if k not in ("protocol_completed", "no_terminal_fault"))).lower())
        lines.append(f"| {row['seed']}/{row['family']} | {bool(row['handoff'])} | "
                     f"{values[0]} | {values[1]} | {row['strict_success']} |")
    lines += [
        "", "Role physical checks are diagnostic placement measurements. The canonical "
        "scorer also applies session-wide protocol/terminal flags to each role, so a "
        "receiver fault can make the sender's strict role score false even after valid "
        "staging. The table does not change official scoring. Shared identity and "
        "ordered commands are covered by native replay.",
        "", "## Host-side interruption", "",
        "After 8201/handoff, the original runner had already saved, replayed and scored "
        "the failure, but raised `'NoneType' object is not subscriptable` when reading "
        "`final_state.observation.time_s`. The wrapper stopped before the next trial. "
        "[The original summary](../evidence/embodied-p8/live/interrupted-summary.json) "
        "is preserved. Six pending cases continued through the same runner functions "
        "with explicit nullable-final-state metadata. There was no retry, changed "
        "physics, changed scoring or new agent build.",
        "", "## Comparison and limitations", "",
        f"The privileged reference achieved 10/10 versus live {successes}/10. This "
        "establishes fixture feasibility, not comparable autonomy: the reference has "
        "private coordinates, joint conventions and rubric access. Two public seeds "
        "per family are too few to establish broad generalization or hardware transfer. "
        "Sequential roles share one gantry; this is not simultaneous multi-robot control.",
        "", "## Next engineering priorities", "",
        "1. Reduce cumulative context/token overhead and reserve capacity for final "
        "observation and completion. Evaluate changes in a separately frozen follow-up.",
        "2. Investigate grasp retention, receiver transport geometry and responses "
        "to `contact_review_required`/predicted faults. Measure slip and closure "
        "semantics before direct motion or reclosure; keep physical guards unchanged.",
        "3. Make benchmark postprocessing tolerate fault-withheld final feedback and "
        "support explicit resume of unattempted cases with immutable attempt ledgers.",
        "4. Report role-local physical completion alongside session-level strict "
        "success, and expand unseen seeds/compositions after this baseline.",
        "", "## Recorded-state playback", "",
        "- [Selection success GIF](../evidence/embodied-p8/live/playback/8201-selection/execution.gif) "
        "· [offline OpenIndustries player](../evidence/embodied-p8/live/playback/8201-selection/index.html)",
        "- [Assembly strict failure GIF](../evidence/embodied-p8/live/playback/8201-assembly/execution.gif) "
        "· [player](../evidence/embodied-p8/live/playback/8201-assembly/index.html)",
        "- [Assembly success GIF](../evidence/embodied-p8/live/playback/8202-assembly/execution.gif) "
        "· [player](../evidence/embodied-p8/live/playback/8202-assembly/index.html)",
        "- [Handoff physical failure GIF](../evidence/embodied-p8/live/playback/8201-handoff/execution.gif) "
        "· [player](../evidence/embodied-p8/live/playback/8201-handoff/index.html)",
        "- [Collaborative stacking success GIF](../evidence/embodied-p8/live/playback/8202-team_stack/execution.gif) "
        "· [player](../evidence/embodied-p8/live/playback/8202-team_stack/index.html)",
        "",
        "Players use pinned OpenIndustries `913e87c1904422943eefc66c38aff8325384f48b`. "
        "GIF frames apply recorded poses, with timestamps/revisions in `gif-frames.json`. "
        "Download HTML and open locally; no provider requests or resimulation are used.",
        "", "## Verification", "",
        "Locked native/agent builds; 16 Goose unit tests; two native offline provider "
        "contracts including handoff; budget-monitor regression checks; 4 development "
        "and 20 holdout native replays. [Check results](../evidence/embodied-p8/live/checks.json). "
        "Frozen inputs/executables and recording hashes were audited; evidence was "
        "credential-scanned and large raw logs losslessly gzip-compressed.",
    ]
    Path("docs/embodied-p8-live-results.md").write_text("\n".join(lines) + "\n")
    print(f"Report: {successes}/10 strict successes; ${cost:.6f} estimated.")


if __name__ == "__main__":
    main()
