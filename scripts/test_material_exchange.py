"""Contract tests for observed bidding, arbitration and physical evidence."""

import unittest

from continuous_exchange import Contest, safe
from embodied_p8 import Json
from material_exchange import bids, refresh, reserve, verify_contacts


def sample(x: float, force: float = 0) -> Json:
    """Make an observation in scene meters with one aligned handler."""
    return {
        "objects": {"p": {"body_origin_scene_m": [0, 0, 0]}, "q": {"body_origin_scene_m": [x, 0, 0]}},
        "axes": {"a": {"minimum": 0, "maximum": 500, "position": 0}},
        "contact_pairs": [["g", "h"]],
        "contact_pair_force_n": [force],
    }


class MaterialTests(unittest.TestCase):
    """Exercise the shared policy with unrelated identifiers."""

    def setUp(self) -> None:
        """Declare one potential push."""
        self.team = {
            "id": "t",
            "goal_x_mm": 300,
            "agents": [
                {
                    "body": "p",
                    "face": 1,
                    "axes": ["a", "b"],
                    "reach_mm": 10,
                    "half_mm": [10, 10],
                    "bumper": "h",
                }
            ],
        }
        self.cfg = {
            "teams": [self.team],
            "loads": [{"body": "q", "geom": "g", "half_mm": [10, 10]}],
            "min_delta_mm": 25,
        }
        self.bid = bids(self.team, self.cfg, sample(0.1))[0]

    def test_reobserve(self) -> None:
        """Skip a delivered load and bid again when it moves away."""
        self.assertFalse(bids(self.team, self.cfg, sample(0.29)))
        self.assertEqual(bids(self.team, self.cfg, sample(0.2))[0]["gain"], 100)

    def test_reservations(self) -> None:
        """Serialize conflicts even with credit, allowing disjoint parallel work."""
        a = self.bid
        b = a | {"team": "u", "agent": "r", "load": "s", "box": [0, 50, 300, 70]}
        for key in ["agent", "load", "box"]:
            self.assertEqual(reserve([[a], [b | {key: a[key]}]], {"t": 1, "u": 1}), [a])
        self.assertEqual(reserve([[a], [b]], {"t": 1, "u": 1}), [a, b])
        self.assertEqual(reserve([[a, b | {"team": "t"}]], {"t": 1}), [a])
        self.assertEqual(reserve([[a]], {"t": 0}), [])

    def test_carrier_reservations(self) -> None:
        """Allow a stationary hold but veto a crossing leg and an occupied start."""
        carrier = {"body": "q", "half_mm": [10, 10]}
        bid = {"box": [150, -20, 180, 20]}
        self.assertTrue(safe(bid, [carrier], sample(0.1), {}))
        self.assertFalse(safe(bid, [carrier], sample(0.16), {}))
        self.assertFalse(safe(bid, [carrier], sample(0.1), {"q": [(100, 0), (220, 0)]}))
        self.assertTrue(safe(bid, [carrier], sample(0.1), {"q": [(100, 0), (100, 50)]}))

    def test_dynamic_replacement(self) -> None:
        """Repeated observations must drop old positions and preserve fixed walls."""
        wall = (1, 2, 3, 4)
        carrier = {"axes": ["r", "s"], "half_mm": [5, 5], "blocked": [wall]}
        spec = {"materials": self.cfg, "capabilities": [{"carrier": carrier}]}
        refresh(spec, sample(0.1))
        refresh(spec, sample(0.2))
        self.assertEqual(carrier["blocked"], [wall, (185, -15, 215, 15), (-15, -15, 15, 15)])

    def test_hold_and_sweeps(self) -> None:
        """Reject uncommanded drift and crossings between measured endpoints."""
        self.cfg.update(per_trip=1, round_limit=2, tolerance_mm=5)
        self.team["budget"] = 1
        spec = {
            "materials": self.cfg,
            "capabilities": [{"carrier": {"axes": ["r", "s"], "body": "p", "half_mm": [5, 5]}}],
            "axes": {"a": [300, 1], "b": [300, 1]},
            "minimum": {"a": 0, "b": 0},
        }
        contest = Contest(spec, [], lambda *_: {}, lambda *_: None)
        contest.items = self.cfg["loads"]
        end = sample(0.1)
        end["objects"]["p"]["body_origin_scene_m"] = [0.2, 0, 0]
        with self.assertRaisesRegex(ValueError, "drifted"):
            contest.check_sweeps(sample(0.1), {"recorded_observations": [end]}, False)
        with self.assertRaisesRegex(ValueError, "conflict"):
            contest.check_sweeps(sample(0.1), {"recorded_observations": [end]}, True)

    def test_contact(self) -> None:
        """Static pressure, drifting stock and unauthorized touches cannot score."""
        verify_contacts(self.cfg, [self.bid], sample(0.1), [sample(0.2, 1)], "during")
        for frames in [[sample(0.1, 1), sample(0.2)], [sample(0.2, 0)]]:
            with self.assertRaisesRegex(ValueError, "Missing assigned"):
                verify_contacts(self.cfg, [self.bid], sample(0.1), frames, "during")
        with self.assertRaisesRegex(ValueError, "Unreserved"):
            verify_contacts(self.cfg, [], sample(0.1), [sample(0.2, 1)], "during")
        with self.assertRaisesRegex(ValueError, "outside"):
            verify_contacts(self.cfg, [self.bid], sample(0.1), [sample(0.2)], "after")


if __name__ == "__main__":
    unittest.main()
