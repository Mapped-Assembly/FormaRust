"""Regression tests for CI timing and retry accounting."""

from __future__ import annotations

import json
import unittest
from unittest.mock import Mock, patch

import timings


def stamp(second: int) -> str:
    """Make a UTC timestamp within the first minute of the fixture."""
    return f"2026-12-31T00:00:{second:02}Z"


def interval(name: str, start: int, end: int, outcome: str = "success") -> timings.Record:
    """Create an Actions job or step interval."""
    return dict(name=name, started_at=stamp(start), completed_at=stamp(end), conclusion=outcome)


def job(name: str, start: int, end: int, attempt: int = 1) -> timings.Record:
    """Create a completed job with one second of queue delay."""
    return dict(interval(name, start, end), id=start, created_at=stamp(start - 1),
                run_id=1, head_sha="abc", run_attempt=attempt, steps=[interval("Set up job", start, start + 1)])


def run(*jobs: timings.Record) -> timings.Record:
    """Create a pull request run with a fixed time origin."""
    return dict(head_sha="abc", head_branch="feature", event="pull_request", path="ci.yml",
                status="completed", conclusion="success", created_at=stamp(0), updated_at=stamp(55),
                id=1, run_attempt=max(j["run_attempt"] for j in jobs), jobs=list(jobs))


BASE = {"workflows": {"ci.yml": {"jobs": {
    "build": {"name": "build", "needs": []},
    "test": {"name": "test", "needs": ["build"]},
    "audit": {"name": "audit", "needs": []},
}}}}


class TimingTests(unittest.TestCase):
    """Keep elapsed, parallel work and per-attempt critical paths distinct."""

    def test_parallel_matrix_and_push(self) -> None:
        """Sum concurrent jobs once, retaining only the slowest leg in the chain."""
        build = job("build", 1, 11)
        build["steps"] = [interval("Build browser", 2, 9), interval("Run actions/upload-artifact@v4", 9, 10)]
        linux = job("test (linux)", 12, 26)
        linux["steps"] = [interval("Run cargo test", 13, 26)]
        pr = run(build, linux, job("test (windows)", 13, 33), job("audit", 2, 29))
        push = run(job("build", 3, 8), dict(job("test", 9, 18), conclusion="skipped"))
        push.update(event="push", id=2)
        for item in push["jobs"]:
            item["run_id"] = 2
        data = timings.summarize("abc", [pr, push], BASE)
        result = data["events"]["pull_request"]
        self.assertEqual(data["combined_runner_s"], 76)
        self.assertEqual(result["elapsed_s"], 55)
        self.assertEqual(result["queue_s"], 4)
        self.assertEqual(result["longest_chain"]["runner_s"], 30)
        self.assertEqual(result["longest_chain"]["jobs"], ["build", "test (windows)"])
        self.assertEqual([result[k] for k in ("build_s", "test_s", "upload_s", "other_s")],
                         [7, 13, 1, 50])
        self.assertFalse(result["warnings"])
        self.assertIsNone(result["first_failure_s"])

    def test_partial_rerun(self) -> None:
        """A passing retry must preserve the first failing step and its runner cost."""
        failed = job("test", 11, 20)
        failed.update(conclusion="failure", steps=[interval("Verify kit", 12, 17, "failure")])
        pr = run(job("build", 1, 10), failed, job("test", 25, 35, 2))
        result = timings.event_report([pr], BASE["workflows"])
        self.assertEqual(result["first_failure_s"], 17)
        self.assertEqual(result["runner_s"], 28)
        self.assertEqual(result["longest_chain"]["runner_s"], 18)

    def test_cancelled_push_cleanup(self) -> None:
        """Keep cancelled-run diagnostics and costs without reporting a false failure."""
        build = job("build", 1, 12)
        upload = interval("Run actions/upload-artifact@v4", 10, 12, "failure")
        build.update(conclusion="cancelled", steps=[
            interval("Build service", 1, 10, "cancelled"), upload,
        ])
        push = dict(run(build), event="push", conclusion="cancelled")
        result = timings.event_report([push], BASE["workflows"])
        self.assertIsNone(result["first_failure_s"])
        self.assertEqual((result["runner_s"], result["upload_s"]), (11, 2))
        steps = result["runs"][0]["jobs"][0]["nonpassing_steps"]
        self.assertEqual([s["conclusion"] for s in steps], ["cancelled", "failure"])

        build["steps"].insert(0, interval("Verify inputs", 1, 2, "failure"))
        build["steps"][1]["started_at"] = stamp(2)
        self.assertEqual(timings.event_report([push], BASE["workflows"])["first_failure_s"], 2)
        build.update(conclusion="failure", steps=[upload])
        push["conclusion"] = "failure"
        self.assertEqual(timings.event_report([push], BASE["workflows"])["first_failure_s"], 12)

    def test_unknown_or_stale_data(self) -> None:
        """Flag changed job names and reject unrelated revisions."""
        pr = run(job("renamed", 3, 9))
        self.assertTrue(timings.event_report([pr], BASE["workflows"])["warnings"])
        with self.assertRaises(ValueError):
            timings.summarize("def", [pr], BASE)

    def test_unfinished_and_duplicate_runs(self) -> None:
        """Never present a running cohort as complete or double-count a duplicate."""
        pr = run(job("build", 2, 8))
        pr.update(status="in_progress", conclusion=None)
        pr["jobs"][0].update(completed_at=None, conclusion=None)
        data = timings.event_report([pr], BASE["workflows"])
        self.assertIsNone(data["elapsed_s"])
        self.assertTrue(data["warnings"])
        with self.assertRaises(ValueError):
            timings.summarize("abc", [pr, pr], BASE)

    @patch("timings.subprocess.check_output")
    def test_pagination(self, fetch: Mock) -> None:
        """Reject incomplete or overlapping pages."""
        first = json.dumps({"total_count": 101, "jobs": [{"id": i} for i in range(100)]})
        fetch.side_effect = [first, json.dumps({"total_count": 101, "jobs": [{"id": 100}]})]
        self.assertEqual(len(timings.pages("jobs?filter=all", "jobs")), 101)
        for bad in ([], [{"id": 1}]):
            fetch.side_effect = [first, json.dumps({"total_count": 101, "jobs": bad})]
            with self.assertRaises(ValueError):
                timings.pages("jobs?filter=all", "jobs")


if __name__ == "__main__":
    unittest.main()
