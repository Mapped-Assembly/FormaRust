"""Exercise the checked-in release selector and its per-host evidence contract."""
from __future__ import annotations

import json
import os
import subprocess
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import inventory
import receipts


class PhysicsTests(unittest.TestCase):
    """Exercise ordinary, selected and missing evidence on real Git diffs."""

    def setUp(self) -> None:
        """Start with the ordinary trajectory results for both hosts."""
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.marker = self.root / "replay-selection"
        for host in ("native", "wasm"):
            self.write_rows(self.root / "trajectory" / host, "trajectory", host)

    def write_rows(self, folder: Path, suite: str, host: str) -> None:
        """Produce a synthetic summary with every expected case exactly once."""
        folder.mkdir(parents=True, exist_ok=True)
        rows = [dict(id=key, passed=True, host=host) for key in receipts.EXPECTED[suite]]
        (folder / "summary.json").write_text(json.dumps(rows))

    def test_blend_inputs(self) -> None:
        """Changes that reorder network picks must trigger both blend suites."""
        for name in ("blend-acceptance", "blend-session"):
            workflow = inventory.read(inventory.ROOT / f".github/workflows/{name}.yml")
            paths = workflow["on"]["pull_request"]["paths"]
            for path in ("kernel.rs", "kernel/**", "profiles.rs"):
                self.assertIn(f"crates/forma-core/src/workbench/{path}", paths)

    def test_decisions(self) -> None:
        """Run the exact workflow shell through the decision, with no simulation."""
        workflow = inventory.read(inventory.ROOT / ".github/workflows/execution.yml")
        steps = workflow["jobs"]["physics"]["steps"]
        replay = next(s["run"] for s in steps if "git diff --quiet" in s.get("run", ""))
        selector = replay[:replay.index("git sparse-checkout add")]
        env = dict(os.environ, RUNNER_TEMP=str(self.root))
        for key in ("GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE"):
            env.pop(key, None)
        subprocess.run(["git", "init", "-q"], cwd=self.root, env=env, check=True)
        commit = ["git", "-c", "user.name=CI", "-c", "user.email=test@example.invalid",
                  "commit", "--quiet", "--allow-empty", "-m", "fixture"]
        subprocess.run(commit, cwd=self.root, env=env, check=True)
        for path in ("docs/ordinary.md", "bindings/browser/index.js", "fixtures/grasp-gantry/model.xml",
                     "crates/forma-core/src/execution/scheduler.rs", ".github/workflows/execution.yml",
                     "crates/forma-wasm/src/lib.rs", "evidence/embodied-p5.3/input-blobs/sample"):
            changed = self.root / path
            changed.parent.mkdir(parents=True, exist_ok=True)
            changed.touch()
            subprocess.run(["git", "add", "-f", path], cwd=self.root, env=env, check=True)
            subprocess.run(commit, cwd=self.root, env=env, check=True)
            self.marker.unlink(missing_ok=True)
            subprocess.run(["bash", "-ec", selector], cwd=self.root, env=env, check=True)
            self.assertEqual(self.marker.read_text().strip(),
                             "not-selected" if path.startswith("docs/") else "selected", path)

    def test_failed_replay_keeps_evidence(self) -> None:
        """A missing release host must fail the job and still leave a diagnostic."""
        self.marker.write_text("selected")
        self.write_rows(self.root / "release-native", "release", "native")
        output = self.root / "target" / "execution-coverage.json"
        with patch.dict(os.environ, GITHUB_EVENT_NAME="pull_request", GITHUB_SHA="candidate",
                        GITHUB_RUN_ID="77", GITHUB_RUN_ATTEMPT="2",
                        GITHUB_STEP_SUMMARY=str(self.root / "summary.md")):
            with self.assertRaises(FileNotFoundError):
                receipts.publish(self.root, self.marker, output)
            failed = json.loads(output.read_bytes())
            self.assertIs(failed["verified"], False)
            self.assertIn("release-wasm", failed["error"])
            self.assertEqual(failed["revision"], "candidate")
            self.write_rows(self.root / "release-wasm", "release", "wasm")
            receipts.publish(self.root, self.marker, output)
            passed = json.loads(output.read_bytes())
            self.assertIs(passed["verified"], True)
            self.assertEqual(passed["selection"], "selected")

    def test_missing_or_duplicate(self) -> None:
        """Require both host summaries even when a shell step was reported green."""
        self.assertEqual(len(receipts.EXPECTED["trajectory"]), 13)
        self.assertEqual(len(receipts.EXPECTED["release"]), 21)
        self.assertEqual(receipts.collect(self.root, self.marker, "push")["release"], {})
        with self.assertRaises(FileNotFoundError):
            receipts.collect(self.root, self.marker, "pull_request")
        self.marker.write_text("not-selected")
        self.assertEqual(receipts.collect(self.root, self.marker, "pull_request")["release"], {})
        self.marker.write_text("selected")
        for host in ("native", "wasm"):
            with self.assertRaises(FileNotFoundError):
                receipts.collect(self.root, self.marker, "pull_request")
            self.write_rows(self.root / f"release-{host}", "release", host)
        self.assertEqual(len(receipts.collect(self.root, self.marker, "pull_request")["release"]), 2)
        summary = self.root / "release-wasm/summary.json"
        rows = json.loads(summary.read_bytes())
        for update in (dict(id=rows[1]["id"]), dict(host="native"), dict(passed=False)):
            summary.write_text(json.dumps([dict(rows[0], **update), *rows[1:]]))
            with self.assertRaises(ValueError):
                receipts.collect(self.root, self.marker, "pull_request")
