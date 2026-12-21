"""Regression tests for the distinction between evidence, infeasibility and limits."""

from __future__ import annotations

import json
import unittest
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest.mock import Mock, patch

from embodied_p8 import Json
from information_policy import classify
from production_event import due, public_inspection, reveal
from run_uncertainty import INFO, schedule, setup, verify, witnesses
from team_objectives import Coordinator
from team_production import catalog
from uncertain_policy import BUDGET


def job(name: str, source: str, target: str, tool: str | None = None) -> Json:
    """Represent a generic transition without physical bindings."""
    return {
        "id": name,
        "machine": "m",
        "inputs": {source: 1},
        "outputs": {target: 1},
        "tools": {tool: 1} if tool else {},
    }


class InspectionTests(unittest.TestCase):
    """Exercise one-shot observations and controls without a model download."""

    def setUp(self) -> None:
        """A useful inspection requires moving a latch. A competing move destroys it."""
        self.order = {
            "stock": {"latch": 1, "unrated": 1, "sensor": 1},
            "goal": {"done": 1},
            "machines": ["m"],
            "operations": [
                job("waste", "latch", "spent"),
                job("prep", "latch", "open"),
                job("probe", "sensor", "used", "open"),
                job("finish", "pass", "done"),
            ],
            "inspection": {"source": "unrated", "outcomes": ["pass", "reject"], "operations": ["probe"]},
        }
        self.model = Mock(return_value={"label": "A"})
        self.team = Coordinator(self.model, BUDGET, [], 0)

    def test_prerequisite(self) -> None:
        """Find an informative path without allowing premature consumption."""
        step = classify(self.order, self.team, 0)
        self.assertEqual(step["basis"], "missing_information")
        self.assertEqual(step["route"], ["prep"])
        self.assertEqual(step["steps_to_observe"], 2)
        self.assertEqual(step["reachable_outcomes"], 1)
        second = classify(self.order | {"stock": step["expected"]}, self.team, 1)
        self.assertEqual(second["route"], ["probe"])
        self.model.assert_not_called()

    def test_limits(self) -> None:
        """Lack of time or a search cap cannot certify impossibility."""
        self.assertEqual(classify(self.order, self.team, 6)["status"], "exhausted")
        with patch("information_policy.CAP", 1), self.assertRaisesRegex(ValueError, "limit"):
            classify(self.order, self.team, 0)
        reduced = self.order | {"stock": {"unrated": 1, "sensor": 1}}
        self.assertEqual(classify(reduced, self.team, 0)["status"], "impossible")
        self.model.assert_not_called()

    def test_known(self) -> None:
        """Require a known route, allowing slack but no unnecessary probe."""
        self.order["operations"].append(job("direct", "sensor", "done"))
        step = classify(self.order, self.team, 0)
        self.assertNotIn("probe", step["route"])
        last = classify(self.order, self.team, BUDGET - 1)
        self.assertEqual(last["route"], ["direct"])
        self.assertEqual(step["basis"], "known")

    def test_seals_and_observations(self) -> None:
        """Each hidden triplet has the same public prefix and two feasible readings."""
        seals = verify(True)
        self.assertEqual(len(set(schedule(seals, True))), 48)
        for name in seals:
            for start in range(0, 15, 3):
                prefixes = []
                possible = []
                for seed in range(start, start + 3):
                    with TemporaryDirectory() as tmp:
                        world = Path(tmp) / "world"
                        event = setup(INFO / name, world, seed, False)
                        spec = json.loads((world / "cell.json").read_text())
                    possible.append(True in witnesses(spec, event, seed))
                    order, bindings = catalog(spec, seed)
                    order.update(public_inspection(spec, bindings, seed))
                    team = Coordinator(self.model, BUDGET, [], 0)
                    prefix = []
                    for used in range(BUDGET):
                        step = classify(order, team, used)
                        self.assertEqual(step["basis"], "missing_information")
                        key = step["route"][0]
                        prefix.append((bindings[key]["axis"], step.get("inference", {}).get("prompt_sha256")))
                        order = order | {"stock": step["expected"]}
                        if due(order, event, key, used + 1):
                            with self.assertRaisesRegex(ValueError, "Undeclared"):
                                reveal(
                                    order,
                                    bindings,
                                    event
                                    | {"reclassify": {"from": spec["inspection"]["source"], "to": "unknown"}},
                                    seed,
                                    order["stock"].copy(),
                                )
                            updated = reveal(order, bindings, event, seed, order["stock"].copy())
                            self.assertFalse(due(updated, event, key, used + 2))
                            self.assertEqual(
                                classify(updated, team, used + 1)["status"] != "impossible", possible[-1]
                            )
                            break
                    else:
                        self.fail("No inspection")
                    prefixes.append(prefix)
                self.assertEqual(sum(possible), 2)
                self.assertEqual(prefixes, [prefixes[0]] * 3)

    def test_missing(self) -> None:
        """A visibly absent mandatory input prevents even the first inspection."""
        for name in verify(True):
            with TemporaryDirectory() as tmp:
                world = Path(tmp) / "world"
                event = setup(INFO / name, world, 0, True)
                spec = json.loads((world / "cell.json").read_text())
                order, bindings = catalog(spec, 0)
                order.update(public_inspection(spec, bindings, 0))
                self.assertNotIn(True, witnesses(spec, event, 0))
                self.assertEqual(classify(order, self.team, 0)["status"], "impossible")
        self.model.assert_not_called()


if __name__ == "__main__":
    unittest.main()
