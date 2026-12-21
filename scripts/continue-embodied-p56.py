"""Continue only unattempted P5.6 seeds, charging the operator-approved missing-usage reserve."""
import argparse
import importlib.util
import json
import os
from pathlib import Path
import subprocess
from types import SimpleNamespace


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("evidence", type=Path)
    p.add_argument("workspace", type=Path, help="NEW Linux-native working directory, later copied into evidence")
    p.add_argument("binary", type=Path)
    p.add_argument("agent", type=Path)
    p.add_argument("--approved-missing-usage-reserve-usd", type=float, required=True)
    p.add_argument("--continuation-round", type=int, choices=(1, 2), default=1)
    p.add_argument("--allow-live-inference", action="store_true")
    a = p.parse_args()
    reserve = a.approved_missing_usage_reserve_usd
    assert a.allow_live_inference and reserve == 2 * a.continuation_round
    a.evidence, a.workspace = a.evidence.resolve(), a.workspace.resolve()
    assert not str(a.workspace).startswith("/mnt/"), "Use a native Linux filesystem for live journals"
    spec = importlib.util.spec_from_file_location("runner", Path(__file__).with_name("run-embodied-p5.py"))
    runner = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(runner)
    frozen = json.loads((a.evidence / "freeze.json").read_text())
    assert runner.sha(a.binary) == frozen["binary_sha256"]
    agent_freeze = frozen if a.continuation_round == 1 else json.loads(
        (a.evidence / "budget-agent-freeze.json").read_text())
    assert runner.sha(a.agent) == agent_freeze["agent_sha256"]
    prior_cost = 0
    prior_seeds = list(range(5101, 5101 + a.continuation_round))
    for seed in prior_seeds:
        prior = a.evidence / "live-A" / str(seed)
        session = json.loads((prior / "session.stdout").read_text())
        cost, prior_usage = runner.usage_cost(prior / "journal.jsonl")
        prior_cost += cost
        assert session["trace"]["inference_requests"] == len(prior_usage) + 1
        assert len(session["usage"]) == len(prior_usage)
    assert os.environ.get("OPENAI_API_KEY")
    os.environ["FORMA_REASONING_MODEL"] = "gpt-5.5"
    a.workspace.mkdir(parents=True, exist_ok=False)
    seeds = [("A", s) for s in range(5101 + a.continuation_round, 5113)] + [("B", s) for s in range(5101, 5113)]
    runner.save(a.workspace / "manifest.json", dict(seeds=seeds, model="gpt-5.5",
        approved_total_usd=15, missing_usage_reserve_usd=reserve, prior_reported_cost_usd=prior_cost,
        prior_seeds_not_retried=prior_seeds, agent_sha256=runner.sha(a.agent),
        budget_at_request_boundary=a.continuation_round == 2, runner_commit=subprocess.check_output(
            ["git", "rev-parse", "HEAD"], text=True).strip()))
    rows = {"A": [], "B": []}
    spent = prior_cost
    uncertain = False
    for index, (experiment, seed) in enumerate(seeds):
        suite = a.evidence / "prepared" / experiment
        assert runner.sha(suite / "summary.json") == frozen["prepared_summaries"][experiment]
        hashes = {r["seed"]: r["fixture_sha256"] for r in json.loads((suite / "summary.json").read_text())["trials"]}
        proof = a.evidence / "feasibility" / experiment / str(seed)
        assert json.loads((proof / "evaluation.json").read_text())["passed"]
        assert json.loads((proof / "provenance.json").read_text())["fixture_sha256"] == hashes[seed]
        out = a.workspace / f"live-{experiment}"
        out.mkdir(exist_ok=True)
        allocation = max(0, (15 - reserve - spent - 1) / (len(seeds) - index))
        if uncertain or allocation < .25:
            row = dict(seed=seed, passed=False, stage="unattempted_unreported_usage" if uncertain else "unattempted_allocation_exhausted")
        else:
            args = SimpleNamespace(source=suite, binary=a.binary.resolve(), agent=a.agent.resolve(),
                prepared_suite=suite, prepare_only=False, frozen_hashes=hashes, trial_allocation=allocation,
                budget_at_request_boundary=a.continuation_round == 2)
            try:
                row = runner.run_trial(runner.scenario(seed), args, out / str(seed))
            except Exception as error:
                row = dict(seed=seed, passed=False, stage="runner_error", error=str(error), spending_uncertain=True)
            spent += row.get("estimated_cost_usd", 0)
            uncertain = row.get("spending_uncertain", False)
        rows[experiment].append(row)
        for e, trials in rows.items():
            folder = a.workspace / f"live-{e}"
            folder.mkdir(exist_ok=True)
            runner.save(folder / "summary.json", dict(planned=12-a.continuation_round if e == "A" else 12,
                attempted=sum(not r["stage"].startswith("unattempted") for r in trials),
                completed=sum(r["stage"] == "complete" for r in trials),
                passed=sum(r["passed"] for r in trials), trials=trials,
                estimated_cost_usd=sum(r.get("estimated_cost_usd", 0) for r in trials)))
        runner.save(a.workspace / "status.json", dict(reported_total_usd=spent,
            missing_usage_reserve_usd=reserve, accounted_total_usd=spent+reserve, approved_total_usd=15,
            new_unreported_usage=uncertain))
        print(json.dumps(dict(experiment=experiment, seed=seed, stage=row["stage"],
                             passed=row["passed"], reported_total_usd=spent)), flush=True)


if __name__ == "__main__":
    main()
