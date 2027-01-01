"""Prove only a redundant push can yield to an active PR job."""
from __future__ import annotations

from contextlib import redirect_stdout
from io import StringIO
import json
import os
import tempfile
import unittest
from pathlib import Path
from unittest.mock import Mock, patch

from overlap import Record, main, match


class MatchTests(unittest.TestCase):
    """Model GitHub's push event, checkout and current read-only API state."""

    def setUp(self) -> None:
        """Create the exact same-repository, same-tree merge case."""
        self.enterContext(redirect_stdout(StringIO()))
        repo = dict(id=12, full_name="org/repo", default_branch="main", fork=False)
        self.event = dict(repository=repo, ref="refs/heads/fix/one", after="head", deleted=False)
        self.env = dict(GITHUB_EVENT_NAME="push", GITHUB_RUN_ATTEMPT="1", GITHUB_REF_PROTECTED="false",
                        GITHUB_REPOSITORY="org/repo", GITHUB_RUN_ID="77",
                        GITHUB_REF=self.event["ref"], GITHUB_SHA="head")
        self.checkout = ["head", "tree"]
        self.link = dict(number=7, base=dict(sha="base", ref="dev", repo={"id": 12}),
                         head=dict(sha="head", ref="fix/one", repo={"id": 12}))
        self.push = dict(id=77, head_sha="head", head_branch="fix/one", head_repository=repo,
                         path=".github/workflows/execution.yml", event="push",
                         created_at="2026-12-31T22:00:00Z", workflow_id=42,
                         status="in_progress", run_attempt=1)
        self.run = dict(self.push, event="pull_request", id=82, created_at="2026-12-31T22:00:10Z",
                        pull_requests=[self.link])
        self.runs = dict(total_count=1, workflow_runs=[self.run])
        self.live = dict(self.link, state="open", merge_commit_sha="merge")
        self.merge = dict(sha="merge", tree={"sha": "tree"}, parents=[{"sha": "base"}, {"sha": "head"}])
        self.dev = dict(object={"sha": "base"})
        self.job = dict(name="physics", status="in_progress", run_id=82, run_attempt=1, head_sha="head")
        self.jobs = dict(total_count=1, jobs=[self.job])

    def reader(self) -> Mock:
        """Serve replies in request order and reject unexpected extra calls."""
        return Mock(side_effect=[self.push, self.runs, self.live, self.merge, self.dev, self.jobs])

    def reject(self, record: Record, *changes: Record) -> None:
        """Each single metadata change must restore the independent push."""
        for update in changes:
            with self.subTest(update=update), patch.dict(record, update):
                self.assertIsNone(match(self.event, self.env, self.checkout, self.reader()))

    def test_match(self) -> None:
        """All three pushes can defer to their own active PR job only."""
        for slug, job in (("ci", "validate"), ("execution", "physics"), ("openforma-adapter", "authoring")):
            self.run["path"] = self.push["path"] = f".github/workflows/{slug}.yml"
            self.job["name"] = job
            api = self.reader()
            self.assertEqual(match(self.event, self.env, self.checkout, api), 82)
            self.assertEqual([c.args[0] for c in api.call_args_list], [
                "repos/org/repo/actions/runs/77",
                "repos/org/repo/actions/workflows/42/runs?event=pull_request&head_sha=head&status=in_progress&per_page=2",
                "repos/org/repo/pulls/7", "repos/org/repo/git/commits/merge",
                "repos/org/repo/git/ref/heads/dev", "repos/org/repo/actions/runs/82/jobs?per_page=100",
            ])

    def test_inputs(self) -> None:
        """Never coalesce a retry, tag, fork, protected ref or mismatched checkout."""
        self.reject(self.env, dict(GITHUB_EVENT_NAME="pull_request"), dict(GITHUB_RUN_ATTEMPT="2"),
                    dict(GITHUB_REF="refs/tags/v1"), dict(GITHUB_SHA="other"), dict(GITHUB_REF_PROTECTED="true"))
        self.reject(self.event, dict(after="old"), dict(deleted=True), dict(ref="refs/heads/other"))
        self.reject(self.event["repository"], dict(fork=True), dict(default_branch="fix/one"))
        for ref in ("main", "dev", "release/v1"):
            with patch.dict(self.env, GITHUB_REF=f"refs/heads/{ref}"), patch.dict(self.event, ref=self.env["GITHUB_REF"]):
                api = Mock(side_effect=AssertionError("unexpected API read"))
                self.assertIsNone(match(self.event, self.env, self.checkout, api))
        for checkout in (["other", "tree"], ["head", "other"]):
            self.assertIsNone(match(self.event, self.env, checkout, self.reader()))

    def test_runs(self) -> None:
        """Reject stale, ambiguous, foreign, completed and mismatched API records."""
        for run in (self.push, self.run):
            self.reject(run, dict(head_branch="other"), dict(head_sha="other"), dict(run_attempt=2),
                        dict(event="schedule"), dict(status="completed"), dict(workflow_id=43),
                        dict(path="other.yml"), dict(head_repository={"full_name": "foreign/repo"}))
        self.reject(self.push, dict(id=99))
        self.reject(self.run, dict(created_at="2026-12-31T21:59:59Z"), dict(created_at="2026-12-31T22:02:01Z"),
                    dict(pull_requests=[]), dict(pull_requests=[self.link, self.link]))
        self.reject(self.runs, dict(total_count=0, workflow_runs=[]), dict(total_count=2),
                    dict(workflow_runs=[self.run, self.run]))

    def test_candidate(self) -> None:
        """A stale live PR or either changed merge parent invalidates the proof."""
        self.reject(self.live, dict(state="closed"), dict(number=8), dict(merge_commit_sha=None))
        for pr in (self.live, self.link):
            for field in ("head", "base"):
                for change in (dict(repo={"id": 99}), dict(sha="other"), dict(ref="other")):
                    self.reject(pr, {field: dict(pr[field], **change)})
        self.reject(self.merge, dict(sha="other"), dict(tree={"sha": "other"}),
                    dict(parents=list(reversed(self.merge["parents"]))),
                    dict(parents=[{"sha": "base"}, {"sha": "other"}]),
                    dict(parents=[{"sha": "other"}, {"sha": "head"}]))
        self.reject(self.dev, dict(object={"sha": "new-base"}))

    @patch("overlap.time.sleep")
    def test_delayed_index(self, sleep: Mock) -> None:
        """A late match still requires every check, including job status and the live dev tip."""
        empty = dict(total_count=0, workflow_runs=[])
        self.push["pull_requests"] = [self.link]
        for after, tip, jobs, expected in (
            (self.runs, self.dev, self.jobs, 82),
            (self.runs, dict(object={"sha": "newer"}), self.jobs, None),
            (self.runs, self.dev, dict(total_count=1, jobs=[dict(self.job, status="queued")]), None),
            (empty, self.dev, self.jobs, None),
            (dict(total_count=2, workflow_runs=[self.run, self.run]), self.dev, self.jobs, None),
        ):
            api = Mock(side_effect=[self.push, empty, after, self.live, self.merge, tip, jobs])
            self.assertEqual(match(self.event, self.env, self.checkout, api), expected)
            sleep.assert_called_once_with(10)
            self.assertEqual(api.call_args_list[1], api.call_args_list[2])
            sleep.reset_mock()

    @patch("overlap.time.sleep")
    def test_no_wait(self, sleep: Mock) -> None:
        """Never wait on unlinked pushes, ambiguous results or direct API failures."""
        empty = dict(total_count=0, workflow_runs=[])
        for links in ([], [self.link, self.link], [dict(self.link, base={"ref": "main"})]):
            api = Mock(side_effect=[dict(self.push, pull_requests=links), empty])
            self.assertIsNone(match(self.event, self.env, self.checkout, api))
        self.push["pull_requests"] = [self.link]
        self.assertEqual(match(self.event, self.env, self.checkout, self.reader()), 82)
        self.reject(self.runs, dict(total_count=2), dict(workflow_runs=[]))
        with self.assertRaises(OSError):
            match(self.event, self.env, self.checkout, Mock(side_effect=[self.push, OSError()]))
        sleep.assert_not_called()

    def test_job(self) -> None:
        """The corresponding job must be running in this PR's first attempt."""
        self.reject(self.jobs, dict(total_count=0, jobs=[]), dict(total_count=2),
                    dict(total_count=2, jobs=[self.job, self.job]))
        self.reject(self.job, dict(status="completed", conclusion="skipped"), dict(status="queued"),
                    dict(name="offline-resume"), dict(run_attempt=2), dict(run_id=83), dict(head_sha="old"))

    def test_output(self) -> None:
        """Emit a run ID only on positive proof, including when the last read fails."""
        with tempfile.TemporaryDirectory() as tmp:
            event, output = Path(tmp) / "event", Path(tmp) / "output"
            event.write_text(json.dumps(self.event))
            with patch.dict(os.environ, self.env, GITHUB_EVENT_PATH=str(event), GITHUB_OUTPUT=str(output)), \
                    patch("overlap.checkout", return_value=self.checkout):
                reader = self.reader()
                with patch("overlap.subprocess.check_output", side_effect=lambda *a, **kw: json.dumps(reader())):
                    main()
                self.assertEqual(output.read_text(), "pr_run=82\n")
                output.unlink()
                replies = [json.dumps(x) for x in (self.push, self.runs, self.live, self.merge, self.dev)]
                with patch("overlap.subprocess.check_output", side_effect=[*replies, OSError("unavailable")]):
                    main()
                self.assertFalse(output.exists())
