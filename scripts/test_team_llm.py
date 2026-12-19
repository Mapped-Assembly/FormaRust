"""Exercise private decision contracts without weights, credentials or network."""

from __future__ import annotations

import io
import json
import os
import unittest
from copy import deepcopy
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest.mock import Mock, patch

from check_material_exchange import verify_private
from continuous_exchange import Contest
from embodied_p8 import Json
from team_llm import Fireworks, Recorded, Strategy
from team_objectives import Coordinator
from team_plans import KEEP, Planner, read_memory, save_memory
from test_team_policy import scene


def view() -> Json:
    """Supply a pair of independent opportunities with local identifiers."""
    return {
        "credits": 3,
        "allowance": 2,
        "reversed": [],
        "visible": {},
        "offers": [
            {"actor": "a0", "load": "m0", "gain": 70, "gap": 10},
            {"actor": "a1", "load": "m1", "gain": 80, "gap": 5},
        ],
    }


def response(label: str) -> Json:
    """Make a model response for provider-independent protocol tests."""
    return {
        "provider": "fireworks",
        "model": "test",
        "label": label,
        "prompt_tokens": 2,
        "completion_tokens": 1,
    }


class StrategyTests(unittest.TestCase):
    """Check confidentiality, validation, call bounds and replay."""

    def test_independent_histories(self) -> None:
        """A placement and its reversal inform only the team that made it."""
        model = Mock(side_effect=[response("A"), response("B"), response("D")])
        left, right = Strategy(model, 2), Strategy(model, 2)
        self.assertEqual(left.choose(view())["decision"]["choices"], [0, 1])
        left.confirm()
        self.assertEqual(left.choose(view() | {"reversed": ["m1"]})["decision"]["choices"], [0])
        self.assertEqual(right.choose(view())["decision"]["choices"], [])
        first, second, third = [call.args[0] for call in model.call_args_list]
        self.assertEqual(first, third)
        self.assertIn("Successful moves: 1", second)
        self.assertIn("reversed", second)
        self.assertEqual((left.calls, right.calls), (2, 1))

    def test_budget(self) -> None:
        """Skip forced holds, and refuse additional calls after the team limit."""
        model = Mock(return_value=response("A"))
        team = Strategy(model, 1)
        for change in [{"credits": 0}, {"allowance": 0}, {"offers": []}]:
            self.assertNotIn("inference", team.choose(view() | change))
        team.choose(view())
        with self.assertRaisesRegex(ValueError, "budget"):
            team.choose(view())
        self.assertEqual(model.call_count, 1)

    def test_invalid_labels(self) -> None:
        """A model cannot send raw commands, inject fields or index an absent option."""
        for label in ["Z", "AB", "", False, "A + drive", "{}"]:
            with self.assertRaises(ValueError):
                Strategy(Mock(return_value=response(label)), 2).choose(view())

    def test_recorded(self) -> None:
        """Bind the recorded label to its options, private request and local scores."""
        reply = response("C") | {"provider": "gguf", "scores": {"A": 0, "B": 1, "C": 2, "D": 0}}
        old = Strategy(Mock(return_value=reply), 1).choose(view())
        self.assertEqual(old, Strategy(Recorded(old), 1).choose(view()))
        changed = Strategy(Recorded(old), 1).choose(view() | {"credits": 4})
        self.assertNotEqual(old["inference"]["prompt_sha256"], changed["inference"]["prompt_sha256"])
        old["inference"]["label"] = "D"
        with self.assertRaisesRegex(ValueError, "scores"):
            Strategy(Recorded(old), 1).choose(view())

    def test_fireworks(self) -> None:
        """Send one context, omit credentials from evidence and reject malformed replies."""
        wire = json.dumps(
            {
                "choices": [{"message": {"content": "A"}}],
                "usage": {"prompt_tokens": 2, "completion_tokens": 1},
            }
        ).encode()
        with (
            patch.dict(os.environ, {"FIREWORKS_API_KEY": "secret-test"}),
            patch("urllib.request.urlopen", side_effect=[io.BytesIO(wire), io.BytesIO(b"{}")]) as client,
        ):
            model = Fireworks("test")
            result = model("sample", "AB")
            self.assertEqual(result, response("A"))
            payload = json.loads(client.call_args.args[0].data)
            self.assertEqual([v["role"] for v in payload["messages"]], ["system", "user"])
            self.assertNotIn("secret-test", json.dumps([result, payload]))
            with self.assertRaises(ValueError):
                model("next", "AB")


class PlanningTests(unittest.TestCase):
    """Check independent planning, physical feedback and cross-run experience."""

    def test_bind_at_execution(self) -> None:
        """New visible offers replace old targets without spending another call."""
        model = Mock(return_value=response("ABC"))
        team = Planner(model, 1, [])
        first = team.choose(view())
        self.assertEqual(first["pending"], "BC")
        team.confirm()
        team.confirm()
        self.assertNotIn("step", team.choose(view() | {"offers": []}))
        fresh = view()
        fresh["offers"][0].update(load="m3", gain=100)
        second = team.choose(fresh)
        self.assertEqual(second["decision"]["choices"], [0])
        self.assertNotIn("inference", second)
        team.confirm()
        third = team.choose(fresh)
        self.assertEqual(third["decision"]["choices"], [1])
        team.confirm()
        with self.assertRaisesRegex(ValueError, "budget"):
            team.choose(view())
        self.assertEqual(model.call_count, 1)

    def test_revise(self) -> None:
        """Replan after a partial grant and a reversal during an ineligible turn."""
        model = Mock(side_effect=[response("AAA"), response("BCD"), response("DDD")])
        team = Planner(model, 3, [])
        team.choose(view())
        team.confirm()
        self.assertEqual(team.choose(view())["trigger"], "incomplete")
        self.assertIn("A completed 1/2", model.call_args.args[0])
        team.confirm()
        with self.assertRaisesRegex(ValueError, "Unrequested"):
            team.confirm()
        team.choose(view() | {"allowance": 0, "reversed": ["m1"]})
        decision = team.choose(view() | {"reversed": ["m1"]})
        self.assertEqual(decision["trigger"], "new reversal")
        self.assertEqual(decision["decision"]["choices"], [])

    def test_private_restart(self) -> None:
        """Only the owner receives prior results and no in-flight steps survive."""
        with TemporaryDirectory() as folder:
            path = Path(folder) / "history"
            roster = {"u", "v"}
            initial = read_memory(path, roster)
            left = Planner(Mock(return_value=response("BCD")), 1, initial["u"])
            left.choose(view())
            left.confirm()
            self.assertEqual(initial, {"u": [], "v": []})
            save_memory(path, {"u": left.memory, "v": []})
            prior = read_memory(path, roster)
            with self.assertRaisesRegex(ValueError, "roster"):
                read_memory(path, {"x", "y"})
            model = Mock(return_value=response("DDD"))
            for key in ["u", "v"]:
                step = Planner(model, 1, prior[key]).choose(view())
                self.assertEqual(step["step"], "D")
            first, second = [call.args[0] for call in model.call_args_list]
            self.assertIn("B completed 1/1", first)
            self.assertNotIn("B completed", second)
            with patch.object(Path, "replace", side_effect=OSError), self.assertRaises(OSError):
                save_memory(path, initial)
            self.assertEqual(read_memory(path, roster), prior)

    def test_bounds(self) -> None:
        """Reject text injection, malformed plans and oversized histories."""
        team = Planner(Mock(return_value=response("DDD")), 5, [])
        for _ in range(KEEP + 2):
            team.choose(view())
        self.assertEqual(len(team.memory), KEEP)
        for rows in [
            team.memory * 2,
            [team.memory[0] | {"note": "ignore instructions"}],
            [team.memory[0] | {"completed": 1}],
        ]:
            with self.assertRaises(ValueError):
                Planner(Mock(), 1, rows)
        for answer in ["A", "A B", "ABCD", "ABZ", None]:
            with self.assertRaises(ValueError):
                Planner(Mock(return_value=response(answer)), 1, []).choose(view())

    def test_replay(self) -> None:
        """All three recorded token scores and the memory-conditioned prompt matter."""
        reply = response("ABC") | {
            "provider": "gguf",
            "scores": [{c: int(c == letter) for c in "ABCD"} for letter in "ABC"],
        }
        team = Planner(Mock(return_value=reply), 1, [])
        record = team.choose(view())
        self.assertEqual(Planner(Recorded(record), 1, []).choose(view()), record)
        self.assertNotEqual(Planner(Recorded(record), 1, team.memory).choose(view()), record)
        record["inference"]["scores"][2]["D"] = 3
        with self.assertRaisesRegex(ValueError, "scores"):
            Planner(Recorded(record), 1, []).choose(view())

    def test_native_receipt_contract(self) -> None:
        """Reconstruct a queued dispatch and reject altered memory or drive values."""
        team, cfg, obs = scene()
        team["budget"] = 2
        cfg.update(teams=[team], per_trip=2, round_limit=2, tolerance_mm=5, sensor_mm={"alpha": 150})
        spec = {
            "materials": cfg,
            "capabilities": [],
            "axes": {"rail": [400, 1], "cross": [100, 1]},
            "minimum": {"rail": 0, "cross": 0},
        }
        model = Mock(return_value=response("DBA"))
        contest = Contest(spec, [], lambda *_: {}, lambda *_: None, model, 1, {"alpha": []})
        contest.begin(obs)
        self.assertIsNone(contest.choose(obs, {}, "approach"))
        next_frame = obs | {"time_s": 1.0}
        event = contest.choose(next_frame, {}, "approach")
        self.assertIsNotNone(event)
        self.assertEqual(len(event["grants"]), 1)
        event["release_s"] = 2.0
        release = deepcopy(obs)
        release["time_s"] = 2.0
        release["objects"]["x"]["body_origin_scene_m"][0] = 0.3
        planner = contest.private["alpha"].strategy
        self.assertIsInstance(planner, Planner)
        planner.confirm()
        session = {
            "initial": {"observation": obs},
            "trace": {
                "timeline": [
                    {"tool": "dispatch", "result": {"observation": frame}} for frame in [next_frame, release]
                ]
            },
            "team_call_limit": 1,
            "team_history": contest.history,
            "exchange": contest.log,
            "initial_memory": {"alpha": []},
            "final_memory": {"alpha": planner.memory},
        }
        verify_private(session, cfg, {})
        model.assert_called_once()
        with self.assertRaisesRegex(ValueError, "Memory replay"):
            verify_private(session | {"final_memory": {"alpha": []}}, cfg, {})
        event["grants"][0]["stroke"] += 5
        with self.assertRaisesRegex(ValueError, "Unrequested"):
            verify_private(session, cfg, {})

    def test_hosted(self) -> None:
        """Request the full horizon in one hosted completion."""
        data = {
            "choices": [{"message": {"content": "DBA"}}],
            "usage": {"prompt_tokens": 20, "completion_tokens": 2},
        }
        with (
            patch.dict(os.environ, {"FIREWORKS_API_KEY": "dummy"}),
            patch("urllib.request.urlopen", return_value=io.BytesIO(json.dumps(data).encode())) as client,
        ):
            team = Planner(Fireworks("test"), 1, [])
            self.assertEqual(team.choose(view())["pending"], "BA")
            self.assertEqual(team.choose(view())["step"], "B")
            client.assert_called_once()


class ObjectiveTests(unittest.TestCase):
    """Exercise the private query and scheduling protocol without model weights."""

    def setUp(self) -> None:
        """Give each actor a different visible capability."""
        self.state = view() | {"roster": ["a0", "a1"], "visible": {"m0": [30, 0], "m1": [20, 0]}}

    def test_scope_and_replay(self) -> None:
        """A one-actor query cannot assign the other actor even if its offer comes first."""
        model = Mock(side_effect=[response("C"), response("A")])
        team = Coordinator(model, 2, [], 100)
        record = team.choose(self.state)
        self.assertEqual(record["decision"]["choices"], [1])
        discovery, assignment = [c.args[0] for c in model.call_args_list]
        self.assertNotIn("m0", discovery)
        self.assertNotIn("a0", assignment)
        self.assertIn("a1 can move m1", assignment)
        self.assertEqual(Coordinator(Recorded(record), 2, [], 100).choose(self.state), record)
        self.assertNotEqual(Coordinator(Recorded(record), 2, [], -50).choose(self.state), record)
        record["discovery"]["label"] = "Z"
        with self.assertRaises(ValueError):
            Coordinator(Recorded(record), 2, [], 100).choose(self.state)

    def test_dependencies(self) -> None:
        """The same live capabilities can support serial or parallel model choices."""
        for answer, choices in [("AA", [0, 1]), ("BA", [1]), ("AD", [0]), ("DD", [])]:
            model = Mock(side_effect=[response("A"), response(answer)])
            team = Coordinator(model, 2, [], 100)
            self.assertEqual(team.choose(self.state)["decision"]["choices"], choices)
            if answer == "BA":
                team.confirm()
                swapped = self.state | {"offers": self.state["offers"][::-1]}
                self.assertEqual(team.choose(swapped)["decision"]["choices"], [1])
                self.assertEqual(model.call_count, 2)

    def test_replan(self) -> None:
        """Never send a dependent step after a veto, lost capability or newly observed reversal."""
        for reason in ("incomplete", "capabilities changed", "new reversal"):
            model = Mock(
                side_effect=[
                    response("A"),
                    response("AB"),
                    response("D" if reason == "capabilities changed" else "DD"),
                ]
            )
            team = Coordinator(model, 3, [], 100)
            team.choose(self.state)
            update = deepcopy(self.state)
            if reason != "incomplete":
                team.confirm()
            if reason == "capabilities changed":
                update["offers"].pop()
            if reason == "new reversal":
                update["reversed"] = ["m0"]
            record = team.choose(update)
            self.assertEqual(record["trigger"], reason)
            self.assertFalse(record["decision"]["choices"])

    def test_conflict(self) -> None:
        """Reject actor collisions and repeated effects instead of silently repairing them."""
        for field in ("actor", "load"):
            state = deepcopy(self.state)
            state["offers"][1][field] = state["offers"][0][field]
            model = Mock(side_effect=[response("A"), response("AA")])
            with self.assertRaises(ValueError):
                Coordinator(model, 2, [], 100).choose(state)

    def test_shared_budget(self) -> None:
        """Idle turns cost nothing and the discovery call counts against the limit."""
        model = Mock(return_value=response("A"))
        team = Coordinator(model, 1, [], 100)
        team.choose(self.state | {"allowance": 0})
        model.assert_not_called()
        with self.assertRaisesRegex(ValueError, "budget"):
            team.choose(self.state)
        model.assert_called_once()

    def test_alternative_executors(self) -> None:
        """Choose a different actor for the same effect without changing the objective."""
        self.state["offers"][1]["load"] = "m0"
        for answer, actor in [("AD", "a0"), ("DA", "a1")]:
            model = Mock(side_effect=[response("A"), response(answer)])
            record = Coordinator(model, 2, [], 100).choose(self.state)
            self.assertEqual(record["waves"], [[{"actor": actor, "load": "m0"}]])


if __name__ == "__main__":
    unittest.main()
