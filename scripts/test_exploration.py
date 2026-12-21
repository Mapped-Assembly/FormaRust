"""Verify discovery from physical observations, including absent or ambiguous signals."""

from __future__ import annotations

import csv
import gzip
import json
import os
import unittest
from pathlib import Path
from tempfile import TemporaryDirectory

from embodied_p8 import Json
from exploration_policy import choose, effect
from run_exploration import (
    CELLS,
    ORDERS,
    Witness,
    cases,
    measurements,
    native,
    reconstruct,
    verify,
)
from team_objectives import Coordinator


class DiscoveryTests(unittest.TestCase):
    """Ensure control selection follows observations, independent of public aliases."""

    def setUp(self) -> None:
        """Present the same geometry and goal with different measured responses."""
        self.start = {"p": [0, 0, 0], "q": [10, 0, 0]}
        self.view = {
            "controls": {"c0": [-3, 0, 0], "c1": [-3, 0, 0]},
            "positions": self.start,
            "goals": [{"object": "p", "at": [12, 0, 0]}],
        }
        self.team = Coordinator(Witness(["A", "A"]), 2, [], 0)

    def pulse(self, key: str, held: Json) -> Json:
        """Construct an observed probe with the same pre/post positions."""
        return {
            "action": {"control": key, "kind": "probe"},
            "before": self.start,
            "held": held,
            "released": self.start,
        }

    def test_causal_choice(self) -> None:
        """Swap measured outputs alone. The selected work control must swap too."""
        right = self.start | {"p": [3, 0, 0]}
        wrong = self.start | {"q": [13, 0, 0]}
        for first, second, expected in [(right, wrong, "c0"), (wrong, right, "c1")]:
            history = [self.pulse("c0", first), self.pulse("c1", second)]
            action = choose(self.view, history, self.team)
            self.assertEqual(action["kind"], "work")
            self.assertEqual(action["control"], expected)
        self.assertEqual(self.team.calls, 0)

    def test_masked_feedback(self) -> None:
        """Even the nearest tool cannot be committed without measured motion."""
        history = []
        for key in self.view["controls"]:
            action = choose(self.view, history, self.team)
            self.assertEqual(action["kind"], "probe")
            self.assertEqual(action["control"], key)
            history.append(self.pulse(key, self.start))
        self.assertEqual(choose(self.view, history, self.team)["status"], "unresolved")

    def test_direction_and_travel(self) -> None:
        """A response in the wrong direction or a short work stroke cannot complete a goal."""
        pulse = self.pulse("c0", self.start | {"p": [-3, 0, 0]})
        self.assertEqual(choose(self.view, [pulse], self.team)["kind"], "probe")
        pulse["held"]["p"] = [3, 0, 0]
        work = choose(self.view, [pulse], self.team)
        self.assertEqual(
            choose(self.view, [pulse, pulse | {"action": work}], self.team)["status"], "mismatch"
        )

    def test_ambiguous_and_unsafe(self) -> None:
        """Reject nonfinite data and failed recovery, and abstain on coupled responses."""
        for held in [
            self.start | {"p": [0.3, 0, 0]},
            self.start | {"p": [2, 2, 0]},
            {"p": [1, 0, 0], "q": [11, 0, 0]},
        ]:
            self.assertIsNone(effect(self.start, held, self.start))
        with self.assertRaisesRegex(ValueError, "Unrecovered"):
            effect(self.start, self.start, self.start | {"p": [1, 0, 0]})
        with self.assertRaisesRegex(ValueError, "Invalid position"):
            effect(self.start, self.start | {"p": [float("nan"), 0, 0]}, self.start)

    def test_measurements(self) -> None:
        """Export independent probe order and work order, including empty control rows."""
        rows = [{"probes": "c0 c1", "work": "c1 c0 c1"}, {"probes": "c0 c1 c2", "work": ""}]
        self.assertEqual(list(csv.DictReader(measurements(rows).splitlines())), rows)

    def test_sealed_suite(self) -> None:
        """Allow all six control assignments plus one reversed control for every cell."""
        self.assertEqual(len(set(ORDERS)), 6)
        self.assertEqual(len(set(cases(verify()))), 21)

    @unittest.skipUnless(os.getenv("FORMA_TRANSFER_BINARY"), "needs native service")
    def test_native_evidence(self) -> None:
        """Reconstruct a real trace and reject tampering with its public projection."""
        cell = CELLS / next(iter(verify()))
        with TemporaryDirectory() as tmp:
            dest = Path(tmp)
            native(
                cell, dest, Path(os.environ["FORMA_TRANSFER_BINARY"]).resolve(), 5, False, Witness(["A", "A"])
            )
            with gzip.open(dest / "session.json.gz", "rt") as stream:
                session = json.load(stream)
            self.assertEqual(reconstruct(cell, dest, 5, False, session, True)["status"], "complete")
            self.assertEqual(set(session["view"]), {"positions", "controls", "goals"})
            session["history"][0]["held"] = {}
            with self.assertRaisesRegex(ValueError, "changed evidence"):
                reconstruct(cell, dest, 5, False, session, True)


if __name__ == "__main__":
    unittest.main()
