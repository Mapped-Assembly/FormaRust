"""Exercise carrier reservations, operator input and moving-obstacle checks."""

from __future__ import annotations

import io
import unittest
from pathlib import Path
from unittest.mock import patch

from live_travel import command_for_leg, companion, relative_clear, separated


class LiveTravelTests(unittest.TestCase):
    """Use neutral names and dimensions to check the generic travel contract."""

    def setUp(self) -> None:
        """Create two carriers with distinct drives and unshared stock."""
        self.a = {"bounds_mm": [0, 0, 10, 20], "half_mm": [2, 2], "clearance_mm": 1, "axes": ["x", "y"]}
        self.b = self.a | {"bounds_mm": [18, 0, 30, 20], "axes": ["u", "v"]}
        self.bindings = {
            "a": {"carrier": self.a, "machine": "one"},
            "b": {"carrier": self.b, "machine": "two"},
        }
        self.order = {
            "stock": {"x": 1, "y": 1},
            "operations": [
                {"id": "a", "inputs": {"x": 1}, "tools": {}},
                {"id": "b", "inputs": {"y": 1}, "tools": {}},
            ],
        }

    def test_reservations(self) -> None:
        """Serialize for overlapping footprints, shared drives and missing prerequisites."""
        self.assertTrue(companion(self.order, ["a", "b"], self.bindings))
        self.assertFalse(separated(self.a, self.b | {"bounds_mm": [15, 0, 30, 20]}))
        self.assertFalse(companion(self.order | {"stock": {"x": 1}}, ["a", "b"], self.bindings))
        self.b["axes"] = ["x", "v"]
        self.assertFalse(companion(self.order, ["a", "b"], self.bindings))

    def test_crossing(self) -> None:
        """Reject overlapping swept regions even when end poses are clear."""
        self.assertFalse(relative_clear(self.a, (0, 0), (0, 20), self.b, (-10, 10), (10, 10)))
        self.assertTrue(relative_clear(self.a, (0, 0), (0, 4), self.b, (-10, 10), (10, 10)))

    def test_control(self) -> None:
        """Only named commands may reach the barrier axis."""
        gate = {"commands": {"up": 50, "down": 0}, "default": "up"}
        with patch("sys.stdin", io.StringIO("down\n\n999\n")), patch("sys.stderr", io.StringIO()):
            self.assertEqual(command_for_leg(gate, Path("-"), 50, 0), "down")
            self.assertEqual(command_for_leg(gate, Path("-"), 0, 1), "down")
            with self.assertRaisesRegex(ValueError, "Unknown"):
                command_for_leg(gate, Path("-"), 0, 2)
            with self.assertRaisesRegex(ValueError, "closed"):
                command_for_leg(gate, Path("-"), 0, 3)


if __name__ == "__main__":
    unittest.main()
