"""Exercise the memory boundary and the native cross-machine handoff."""

from __future__ import annotations

import json
import os
import unittest
from pathlib import Path
from tempfile import TemporaryDirectory

from probe_memory import learn, propose, validate_store
from run_e2e import run
from run_heldout import Witness
from team_objectives import Coordinator


class TransferTests(unittest.TestCase):
    """Check that only a confirmed distance rank can cross a machine boundary."""

    def setUp(self) -> None:
        """Supply a prompt with two anonymous tools and a single part."""
        self.prompt = {
            "controls": {"a": [-10, 0, 0], "b": [-2, 0, 0]},
            "positions": {"p": [0, 0, 0]},
            "goal": {"object": "p", "at": [1, 0, 0]},
        }
        self.team = Coordinator(Witness(["A", "A"]), 2, [], 0)

    def test_rank_follows_geometry(self) -> None:
        """Moving tools changes the warm choice without changing memory."""
        store = {"version": 1, "counts": [2]}
        self.assertEqual(propose(self.prompt, [], self.team, store)["control"], "b")
        self.prompt["controls"]["a"] = [-1, 0, 0]
        self.assertEqual(propose(self.prompt, [], self.team, store)["control"], "a")
        self.assertEqual(self.team.calls, 0)

    def test_fallback(self) -> None:
        """No prior, tied evidence or a failed first guess returns to discovery."""
        for counts, tested in [([], []), ([1, 1], []), ([2], ["b"])]:
            answer = propose(self.prompt, tested, self.team, {"version": 1, "counts": counts})
            self.assertEqual(answer["source"], "discovery")
            self.assertNotIn(answer["control"], tested)

    def test_verified_only(self) -> None:
        """A failed work stream must leave its input unchanged."""
        store = {"version": 1, "counts": []}
        session = {
            "outcomes": ["hit", "complete"],
            "history": [{"action": {"rank": 1, "control": "x"}, "confirmed": True}],
        }
        self.assertEqual(learn(store, session), {"version": 1, "counts": [0, 1]})
        self.assertEqual(store["counts"], [])
        self.assertEqual(learn(store, session | {"outcomes": ["miss", "complete"]}), store)
        with self.assertRaises(ValueError):
            learn(store, session | {"history": []})

    def test_schema(self) -> None:
        """Reject accidental episode data and incompatible persisted versions."""
        store = {"version": 1, "counts": [1]}
        for extra in ({"version": 2}, {"counts": [-1]}, {"counts": [True]}, {"control": "x"}):
            with self.assertRaises(ValueError):
                validate_store(store | extra)

    @unittest.skipUnless(os.getenv("FORMA_TRANSFER_BINARY"), "needs native service")
    def test_pipeline(self) -> None:
        """Repeat all rotations with fixed replies and reject a changed handoff."""
        binary = Path(os.environ["FORMA_TRANSFER_BINARY"]).resolve()
        with TemporaryDirectory() as tmp:
            root = Path(tmp) / "runs"
            rows = run(root, binary, None)
            self.assertEqual(rows, run(root, binary, None, audit=True))
            self.assertEqual(len(rows), 9)
            self.assertTrue(all(r["prior"] == r["step"] and not r["failures"] for r in rows))
            for step in range(3):
                self.assertEqual(len({r["cell"] for r in rows if r["step"] == step}), 3)
            path = next(root.glob("*-step0/memory.json"))
            path.write_text(json.dumps({"version": 1, "counts": [999]}))
            with self.assertRaisesRegex(ValueError, "Memory differs"):
                run(root, binary, None, audit=True)


if __name__ == "__main__":
    unittest.main()
