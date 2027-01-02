"""CI checks for the isolated #433 reference and negative controls."""
import copy
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "winch"))
from reference import targets, trajectory, fuse_trip, heat_cycle
from score import score


class WinchReference(unittest.TestCase):
    """Freeze the oracle independently of production implementation progress."""

    @classmethod
    def setUpClass(cls) -> None:
        """Compute both reference trajectories once."""
        cls.data = targets()

    def test_anchors(self) -> None:
        """Check torque, voltage and velocity against hand calculations."""
        for case, amps, volts, speed in (
            ("nominal", 4.905, 23.019, .526425),
            ("weak", 4.905, 21.057, .477375),
            ("light", 2.4525, 23.5095, .5632125),
            ("heavy", 7.3575, 22.5285, .4896375),
            ("fast", 9.81, 22.038, .9057),
            ("slow", 3.27, 23.346, .3673),
        ):
            for key, number in zip(("amps", "volts", "velocity"), (amps, volts, speed)):
                self.assertAlmostEqual(self.data[case][key], number)

    def test_transient(self) -> None:
        """Refine step size and check work balance, coast and load travel."""
        for name in ("lift", "unplug"):
            fine = trajectory(name == "unplug", 20000)
            for tick, row in self.data[name].items():
                for key, value in row.items():
                    self.assertAlmostEqual(value, fine[tick][key], delta=.0001)
                self.assertAlmostEqual(row["work"], row["stored"] + row["losses"], delta=.0001)
        self.assertAlmostEqual(self.data["lift"]["4000"]["height"], 1.989998, places=5)
        self.assertEqual(self.data["lift"]["1000"], self.data["unplug"]["1000"])
        coast = self.data["unplug"]
        self.assertGreater(coast["1001"]["amps"], 0)
        self.assertEqual(coast["1001"]["source_amps"], 0)
        self.assertEqual(coast["1005"]["amps"], 0)
        self.assertAlmostEqual(coast["1200"]["velocity"], .38267953, places=5)

    def test_protection(self) -> None:
        """Distinguish sustained obstruction, low supply current and cooling."""
        for case, dose in (("short", 32.016788), ("limited", 2.131561), ("sustained", 202.167291)):
            self.assertAlmostEqual(self.data[case]["dose"], dose, places=5)
        self.assertAlmostEqual(self.data["fuse_s"], .149886881)
        self.assertAlmostEqual(self.data["thermal_s"], 107.70266448)
        self.assertEqual(fuse_trip(12), -1.)
        self.assertEqual(heat_cycle(3., True), -1.)
        self.assertAlmostEqual(self.data["warm"], 33.98316, places=5)
        self.assertAlmostEqual(self.data["cooled"], 8.732354, places=5)

    def test_reject_bad_evidence(self) -> None:
        """Mutation controls exercise the same scorer used on external results."""
        score(self.data, self.data)
        for path, value in (
            ("nominal/velocity", -.526425), ("weak/volts", 23.019),
            ("unplug/1001/source_amps", 5), ("lift/4000/work", float("nan")),
            ("lift/4000/height", True), ("sustained/dose", 0), ("warm", 0),
        ):
            trial = copy.deepcopy(self.data)
            *parents, field = path.split("/")
            node = trial
            for parent in parents:
                node = node[parent]
            node[field] = value
            with self.assertRaisesRegex(ValueError, path):
                score(trial, self.data)
        with self.assertRaisesRegex(ValueError, "missing evidence"):
            score({}, self.data)
