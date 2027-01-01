"""Prove the push match is narrow even for identical branches and repeated commits."""
from __future__ import annotations

import json
import os
import tempfile
import unittest
from pathlib import Path
from unittest.mock import Mock, patch

from overlap import main, match


class MatchTests(unittest.TestCase):
    """Model GitHub's event, shallow checkout and current read-only API state."""

    def setUp(self) -> None:
        """Create the exact same-repository, same-tree merge case."""
        repo = {"full_name": "org/repo", "default_branch": "main", "fork": False}
        pr = {"base": {"sha": "base", "ref": "dev", "repo": repo},
              "head": {"sha": "head", "ref": "fix/one", "repo": repo}}
        self.event = dict(number=7, repository=repo, pull_request=pr, action="synchronize")
        self.env = dict(GITHUB_EVENT_NAME="pull_request", GITHUB_RUN_ATTEMPT="1",
                        GITHUB_REPOSITORY="org/repo", GITHUB_RUN_ID="82",
                        GITHUB_REF="refs/pull/7/merge", GITHUB_SHA="merge")
        self.checkout = ["merge", "base", "head", "tree", "tree"]
        self.run = dict(id=82, head_sha="head", head_branch="fix/one", head_repository=repo,
                        path=".github/workflows/execution.yml", event="pull_request",
                        created_at="2026-12-31T22:00:10Z", workflow_id=42,
                        status="in_progress", run_attempt=1)
        self.push = dict(self.run, event="push", id=77, created_at="2026-12-31T22:00:00Z")
        self.live = dict(pr, state="open", merge_commit_sha="merge")

    def test_match(self) -> None:
        """All three workflows can supersede their own earlier push only."""
        for slug in ("ci", "execution", "openforma-adapter"):
            self.run["path"] = self.push["path"] = f".github/workflows/{slug}.yml"
            api = Mock(side_effect=[self.run, dict(total_count=1, workflow_runs=[self.push]), self.live])
            self.assertEqual(match(self.event, self.env, self.checkout, api), 77)
            self.assertIn("/workflows/42/runs?", api.call_args_list[1].args[0])

    def test_inputs(self) -> None:
        """Never share work on fork, changed base/tree, retry, tag or missing PR."""
        api = Mock(side_effect=AssertionError("unexpected API read"))
        for update in ({"GITHUB_EVENT_NAME": "push"}, {"GITHUB_RUN_ATTEMPT": "2"},
                       {"GITHUB_REF": "refs/tags/v1"}, {"GITHUB_SHA": "other"}):
            self.assertIsNone(match(self.event, dict(self.env, **update), self.checkout, api))
        for i in range(5):
            changed = self.checkout.copy()
            changed[i] = "other"
            self.assertIsNone(match(self.event, self.env, changed, api))
        for ref in ("main", "dev", "release/v1"):
            with patch.dict(self.event["pull_request"]["head"], ref=ref):
                self.assertIsNone(match(self.event, self.env, self.checkout, api))
        with patch.dict(self.event["pull_request"]["head"], repo={"full_name": "fork/repo"}):
            self.assertIsNone(match(self.event, self.env, self.checkout, api))

    def test_api(self) -> None:
        """Reject stale, ambiguous, foreign, completed and mismatched API records."""
        for update in (dict(head_branch="other"), dict(head_sha="other"), dict(run_attempt=2),
                       dict(event="pull_request"), dict(status="completed"), dict(workflow_id=43),
                       dict(created_at="2026-12-31T20:00:00Z"), dict(path="other.yml"),
                       dict(head_repository={"full_name": "foreign/repo"})):
            response = dict(total_count=1, workflow_runs=[dict(self.push, **update)])
            self.assertIsNone(match(self.event, self.env, self.checkout, Mock(side_effect=[self.run, response])))
        for count in (0, 2):
            response = dict(total_count=count, workflow_runs=[self.push] * count)
            self.assertIsNone(match(self.event, self.env, self.checkout, Mock(side_effect=[self.run, response])))
        for update in (dict(state="closed"), dict(merge_commit_sha=None), dict(base={"sha": "new"})):
            api = Mock(side_effect=[self.run, dict(total_count=1, workflow_runs=[self.push]),
                                    dict(self.live, **update)])
            self.assertIsNone(match(self.event, self.env, self.checkout, api))

    def test_unavailable(self) -> None:
        """An API failure must emit no matching run ID."""
        with tempfile.TemporaryDirectory() as tmp:
            event, output = Path(tmp) / "event", Path(tmp) / "output"
            event.write_text(json.dumps(self.event))
            with patch.dict(os.environ, GITHUB_EVENT_PATH=str(event), GITHUB_OUTPUT=str(output)), \
                    patch("overlap.checkout", side_effect=OSError("unavailable")):
                with patch("builtins.print"):
                    main()
            self.assertFalse(output.exists())
