"""Validate the P2 freeze and environment contract without model weights."""

from __future__ import annotations

import json
import unittest
from copy import deepcopy
from pathlib import Path
from unittest.mock import patch

from run_heldout import CELLS, FREEZE, NEW_CELLS, fingerprint, paths, verify_policy
from servo_assembly import withdraw
from team_production import catalog


class ChallengeTests(unittest.TestCase):
    """Check sealing, alternate orders and the scope of the outage."""

    def test_freeze(self) -> None:
        """A changed policy must prevent evaluation."""
        verify_policy()
        with (
            patch.dict(FREEZE["policy"], {next(iter(FREEZE["policy"])): "invalid"}),
            self.assertRaisesRegex(ValueError, "Frozen file"),
        ):
            verify_policy()

    def test_seals(self) -> None:
        """Every committed case has a reachable failure and a reachable goal."""
        for cells in (CELLS, NEW_CELLS):
            self.check_suite(cells)

    def check_suite(self, cells: Path) -> None:
        """Verify each world against the committed experiment."""
        seals = json.loads((cells / "commitments.json").read_text())
        self.assertEqual(len(seals), 3)
        for name, expected in seals.items():
            cell = cells / name
            self.assertEqual(fingerprint(cell), expected)
            spec = json.loads((cell / "cell.json").read_text())
            event = json.loads((cell / "scenario.json").read_text())
            for seed in FREEZE["seeds"]:
                routes = paths(spec, event, seed)
                self.assertEqual(set(routes), {False, True})
                self.assertGreater(len(routes[True]), event["after"])
                self.assertNotEqual(routes[False][0 : len(routes[True])], routes[True])
                reduced = deepcopy(spec)
                reduced["units"].pop(event["omit"])
                self.assertNotIn(True, paths(reduced, event, seed))

    def test_outage(self) -> None:
        """A withdrawal must change only the menu, once."""
        name = next(iter(json.loads((CELLS / "commitments.json").read_text())))
        cell = CELLS / name
        spec = json.loads((cell / "cell.json").read_text())
        axis = json.loads((cell / "scenario.json").read_text())["disable"]
        order, bindings = catalog(spec, 0)
        initial = deepcopy(order)
        reduced = withdraw(order, bindings, axis)
        self.assertEqual(order, initial)
        self.assertEqual(reduced["stock"], order["stock"])
        self.assertEqual(len(reduced["operations"]), len(order["operations"]) - 1)
        self.assertNotIn(axis, [bindings[op["id"]]["axis"] for op in reduced["operations"]])
        with self.assertRaises(ValueError):
            withdraw(reduced, bindings, axis)


if __name__ == "__main__":
    unittest.main()
