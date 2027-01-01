"""Reject short physical windows even when the mill claims success."""
import unittest

from mill_evidence import verify_dwell


class MillEvidenceTests(unittest.TestCase):
    """Exercise the independent trace reader without running a solver."""

    def test_elapsed_span(self) -> None:
        """Check both decisions and reject a forged count on a short span."""
        for key in ("settled", "jam"):
            with self.subTest(window=key):
                row = dict(tick=135, verified=key == "settled",
                           cause=None if key == "settled" else "GATE_JAM",
                           settled_first_tick=None, settled_ticks=0,
                           jam_first_tick=None, jam_ticks=0)
                row[f"{key}_first_tick"] = 101
                row[f"{key}_ticks"] = 35
                verify_dwell([row], 0.003, 0.100)
                row[f"{key}_first_tick"] = 102
                for count in (34, 35):
                    row[f"{key}_ticks"] = count
                    with self.assertRaises(AssertionError):
                        verify_dwell([row], 0.003, 0.100)
