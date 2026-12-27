"""Fail the parity gate on shared mistakes as well as host-specific drift."""
from copy import deepcopy
import json
import unittest

from bench import OUT, check
from cases import cases


class ParityTests(unittest.TestCase):
    """Perturb measured evidence without modifying the saved benchmark."""

    def test_corrupt_evidence(self) -> None:
        """Reject changed motion, missing exports, silent fallback and dropped tests."""
        measured = json.loads((OUT / "results.json").read_bytes())["cases"]
        suite = cases()
        self.assertEqual(set(suite), set(measured))
        for name in suite:
            check(name, suite[name], deepcopy(measured[name]))
        for name, field, value in [
            ("assembly", "motion", [[0, 0]] * 4),
            ("plate_v0", "hashes", {}),
            ("manifold", "volume", 1),
            ("freeform", "mass", 1),
            ("engraving", "error", ""),
            ("plate_publication", "pins", ["data", "data"]),
        ]:
            with self.subTest(case=name):
                row = deepcopy(measured[name])
                row["wasm"][field] = value
                if field == "volume":
                    row["native"][field] = value
                with self.assertRaises(ValueError):
                    check(name, suite[name], row)


if __name__ == "__main__":
    unittest.main()
