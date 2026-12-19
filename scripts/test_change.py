"""Check change detection, timing controls and reconstruction of native evidence."""

from __future__ import annotations

import gzip
import json
import os
import unittest
from pathlib import Path
from tempfile import TemporaryDirectory

from change_policy import select, update
from embodied_p8 import Json
from run_change import folder, inspect_run, measure, suite, trial


class ChangeTests(unittest.TestCase):
    """Exercise the same public job before and after contradictory physical feedback."""

    def setUp(self) -> None:
        """Seed two measured effects without exposing a disturbance schedule."""
        self.memory = {"clock": 0, "effects": {}, "controls": ["x", "y"], "surprise": False}
        self.need = {"a": [0, 1], "b": [1, -1]}
        update(self.memory, self.sample("y", -1), "adaptive")
        update(self.memory, self.sample("x", 1), "adaptive")

    def sample(self, control: str, sign: int) -> Json:
        """Make a recoverable two-body pulse."""
        start = {"a": [0, 0, 0], "b": [0, 0, 0]}
        return {
            "action": {"kind": "pulse", "control": control},
            "before": start,
            "released": start,
            "held": {"a": [2 * sign, 0, 0], "b": [0, -2 * sign, 0]},
        }

    def test_age(self) -> None:
        """The same goal can justify reuse or inspection depending on evidence age."""
        for count in range(3):
            choice = select(self.memory, self.need, True, [], "adaptive")
            self.assertEqual(choice["reason"], "age" if count == 2 else "reuse")
            self.assertFalse(update(self.memory, self.sample("y", -1), "adaptive"))
        self.assertEqual(select(self.memory, self.need, False, [], "adaptive")["kind"], "pulse")
        self.assertEqual(select(self.memory, self.need, True, [], "cache")["kind"], "work")

    def test_invalidation(self) -> None:
        """A failed low-force job invalidates other bindings and prompts a targeted check."""
        self.assertTrue(update(self.memory, self.sample("x", -1), "adaptive"))
        self.assertNotIn("y", self.memory["effects"])
        search = select(self.memory, self.need, False, [], "adaptive")
        self.assertEqual((search["control"], search["reason"]), ("y", "unknown"))
        update(self.memory, self.sample("y", 1), "adaptive")
        self.assertEqual(select(self.memory, self.need, True, [], "adaptive")["reason"], "contradiction")
        self.assertEqual(select(self.memory, self.need, True, ["y"], "adaptive")["kind"], "work")

    def test_control_arms(self) -> None:
        """Cached predictions persist through a mismatch, while routine checks precede reuse."""
        self.assertTrue(update(self.memory, self.sample("x", -1), "cache"))
        self.assertEqual(select(self.memory, self.need, True, [], "cache")["control"], "x")
        self.assertEqual(select(self.memory, self.need, False, [], "always")["reason"], "routine")

    def test_bad_sample(self) -> None:
        """Missing and unrecovered pulses cannot update the evidence clock."""
        row = self.sample("x", 1)
        for bad in (row | {"held": row["before"]}, row | {"released": row["held"]}):
            with self.assertRaises(ValueError):
                update(self.memory, bad, "adaptive")
        self.assertEqual(self.memory["clock"], 2)

    @unittest.skipUnless(os.getenv("FORMA_TRANSFER_BINARY"), "needs native service")
    def test_late_change(self) -> None:
        """Indistinguishable recent histories produce identical decisions and different marks."""
        data = suite()
        layout = data["layouts"][0]
        streams = {s["name"]: s for s in data["streams"]}
        with TemporaryDirectory() as tmp:
            root = Path(tmp)
            histories = []
            for name, expected in (
                ("stable", "complete"),
                ("blind", "wrong_commit"),
                ("older-blind", "complete"),
            ):
                stream = streams[name]
                trial(
                    root,
                    Path(os.environ["FORMA_TRANSFER_BINARY"]).resolve(),
                    layout,
                    stream,
                    "adaptive",
                    None,
                )
                dest = folder(root, layout, stream, "adaptive")
                run = inspect_run(dest, layout, stream, "adaptive", False)
                row = measure(run, layout, stream, "adaptive")
                self.assertEqual(row["final"], expected)
                self.assertEqual(row["probes"] == 0, name != "older-blind")
                histories.append(run["history"])
            self.assertEqual(histories[0][:-1], histories[1][:-1])
            self.assertEqual(histories[0][-1]["action"], histories[1][-1]["action"])
            path = dest / "session.json.gz"
            with gzip.open(path, "rt") as src:
                session = json.load(src)
            session["history"][-1]["action"]["control"] = "other"
            with gzip.open(path, "wt") as dst:
                json.dump(session, dst)
            with self.assertRaises(ValueError):
                inspect_run(dest, layout, stream, "adaptive", False)


if __name__ == "__main__":
    unittest.main()
