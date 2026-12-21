"""Check competition logic without network access or scene-specific control branches."""

from __future__ import annotations

import io
import json
import os
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from contested import choose, match, winner
from live_travel import occupied, red_choice


class MatchTests(unittest.TestCase):
    """Use synthetic geometry and provider replies to exercise both policies."""

    def test_deadline(self) -> None:
        """A late verified run loses, while missing evidence invalidates the episode."""
        self.assertEqual(winner(True, True, 10, 10), "blue")
        self.assertEqual(winner(True, True, 10.1, 10), "red")
        for complete, replayed, time in [(False, True, 11), (True, False, 11), (True, True, float("nan"))]:
            self.assertEqual(winner(complete, replayed, time, 10), "invalid")

    def test_counterfactual(self) -> None:
        """Red stands down when the same payload no longer affects travel."""
        t = {
            "body": "a",
            "half_mm": [1, 1],
            "clearance_mm": 1,
            "blocked": [(20, 30, 40, 60)],
            "goal_mm": [0, 80],
            "reachable": (-60, -5, 60, 90),
        }
        gate = {
            "body": "b",
            "driver": "c",
            "half_mm": [2, 2],
            "half_driver_mm": [2, 2],
            "commands": {"move": 20, "wait": 0},
        }
        obs = {
            "objects": {
                k: {"body_origin_scene_m": p}
                for k, p in [("a", [0, 0, 0]), ("b", [-0.02, 0, -0.04]), ("c", [-0.03, 0, -0.04])]
            }
        }
        self.assertEqual(red_choice([t], gate, obs, 0), "move")
        t["goal_mm"] = [0, 15]
        self.assertEqual(red_choice([t], gate, obs, 0), "wait")
        self.assertEqual(occupied(t, gate, (0, 0), None, 0)[0], (19, 29, 41, 61))

    def test_tactical_cost_and_public_state(self) -> None:
        """Mock the two model replies and inspect prompts, spending and tactic application."""
        fixture = Path(__file__).resolve().parents[1] / "fixtures" / "mobile"
        replies = [
            {"choice": choice, "prompt_tokens": 100, "completion_tokens": 2}
            for choice in ("reserve", "advance")
        ]
        with (
            tempfile.TemporaryDirectory() as tmp,
            patch("contested.choose", side_effect=replies) as provider,
            patch("contested.run"),
            patch("contested.score", return_value={}),
        ):
            out = Path(tmp)
            report = match(Path("binary"), fixture, out, model="test", prices=(2, 5))
            self.assertEqual(provider.call_count, 2)
            snapshot = provider.call_args_list[0].args[-1]
            self.assertEqual(snapshot, provider.call_args_list[1].args[-1])
            self.assertNotIn("spread", json.dumps(snapshot))
            self.assertNotIn("reserve", json.dumps(snapshot))
            self.assertAlmostEqual(report["inference_usd"], 0.00042)
            self.assertTrue(json.loads((out / "world/cell.json").read_text())["traffic"]["protect"])
            self.assertEqual((out / "choice.txt").read_text(), "advance")

    @patch.dict(os.environ, {"FIREWORKS_API_KEY": "test"})
    def test_provider_boundary(self) -> None:
        """Model choices are bounded and malformed replies never select a fallback."""
        for answer in ("1", "99", "-1", "invoke()"):
            reply = {
                "choices": [{"message": {"content": answer}}],
                "usage": {"prompt_tokens": 17, "completion_tokens": 1},
            }
            with patch("urllib.request.urlopen", return_value=io.StringIO(json.dumps(reply))):
                if answer == "1":
                    choice = choose("test", "red", ["one", "two"], {})
                    self.assertEqual(choice["choice"], "two")
                    self.assertEqual(choice["prompt_tokens"], 17)
                else:
                    with self.assertRaises(ValueError):
                        choose("test", "red", ["one", "two"], {})


if __name__ == "__main__":
    unittest.main()
