"""Exercise the reusable planar search, measured clearance and package compiler."""

from __future__ import annotations

import itertools
import json
import unittest
import xml.etree.ElementTree as ET
from pathlib import Path

from embodied_p8 import Json
from planar_travel import check_clearance, clear, compile_routes, route


class TravelTests(unittest.TestCase):
    """Test geometric controls independently of the construction policy."""

    def test_shortest(self) -> None:
        """Avoid unnecessary turns on a clear or obstructed corridor."""
        bounds = (-5, -5, 5, 5)
        self.assertEqual(route((0, -4), (0, 4), bounds, []), [(0, -4), (0, 4)])
        obstacle = (-1, -1, 2, 1)
        self.assertEqual(route((0, -4), (0, 4), bounds, [obstacle]), [(0, -4), (-1, -4), (-1, 4), (0, 4)])

    def test_closed_corridor(self) -> None:
        """Do not permit jumping a barrier between free endpoints."""
        with self.assertRaisesRegex(ValueError, "No collision-free"):
            route((0, -4), (0, 4), (-5, -5, 5, 5), [(-6, -1, 6, 1)])
        with self.assertRaisesRegex(ValueError, "Blocked planar endpoint"):
            route((0, 0), (0, 4), (-5, -5, 5, 5), [(-1, -1, 1, 1)])
        with self.assertRaisesRegex(ValueError, "budget"):
            route((0, 0), (0, 4), (-5, -5, 5, 5), [(-1, -1, 1, 1)] * 25)

    def test_sample_gap(self) -> None:
        """Reject an obstacle crossing even with zero force at the sample endpoints."""

        def observation(x: float) -> Json:
            """Build one sample in the Y-up scene frame."""
            return {"objects": {"a": {"body_origin_scene_m": [x, 0, 0]}}, "contact_pairs": []}

        travel = {"body": "a", "blocked": [(-2, -2, 2, 2)], "obstacles": ["wall"]}
        with self.assertRaisesRegex(ValueError, "clearance"):
            check_clearance(travel, [observation(0.01)], observation(-0.01))
        with self.assertRaisesRegex(ValueError, "clearance"):
            check_clearance(
                travel, [observation(-0.01) | {"contact_pairs": [["wall", "a"]]}], observation(-0.01)
            )

    def test_layout(self) -> None:
        """Change only the world geometry and require the same kit to use a new route."""
        root = Path(__file__).resolve().parents[1] / "fixtures" / "mobile"
        xml = ET.parse(root / "cell.xml")

        def plan() -> list[Json]:
            """Compile the untouched capabilities against the current geometry."""
            spec = json.loads((root / "cell.json").read_text())
            compile_routes(xml, spec)
            return [op["carrier"] for op in spec["capabilities"] if "carrier" in op]

        carriers = plan()
        self.assertEqual(len(carriers), 3)
        for c in carriers:
            path = c["path"]
            self.assertFalse(clear(path[0], path[-1], c["blocked"]))
            self.assertTrue(all(clear(p, q, c["blocked"]) for p, q in itertools.pairwise(path)))
        crate = xml.find("worldbody/geom[@name='crate0']")
        assert crate is not None
        crate.set("pos", "-0.025 -0.705 .105")
        self.assertLess(carriers[0]["path"][1][0] * plan()[0]["path"][1][0], 0)
        crate.set("size", ".4 .04 .105")
        with self.assertRaisesRegex(ValueError, "No collision-free"):
            plan()


if __name__ == "__main__":
    unittest.main()
