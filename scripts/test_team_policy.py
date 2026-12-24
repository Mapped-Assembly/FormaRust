"""Information boundaries and decisions for the shared material policy."""

import copy
import json
import unittest
from unittest.mock import patch

from continuous_exchange import Contest
from embodied_p8 import Json
from team_observation import Team
from team_policy import decide


def scene() -> tuple[Json, Json, Json]:
    """Build an unrelated one-axis work area with a hidden obstacle."""
    agent = {
        "body": "robot",
        "axes": ["rail", "cross"],
        "face": 1,
        "reach_mm": 10,
        "half_mm": [10, 10],
        "bumper": "pad",
    }
    team = {"id": "alpha", "goal_x_mm": 300, "agents": [agent]}
    cfg = {
        "teams": [team, {"id": "beta", "budget": 5, "agents": [{"body": "hidden", "half_mm": [10, 10]}]}],
        "min_delta_mm": 25,
        "loads": [
            {"body": "x", "geom": "thing", "half_mm": [10, 10]},
            {"body": "y", "geom": "far", "half_mm": [10, 10]},
        ],
    }
    obs = {
        "time_s": 0.0,
        "objects": {
            k: {"body_origin_scene_m": [x, 0, 0]}
            for k, x in {"robot": 0, "x": 0.1, "y": 0.5, "hidden": 0.4}.items()
        },
        "axes": {"rail": {"minimum": 0, "maximum": 400, "position": 0}},
    }
    return team, cfg, obs


class TeamTests(unittest.TestCase):
    """Test private inference separately from global collision arbitration."""

    def test_hidden_world(self) -> None:
        """Neither hidden blockers nor private opponent budgets influence a local request."""
        team, cfg, obs = scene()
        before, _ = Team(150).propose(team, cfg, obs, 2, 2)
        cfg["teams"][1]["budget"] = 0
        obs["objects"]["hidden"]["body_origin_scene_m"][0] = 0.21
        obs["objects"]["y"]["body_origin_scene_m"][0] = 0.24
        after, _ = Team(150).propose(team, cfg, obs, 2, 2)
        self.assertEqual(before, after)
        self.assertEqual(set(before["view"]), {"credits", "allowance", "visible", "reversed", "offers"})
        self.assertEqual(before["view"]["visible"], {"m0": [100.0, 0.0]})
        self.assertEqual(before["decision"]["choices"], [0])

    def test_hidden_veto(self) -> None:
        """A global collision veto must leave the private intention and budget intact."""
        team, cfg, obs = scene()
        cfg.update(teams=[team], per_trip=2, round_limit=2, tolerance_mm=5, sensor_mm={"alpha": 150})
        team["budget"] = 2
        spec = {
            "materials": cfg,
            "capabilities": [],
            "axes": {"rail": [400, 1], "cross": [100, 1]},
            "minimum": {"rail": 0, "cross": 0},
        }
        contest = Contest(spec, [], lambda *_: {}, lambda *_: None)
        obs["objects"]["y"]["body_origin_scene_m"][0] = 0.245
        contest.begin(obs)
        self.assertIsNone(contest.choose(obs, {}, "approach"))
        self.assertEqual(contest.remaining, {"alpha": 2})
        self.assertFalse(contest.private["alpha"].placed)
        obs["objects"]["y"]["body_origin_scene_m"][0] = 0.5
        event = contest.choose(obs, {}, "approach")
        self.assertIsNotNone(event)
        self.assertEqual(contest.history[0], contest.history[1])
        self.assertEqual(event["grants"][0]["load"], "x")

    def test_memory_is_private(self) -> None:
        """Only a prior confirmed owner recognizes a reversed placement on reacquisition."""
        team, cfg, obs = scene()
        one, two = Team(150), Team(150)
        one.placed["x"] = 300
        hidden = copy.deepcopy(obs)
        hidden["objects"]["x"]["body_origin_scene_m"][0] = 0.2
        view, _ = one.observe(team, cfg, hidden, 2, 2)
        self.assertEqual(view["reversed"], [])
        self.assertEqual(decide(view)["strategy"], "hold")
        self.assertEqual(decide(one.observe(team, cfg, obs, 2, 2)[0])["strategy"], "probe")
        self.assertEqual(decide(two.observe(team, cfg, obs, 2, 2)[0])["strategy"], "advance")

    def test_allocation(self) -> None:
        """A reversal conserves a move and changes the selected target."""
        a = {"actor": "a", "load": "m", "gain": 120, "gap": 10}
        view = {
            "credits": 2,
            "allowance": 2,
            "offers": [a, a | {"actor": "b", "load": "n", "gain": 90}],
            "reversed": [],
        }
        self.assertEqual(decide(view)["choices"], [0, 1])
        self.assertEqual(decide(view | {"reversed": ["m"]})["choices"], [1])
        self.assertEqual(decide(view | {"credits": 1})["choices"], [0])
        self.assertEqual(decide(view | {"allowance": 0})["choices"], [])

    def test_malformed_intent(self) -> None:
        """Never grant a hidden index, a duplicate or an out-of-budget intent."""
        team, cfg, obs = scene()
        for indices in [[True], [1], [-1], [0, 0], None]:
            with (
                patch(
                    "team_observation.subprocess.check_output", return_value=json.dumps({"choices": indices})
                ),
                self.assertRaises(ValueError),
            ):
                Team(150).propose(team, cfg, obs, 2, 2)

    def test_invalid_sensor(self) -> None:
        """Fail closed for absent or unbounded sensing."""
        for radius in [False, -1, 0, float("inf"), float("nan")]:
            with self.assertRaises(ValueError):
                Team(radius)


if __name__ == "__main__":
    unittest.main()
