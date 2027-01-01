"""Measure push and PR work for one head SHA from GitHub Actions or saved API data.

Job times include every attempt. Phase times are estimates by step name, so a
mixed step is charged once to its main purpose. These timings never decide
whether an acceptance case ran or passed.
"""

from __future__ import annotations

import argparse
import json
import re
import subprocess
from collections import Counter
from datetime import datetime
from graphlib import TopologicalSorter
from pathlib import Path
from typing import Any

Record = dict[str, Any]
FAILURES = {"failure", "timed_out", "startup_failure", "action_required"}


def pages(endpoint: str, key: str) -> list[Record]:
    """Fetch every result and reject truncated or shifting pagination."""
    rows: list[Record] = []
    total = None
    while total is None or len(rows) < total:
        page = len(rows) // 100 + 1
        url = f"{endpoint}&per_page=100&page={page}"
        data = json.loads(subprocess.check_output(["gh", "api", url]))
        if total is None:
            total = data["total_count"]
        chunk = data[key]
        if data["total_count"] != total or len(chunk) != min(100, total - len(rows)):
            raise ValueError(f"Incomplete {key} from {endpoint}. Retry after CI settles.")
        rows.extend(chunk)
    if len({row["id"] for row in rows}) != len(rows):
        raise ValueError(f"Duplicate {key} from {endpoint}. Retry after CI settles.")
    return rows


def collect(repo: str, sha: str) -> list[Record]:
    """Collect job and step metadata for all matching push and PR attempts."""
    base = f"repos/{repo}/actions/runs"
    runs = pages(f"{base}?head_sha={sha}", "workflow_runs")
    selected = [run for run in runs if run["event"] in ("push", "pull_request")]
    for run in selected:
        run["jobs"] = pages(f"{base}/{run['id']}/jobs?filter=all", "jobs")
    return selected


def seconds(start: str, end: str) -> int:
    """Calculate elapsed seconds between two GitHub UTC timestamps."""
    return int((datetime.fromisoformat(end.replace("Z", "+00:00"))
                - datetime.fromisoformat(start.replace("Z", "+00:00"))).total_seconds())


def phase(name: str) -> str:
    """Estimate activity from Actions display names, leaving setup and unknowns separate."""
    if name.startswith(("Run actions/upload-artifact@", "Upload ")):
        return "upload_s"
    if name.startswith(("Build ", "Bundle ", "Package ", "Link ", "Run cargo build",
                        "Run cargo install", "Run ./.github/actions/native-service")):
        return "build_s"
    if name.startswith(("Check out ", "Run actions/", "Run dtolnay/", "Run pip ",
                        "Run python -m pip", "Run python -m playwright", "Run ./.github/",
                        "Run chmod ", "Run ln ", "Run python -I -m zipfile")):
        return "other_s"
    if name.startswith(("Run ", "Verify ", "Test ", "Check ", "Audit ", "Compare ",
                        "Exercise ", "Reject ", "Replay ", "Reopen ", "Round-trip ",
                        "Inspect ", "Prove ", "Replan ", "Assemble ", "Feed ", "Fresh ",
                        "Register ", "Edit ", "Save ", "Export ", "Reconcile ", "Install, check")):
        return "test_s"
    return "other_s"


def longest_chain(jobs: list[Record], specs: dict[str, Record]) -> Record:
    """Maximize active runner time along needs edges, taking the slowest matrix leg.

    A partial rerun only incurs work for the jobs actually rerun in that attempt.
    """
    graph = {key: spec["needs"] for key, spec in specs.items()}
    paths: dict[str, tuple[int, list[str]]] = {}
    for key in TopologicalSorter(graph).static_order():
        previous = max((paths[p] for p in graph[key]), default=(0, []))
        name = specs[key]["name"]
        legs = [j for j in jobs if j["name"].split(" (", 1)[0] == name
                and j["conclusion"] != "skipped"]
        if legs:
            leg = max(legs, key=lambda j: j["runner_s"])
            paths[key] = previous[0] + leg["runner_s"], previous[1] + [leg["name"]]
        else:
            paths[key] = previous
    duration, names = max(paths.values(), default=(0, []))
    return {"runner_s": duration, "jobs": names}


def job_report(job: Record, warnings: list[str], failures: list[str]) -> Record:
    """Attribute each second of a completed job once, leaving unclassified time explicit."""
    row = {k: job[k] for k in ("id", "name", "conclusion", "run_attempt")}
    row.update(queue_s=0, runner_s=0, build_s=0, test_s=0, upload_s=0, other_s=0)
    row["nonpassing_steps"] = [
        {"name": step["name"], "conclusion": step["conclusion"]}
        for step in job.get("steps") or [] if step["conclusion"] != "success"
    ]
    if job["conclusion"] == "skipped":
        return row
    steps = job.get("steps") or []
    # An interrupted runner can still execute always() uploads. Preserve their
    # outcomes and runner cost, but distinguish them from failures before a stop.
    if job.get("completed_at") and job["conclusion"] in FAILURES:
        failures.append(job["completed_at"])
    for step in steps:
        if job["conclusion"] == "cancelled" and step["conclusion"] == "cancelled":
            break
        if step.get("completed_at") and step["conclusion"] in FAILURES:
            failures.append(step["completed_at"])
    if not job["started_at"] or not job["completed_at"]:
        warnings.append(f"{job['id']}: missing job interval, excluded from totals")
        return row
    row["queue_s"] = seconds(job["created_at"], job["started_at"])
    row["runner_s"] = seconds(job["started_at"], job["completed_at"])
    if not steps:
        warnings.append(f"{job['id']}: no step timings")
    for step in steps:
        if step["conclusion"] == "skipped":
            continue
        if not step["started_at"] or not step["completed_at"]:
            warnings.append(f"{job['id']}: incomplete timing for {step['name']}")
            continue
        row[phase(step["name"])] += seconds(step["started_at"], step["completed_at"])
    row["other_s"] = row["runner_s"] - row["build_s"] - row["test_s"] - row["upload_s"]
    if min(row["other_s"], row["runner_s"], row["queue_s"]) < 0:
        warnings.append(f"{job['id']}: inconsistent Actions timestamps")
    return row


def event_report(runs: list[Record], workflows: dict[str, Record]) -> Record:
    """Summarize one event, retaining every job, including failures and skips."""
    start = min(r["created_at"] for r in runs)
    warnings: list[str] = []
    failures: list[str] = []
    totals = Counter(dict.fromkeys(("queue_s", "runner_s", "build_s", "test_s",
                                    "upload_s", "other_s"), 0))
    results = []
    chains = []
    for run in runs:
        rid = run["id"]
        specs = workflows.get(run["path"], {}).get("jobs", {})
        names = {spec["name"] for spec in specs.values()}
        if not specs or len(names) != len(specs):
            warnings.append(f"{rid}: missing workflow or ambiguous job names in baseline")
        if run["status"] != "completed":
            warnings.append(f"{rid}: unfinished run")
        if run["conclusion"] in FAILURES:
            failures.append(run["updated_at"])
        jobs = []
        for job in run["jobs"]:
            if job["run_id"] != rid or job["head_sha"] != run["head_sha"]:
                raise ValueError(f"Job {job['id']} does not belong to run {rid}")
            if job["name"].split(" (", 1)[0] not in names:
                warnings.append(f"{rid}: unknown job {job['name']}")
            row = job_report(job, warnings, failures)
            jobs.append(row)
            totals.update({key: row[key] for key in totals})
        if len({j["id"] for j in jobs}) != len(jobs):
            raise ValueError(f"Duplicate jobs for run {rid}")
        for attempt in range(1, run["run_attempt"] + 1):
            group = [j for j in jobs if j["run_attempt"] == attempt]
            if not group:
                warnings.append(f"{rid}: no jobs for attempt {attempt}")
            chain = longest_chain(group, specs)
            chains.append({"run_id": rid, "attempt": attempt, "path": run["path"], **chain})
        results.append({**{k: run[k] for k in ("id", "path", "head_branch", "conclusion",
                                               "run_attempt")}, "jobs": jobs})
    complete = all(r["status"] == "completed" for r in runs)
    return {
        "elapsed_s": seconds(start, max(r["updated_at"] for r in runs)) if complete else None,
        "first_failure_s": seconds(start, min(failures)) if failures else None,
        "longest_chain": max(chains, key=lambda chain: chain["runner_s"], default=None),
        **totals, "warnings": warnings, "runs": results,
    }


def summarize(sha: str, runs: list[Record], baseline: Record) -> Record:
    """Report both event types separately and aggregate observed, unweighted job seconds."""
    if not runs or any(run["head_sha"] != sha for run in runs):
        raise ValueError("Expected push or PR runs for exactly the requested SHA")
    if len({run["id"] for run in runs}) != len(runs):
        raise ValueError("Duplicate workflow run IDs")
    events = {}
    for event in ("push", "pull_request"):
        selected = [run for run in runs if run["event"] == event]
        if selected:
            events[event] = event_report(selected, baseline["workflows"])
    if not events:
        raise ValueError("No push or PR runs found")
    return {
        "head_sha": sha, "events": events,
        "combined_runner_s": sum(report["runner_s"] for report in events.values()),
        "phase_method": "Step-name estimates. Mixed steps charged once. Other includes setup and gaps.",
    }


def main() -> None:
    """Read live or saved runs and emit one JSON timing report."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("sha", help="40-character PR head commit")
    parser.add_argument("--repo", default="Mapped-Assembly/FormaRust")
    parser.add_argument("--baseline", type=Path, default=Path(__file__).with_name("baseline.json"))
    parser.add_argument("--snapshot", type=Path, help="Read a saved array of runs with embedded jobs")
    parser.add_argument("--save-snapshot", type=Path, help="Save runs with jobs for offline analysis")
    args = parser.parse_args()
    if not re.fullmatch("[0-9a-f]{40}", args.sha):
        parser.error("a full lowercase commit SHA is required")
    runs = (json.loads(args.snapshot.read_text(encoding="utf-8")) if args.snapshot
            else collect(args.repo, args.sha))
    result = summarize(args.sha, runs, json.loads(args.baseline.read_text(encoding="utf-8")))
    if args.save_snapshot:
        args.save_snapshot.write_text(json.dumps(runs), encoding="utf-8")
    print(json.dumps(result, indent=2))


if __name__ == "__main__":
    main()
