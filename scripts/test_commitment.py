"""Test coupled evidence, stale control recovery and one-shot native trials."""

from __future__ import annotations

import gzip
import json
import os
import unittest
from pathlib import Path
from tempfile import TemporaryDirectory

from commit_policy import decide, motion
from embodied_p8 import Json
from run_commitment import cases, folder, pair, score
from run_heldout import Witness
from team_objectives import Coordinator


class CommitmentTests(unittest.TestCase):
    """Use identical visible geometry with different measured motion."""

    def setUp(self) -> None:
        """Create one coupled target and two anonymous controls."""
        self.start = {"a": [0, 0, 0], "b": [0, 0, 0]}
        self.view = {
            "positions": self.start,
            "targets": {"a": [10, 0, 0], "b": [0, -10, 0]},
            "controls": {"x": [1, 0, 0], "y": [1, 0, 0]},
        }
        self.team = Coordinator(Witness(["A"]), 2, [], 0)

    def trial(self, key: str, secondary: float) -> Json:
        """Return a probe that moves the primary part correctly."""
        return {
            "action": {"kind": "probe", "control": key},
            "before": self.start,
            "held": {"a": [2, 0, 0], "b": [0, secondary, 0]},
            "released": self.start,
        }

    def test_remap(self) -> None:
        """A failed confirmation must retire the earlier calibration."""
        rows = [self.trial("x", -2)]
        self.assertEqual(decide(self.view, rows, self.team, True)["kind"], "work")
        self.assertTrue(decide(self.view, rows, self.team)["armed"])
        rows.append(self.trial("x", 2))
        self.assertEqual(decide(self.view, rows, self.team)["control"], "y")
        rows.append(self.trial("y", -2))
        work = decide(self.view, rows, self.team)
        self.assertEqual((work["kind"], work["control"]), ("work", "y"))
        self.assertEqual(decide(self.view, [*rows, {"action": work}], self.team)["reason"], "spent")

    def test_coupling(self) -> None:
        """Neither absent nor opposing secondary motion satisfies the joint target."""
        for rows in (
            [self.trial("x", 0), self.trial("y", 2)],
            [self.trial("x", -2), self.trial("x", 0), self.trial("y", 2)],
        ):
            self.assertEqual(decide(self.view, rows, self.team)["reason"], "unresolved")

    def test_bad_evidence(self) -> None:
        """Reject partial, diagonal, nonfinite or irreversible probe motion."""
        for bad in [{}, {"a": [1, 1, 0], "b": [0, 0, 0]}, self.start | {"b": [0, 0, float("nan")]}]:
            with self.assertRaises(ValueError):
                motion(self.start, bad)
        row = self.trial("x", -2)
        with self.assertRaisesRegex(ValueError, "Unrecovered"):
            decide(self.view, [row | {"released": row["held"]}], self.team)

    def test_design(self) -> None:
        """Check balanced stable and shifted assignments and one conflict per cell."""
        suite = cases()
        self.assertEqual(len(suite), 21)
        for name in {c["cell"] for c in suite}:
            work = [c for c in suite if c["cell"] == name and not c["conflict"]]
            self.assertEqual(sorted(c["order"] for c in work), list(range(6)))
            self.assertEqual(sorted(c["shift"] for c in work), [0, 0, 1, 1, 2, 2])
            self.assertEqual(sum(c["conflict"] for c in suite if c["cell"] == name), 1)

    @unittest.skipUnless(os.getenv("FORMA_TRANSFER_BINARY"), "needs native service")
    def test_native(self) -> None:
        """Exercise retained marks and conflict abstention and reject altered receipts."""
        with TemporaryDirectory() as tmp:
            root = Path(tmp)
            for case in (cases()[1], cases()[-1]):
                pair(root, Path(os.environ["FORMA_TRANSFER_BINARY"]).resolve(), case, None)
                rows = score(root, case, False)
                if case["conflict"]:
                    self.assertTrue(all(r["status"] == "unresolved" and r["retained_mm"] < 0.5 for r in rows))
                else:
                    self.assertEqual([r["status"] for r in rows], ["complete", "wrong_commit"])
                    self.assertTrue(all(r["retained_mm"] > 4 for r in rows))
                path = folder(root, case, False) / "session.json.gz"
                with gzip.open(path, "rt") as stream:
                    run = json.load(stream)
                run["trace"]["timeline"][0]["result"]["feedback_valid"] = False
                with gzip.open(path, "wt") as stream:
                    json.dump(run, stream)
                with self.assertRaises(ValueError):
                    score(root, case, False)


if __name__ == "__main__":
    unittest.main()
