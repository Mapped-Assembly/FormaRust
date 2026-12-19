"""Check bounded inventory planning without loading a language model."""

from __future__ import annotations

import json
import unittest
from unittest.mock import Mock, patch

from counterfactual import distance, plan, successor
from embodied_p8 import Json
from run_heldout import CELLS, NEW_CELLS, NEW_FREEZE, verify_policy
from servo_assembly import withdraw
from team_objectives import Coordinator
from team_production import catalog


def operation(name: str, source: str, target: str, tool: str | None = None) -> Json:
    """Create a public single-unit transition."""
    return {
        "id": name,
        "inputs": {source: 1},
        "outputs": {target: 1},
        "tools": {tool: 1} if tool else {},
        "machine": "m",
    }


class PlanningTests(unittest.TestCase):
    """Exercise competing tool uses, horizon limits and refusal to dispatch."""

    def setUp(self) -> None:
        """Offer a tempting irreversible action before the tool has been used."""
        self.order = {
            "stock": {"a": 1, "b": 1},
            "goal": {"x": 1, "y": 1},
            "machines": ["m"],
            "operations": [operation("retire", "a", "x"), operation("use", "b", "y", "a")],
        }
        self.model = Mock(return_value={"label": "A"})
        self.team = Coordinator(self.model, 8, [], 0)

    def test_tool(self) -> None:
        """Reject premature consumption and recalculate from verified stock."""
        first = plan(self.order, self.team)
        self.assertEqual(first["route"], ["use"])
        self.assertEqual(first["expected"], {"a": 1, "y": 1})
        self.assertEqual(
            first["counterfactuals"],
            [
                {"operation": "retire", "remaining": None},
                {"operation": "use", "remaining": 1, "survivors": 1},
            ],
        )
        second = plan(self.order | {"stock": first["expected"]}, self.team)
        self.assertEqual(second["route"], ["retire"])
        self.assertEqual(plan(self.order | {"stock": second["expected"]}, self.team), {"status": "complete"})
        self.assertEqual(self.model.call_count, 2)

    def test_limits(self) -> None:
        """Impossible orders and insufficient horizons need no inference."""
        self.team.limit = 1
        self.assertEqual(plan(self.order, self.team)["status"], "stranded")
        self.team.limit = 8
        self.assertEqual(plan(self.order | {"stock": {"a": 1}}, self.team)["status"], "stranded")
        self.model.assert_not_called()
        with self.assertRaisesRegex(ValueError, "single-unit"):
            plan(self.order | {"stock": {"a": 2}}, self.team)
        with patch("counterfactual.CAP", 1), self.assertRaisesRegex(ValueError, "search limit"):
            distance(frozenset("ab"), frozenset("xy"), self.order["operations"], 8)

    def test_cycle(self) -> None:
        """Do not count repeated states or overwrite an existing lot."""
        ops = [operation("forward", "a", "b"), operation("back", "b", "a")]
        self.assertIsNone(successor(frozenset("ab"), ops[0]))
        self.assertIsNone(distance(frozenset("a"), frozenset("c"), ops, 8))

    def test_freight(self) -> None:
        """Both catalog orders must retain the stop until the parked loads are verified."""
        cell = CELLS / "two"
        spec = json.loads((cell / "cell.json").read_text())
        event = json.loads((cell / "scenario.json").read_text())
        for seed in NEW_FREEZE["seeds"]:
            team = Coordinator(self.model, 8, [], 0)
            order, bindings = catalog(spec, seed)
            strokes = []
            for _ in range(team.limit):
                decision = plan(order, team)
                if decision["status"] == "complete":
                    break
                self.assertEqual(decision["status"], "proposed")
                strokes.append(bindings[decision["route"][0]]["axis"])
                order = order | {"stock": decision["expected"]}
                if len(strokes) == event["after"]:
                    order = withdraw(order, bindings, event["disable"])
            self.assertEqual(decision["status"], "complete")
            self.assertEqual(strokes[-1], "release")
            self.assertNotIn(event["disable"], strokes)

    def test_replan(self) -> None:
        """A new outage can invalidate every previously viable continuation."""
        self.order["operations"].append(operation("backup", "a", "x"))
        decision = plan(self.order, self.team)
        estimate = next(item for item in decision["counterfactuals"] if item["operation"] == "use")
        self.assertEqual(estimate["survivors"], 3)
        reduced = self.order | {"stock": decision["expected"], "machines": []}
        self.assertEqual(plan(reduced, self.team)["status"], "stranded")
        self.model.assert_called_once()

    def test_frozen(self) -> None:
        """Bind the extension and ensure omission controls stop before dispatch when impossible."""
        verify_policy(NEW_FREEZE)
        for name in json.loads((NEW_CELLS / "commitments.json").read_text()):
            cell = NEW_CELLS / name
            spec = json.loads((cell / "cell.json").read_text())
            event = json.loads((cell / "scenario.json").read_text())
            spec["units"].pop(event["omit"])
            order, _ = catalog(spec, 1)
            decision = plan(order, self.team)
            self.assertEqual(decision["status"], "stranded")
            self.assertTrue(decision["counterfactuals"])
        self.model.assert_not_called()


if __name__ == "__main__":
    unittest.main()
