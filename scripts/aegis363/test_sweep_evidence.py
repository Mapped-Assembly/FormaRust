"""Negative controls for the packaging boundary, independent of Rust tests."""

from typing import Any
import unittest

from assembly import verify_guard
from sweep_evidence import verify_work


def stats(possible: int, spans: int = 1, visits: int = 0) -> dict[str, int]:
    """Create a work record for a box proof or a subdivided traversal."""
    return {"rules": spans, "possible_pairs": possible, "node_visits": visits,
            "queries": 0, "candidates": 0}


class SweepEvidenceTests(unittest.TestCase):
    """Check incomplete proofs even when the displayed minimum gap looks safe."""

    def test_installation(self) -> None:
        """Use two panel faces and five skin faces across a three-span stroke."""
        proof: dict[str, Any] = {
            "substeps": 3,
            "work": {"panel_skin": stats(30, 3, 6), "obstacle_skin": stats(60)},
            "gap_lower_mm": {"panel_skin": 3, "obstacle_skin": 4},
            "panel_obstacle_mm": 5,
        }
        verify_guard(proof, "boot", 2, {"skin": 5})
        for bad in (stats(0, 3, 6), stats(10, 1, 2), stats(30, 3, 2), stats(29, 3, 6)):
            proof["work"]["panel_skin"] = bad
            with self.assertRaisesRegex(ValueError, "panel_skin"):
                verify_guard(proof, "boot", 2, {"skin": 5})
        proof["work"]["panel_skin"] = stats(10)
        verify_guard(proof, "boot", 2, {"skin": 5})
        # After lock the original two faces alone cannot cover the joined unit.
        with self.assertRaisesRegex(ValueError, "panel_skin"):
            verify_guard(proof, "boot", 6, {"skin": 5})
        proof["work"]["panel_skin"] = stats(30)
        verify_guard(proof, "boot", 6, {"skin": 5})
        proof["gap_lower_mm"]["panel_skin"] = 2
        with self.assertRaisesRegex(ValueError, "Insufficient clearance"):
            verify_guard(proof, "boot", 6, {"skin": 5})

    def test_gait(self) -> None:
        """A gait needs a real traversal per pair, even with zero candidates."""
        products = {"arm_chest": 4}
        verify_work({"arm_chest": stats(4, 1, 1)}, products, "walk")
        for work in ({}, {"arm_back": stats(4, 1, 1)}, {"arm_chest": stats(4)},
                     {"arm_chest": stats(4, 0, 1)}, {"arm_chest": stats(3, 1, 1)}):
            with self.assertRaisesRegex(ValueError, "arm_chest"):
                verify_work(work, products, "walk")


if __name__ == "__main__":
    unittest.main()
