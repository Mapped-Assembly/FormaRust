"""Exercise opaque production decisions outside the construction fixture."""

from __future__ import annotations

from copy import deepcopy
from unittest import TestCase, main
from unittest.mock import Mock

from embodied_p8 import Json
from team_llm import Recorded
from team_objectives import Coordinator, strategy_for
from team_production import catalog, ready, reconstruct, select, verify_lots


def world() -> Json:
    """Two machines prepare parts for a final operation using a reusable tool."""

    def operation(axis: str, inputs: list[str], output: str, x: int) -> Json:
        """Declare one independent work region with its own drive."""
        return {
            "axis": axis,
            "machine": "private-" + axis,
            "inputs": dict.fromkeys(inputs, 1),
            "outputs": {output: 1},
            "tools": {"gauge": 1},
            "carrier": {
                "axes": [axis],
                "bounds_mm": [x, 0, x + 10, 10],
                "half_mm": [1, 1],
                "clearance_mm": 1,
            },
        }

    return {
        "goal": {"joined": 1},
        "units": {"left": "x", "right": "y", "gauge": "z", "unused": "u"},
        "capabilities": [
            operation("join", ["flat", "round"], "joined", 0),
            operation("cut", ["left"], "flat", 40),
            operation("drill", ["right"], "round", 80),
            operation("idle", ["unused"], "extra", 120),
        ],
    }


def answer(letter: str) -> Json:
    """Return a bounded provider response."""
    return {
        "label": letter,
        "provider": "fireworks",
        "model": "test",
        "completion_tokens": 1,
        "prompt_tokens": 10,
    }


class ProductionTests(TestCase):
    """Verify dependency discovery, assignment, independent roles and replay."""

    def test_order(self) -> None:
        """The model can choose either order or a joint approach across catalog permutations."""
        for seed in (0, 1):
            order, bindings = catalog(world(), seed)
            self.assertEqual({bindings[k]["axis"] for k in ready(order)}, {"cut", "drill"})
            for letter in "ABCD":
                model = Mock(return_value=answer(letter))
                leader = Coordinator(model, 1, [], 0)
                first = select(order, bindings, leader, None)
                route = first["route"]
                self.assertEqual(route[0], ready(order)[int(letter in "BD")])
                self.assertEqual(len(route), 2 if letter in "AB" else 1)
                text = model.call_args.args[0]
                for name in ["private-", "joined", "gauge", "drill", "join", "cut"]:
                    self.assertNotIn(name, text)
                self.assertIn("requires", text)
                if len(route) == 2:
                    second = select(order | {"stock": first["expected"]}, bindings, leader, route[1])
                    self.assertEqual(second["route"], route[1:])
                    model.assert_called_once()

    def test_unavailable(self) -> None:
        """Never fabricate a missing tool, accept an invalid label or stage an unavailable operation."""
        order, bindings = catalog(world(), 0)
        model = Mock(return_value=answer("Z"))
        leader = Coordinator(model, 1, [], 0)
        with self.assertRaisesRegex(ValueError, "No ready"):
            select(order, bindings, leader, order["operations"][0]["id"])
        with self.assertRaisesRegex(ValueError, "No ready"):
            select(order | {"stock": {}}, bindings, leader, None)
        model.assert_not_called()
        with self.assertRaisesRegex(ValueError, "Invalid model"):
            select(order, bindings, leader, None)

    def test_roles(self) -> None:
        """Keep production and interference objectives separate for arbitrary team names."""
        for key, prefix in [("one", "Prevent"), ("two", "Complete")]:
            model = Mock(return_value=answer("A"))
            team = strategy_for({"id": key, "goal_x_mm": 15}, model, 1, {key: []}, True, "two")
            self.assertIsInstance(team, Coordinator)
            team.discover({"visible": {}, "roster": ["a0"], "credits": 1})
            self.assertTrue(model.call_args.args[0].startswith(prefix))
            order, bindings = catalog(world(), 0)
            with self.assertRaisesRegex(ValueError, "budget"):
                select(order, bindings, team, None)

    def test_audit(self) -> None:
        """Replay a full run, rejecting altered inventory and mismatched native actions."""
        spec = world()
        order, bindings = catalog(spec, 0)
        leader = Coordinator(Mock(return_value=answer("A")), 2, [], 0)
        session = {"production_seed": 0, "decisions": [], "trace": {"timeline": []}}
        staged = None
        for index in range(4):
            decision = select(order, bindings, leader, staged) | {"history_index": index}
            session["decisions"].append({"request": order, "decision": decision})
            if decision["status"] == "complete":
                break
            route = decision["route"]
            staged = route[1] if len(route) > 1 else None
            order = order | {"stock": decision["expected"]}
            for suffix in ("-during", "-after"):
                action = {"action_id": bindings[route[0]]["axis"] + suffix}
                session["trace"]["timeline"].append({"tool": "dispatch", "command": {"action": action}})

        def replay(data: Json) -> list[int]:
            """Use recorded responses with an independent coordinator."""
            recorded = Recorded({})
            return list(reconstruct(data, spec, Coordinator(recorded, 2, [], 0), recorded))

        self.assertEqual(replay(session), [0, 1, 2, 3])
        final = next(iter(order["goal"]))
        tool = next(iter(order["operations"][0]["tools"]))
        report = {"production": session["decisions"], "lots": {final: ["x", "y"], tool: ["z"]}}
        unused = next(k for k in order["stock"] if k not in report["lots"])
        report["lots"][unused] = ["u"]
        verify_lots(report, spec, 0)
        report["lots"][final].append("z")
        with self.assertRaisesRegex(ValueError, "lot mismatch"):
            verify_lots(report, spec, 0)
        changed = deepcopy(session)
        changed["decisions"][1]["request"]["stock"] = {}
        with self.assertRaisesRegex(ValueError, "inventory"):
            replay(changed)
        session["trace"]["timeline"].reverse()
        with self.assertRaisesRegex(ValueError, "strokes"):
            replay(session)


if __name__ == "__main__":
    main()
