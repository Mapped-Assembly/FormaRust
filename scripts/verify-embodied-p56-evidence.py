"""Audit published P5.6 counts, frozen fixture bytes, usage and all replay reports without inference."""
import argparse
import gzip
import hashlib
import importlib.util
import json
from pathlib import Path


def load(path):
    if path.exists():
        return json.loads(path.read_text())
    return json.loads(gzip.decompress(Path(str(path) + ".gz").read_bytes()))


p = argparse.ArgumentParser(description=__doc__)
p.add_argument("root", type=Path)
a = p.parse_args()
spec = importlib.util.spec_from_file_location("runner", Path(__file__).with_name("run-embodied-p5.py"))
runner = importlib.util.module_from_spec(spec)
spec.loader.exec_module(runner)
summary = load(a.root / "summary.json")
reference_rows = load(a.root / "references/summary.json")
freeze = load(a.root / "freeze.json")
responses = requests = 0
total_cost = 0.0
fixture_files = 0
for experiment in ("A", "B"):
    rows = summary[experiment]["trials"]
    assert [r["seed"] for r in rows] == list(range(5101, 5113))
    assert len(rows) == 12 and all("unavailable" not in r for r in rows)
    frozen = load(a.root / "prepared" / experiment / "summary.json")
    assert hashlib.sha256((a.root / "prepared" / experiment / "summary.json").read_bytes()).hexdigest() == freeze["prepared_summaries"][experiment]
    hashes = {r["seed"]: r["fixture_sha256"] for r in frozen["trials"]}
    for row in rows:
        folder = a.root / f"live-{experiment}" / str(row["seed"])
        session = load(folder / "session.stdout")
        requests += session["trace"]["inference_requests"]
        responses += len(session["usage"])
        post = (folder / "post-interrupt-evaluation.json").exists()
        ev = load(folder / ("post-interrupt-evaluation.json" if post else "evaluation.json"))
        rp = load(folder / ("post-interrupt-replay.json" if post else "replay.json"))
        assert rp["passed"] and row["replay_passed"]
        assert row["strict_success"] == ev["passed"]  # No successful evaluation is being discarded/upgraded.
        assert row["tokens"]["total_tokens"] == sum(u["usage"]["total_tokens"] for u in session["usage"])
        cost = row["estimated_cost_usd"]
        journal = folder / "journal.jsonl"
        if journal.exists():
            metered_cost, metered = runner.usage_cost(journal)
            assert metered == session["usage"]
            assert abs(cost - metered_cost) < 1e-9
        total_cost += cost
        budget = session["trace"].get("inference_budget")
        if budget:
            assert abs(cost - budget["estimated_cost_usd"]) < 1e-9
            assert session["trace"]["inference_requests"] == len(session["usage"])
            assert not row.get("interruption")
        else:
            assert experiment == "A" and row["seed"] in (5101, 5102)
            assert session["trace"]["inference_requests"] == len(session["usage"]) + 1
        for name, expected in hashes[row["seed"]].items():
            assert hashlib.sha256((folder / "fixture" / name).read_bytes()).hexdigest() == expected
            fixture_files += 1
assert len(reference_rows) == 29
assert sum(r["replay_passed"] for r in reference_rows) == 27
assert sum(r["physical_passed"] for r in reference_rows) == 24
assert sum(r.get("interrupted_without_complete_recording", False) for r in reference_rows) == 2
accounting = load(a.root / "continuation-2/status.json")
assert requests - responses == 2
assert abs(accounting["reported_total_usd"] - total_cost) < 1e-9
assert accounting["missing_usage_reserve_usd"] == 4
assert accounting["accounted_total_usd"] <= accounting["approved_total_usd"] == 15
assert not accounting["new_unreported_usage"]
result = dict(passed=True, provider_calls=0, autonomous_sessions=24,
    autonomous_replays_passed=24, reference_recordings=27, reference_replays_passed=27,
    interrupted_reference_attempts=2, fixture_files_verified=fixture_files,
    requests_prepared=requests, metered_responses=responses, missing_usage_records=2,
    reported_cost_usd=total_cost, reserved_cost_usd=4,
    accounted_total_usd=total_cost+4, agent_cost_matches_external_accounting=True)
(a.root / "checks/final-evidence-audit.json").write_text(json.dumps(result, indent=2) + "\n")
print(json.dumps(result))
