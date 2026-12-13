"""Publish completed Linux-native continuation evidence without replacing the interrupted attempt."""
import argparse
import importlib.util
import json
from pathlib import Path
import shutil


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("evidence", type=Path)
    p.add_argument("workspace", type=Path)
    p.add_argument("--continuation-round", type=int, choices=(1, 2), default=1)
    a = p.parse_args()
    spec = importlib.util.spec_from_file_location("runner", Path(__file__).with_name("run-embodied-p5.py"))
    runner = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(runner)
    archive = a.evidence / ("continuation" if a.continuation_round == 1 else "continuation-2")
    archive.mkdir(exist_ok=False)
    for name in ("manifest.json", "status.json"):
        shutil.copyfile(a.workspace / name, archive / name)
    prior = json.loads((a.evidence / "live-A" / "summary.json").read_text())["trials"][0]
    folder = a.evidence / "live-A" / "5101"
    session = json.loads((folder / "session.stdout").read_text())
    prior = dict(prior, estimated_cost_usd=runner.usage_cost(folder / "journal.jsonl")[0],
        wall_s=session["elapsed_s"], monitor_wall_s=prior["wall_s"],
        interruption="monitor_error_operator_cancelled", session_unavailable=False,
        missing_usage_reserve_usd=2,
        evaluation=json.loads((folder / "post-interrupt-evaluation.json").read_text()),
        replay=json.loads((folder / "post-interrupt-replay.json").read_text()))
    for experiment in ("A", "B"):
        source = a.workspace / f"live-{experiment}"
        dest = a.evidence / f"live-{experiment}"
        dest.mkdir(exist_ok=True)
        continuation = json.loads((source / "summary.json").read_text())
        shutil.copyfile(source / "summary.json", archive / f"{experiment}-summary.json")
        for path in sorted(source.iterdir()):
            if path.is_dir():
                assert not (dest / path.name).exists(), "Never replace an attempted seed"
                shutil.copytree(path, dest / path.name)
        if a.continuation_round == 2:
            old = json.loads((dest / "cohort-summary.json").read_text())
            # Preserve the first publication too; only the aggregate view is updated.
            shutil.copyfile(dest / "cohort-summary.json", archive / f"{experiment}-prior-cohort-summary.json")
            previous = [r for r in old["trials"] if not r["stage"].startswith("unattempted")]
        else:
            previous = [prior] if experiment == "A" else []
        rows = previous + continuation["trials"]
        existing = {r["seed"] for r in rows}
        rows += [dict(seed=s, passed=False, stage="unattempted_continuation_stopped")
                 for s in range(5101, 5113) if s not in existing]
        rows.sort(key=lambda r: r["seed"])
        runner.save(dest / "cohort-summary.json", dict(planned=12,
            attempted=sum(not r["stage"].startswith("unattempted") for r in rows),
            completed=sum(r["stage"] == "complete" for r in rows),
            passed=sum(r["passed"] for r in rows), trials=rows,
            estimated_cost_usd=sum(r.get("estimated_cost_usd", 0) for r in rows)))


if __name__ == "__main__":
    main()
