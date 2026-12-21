"""Validate inspection choices, measured timing, matched prices and one-shot loss accounting."""

from __future__ import annotations

import os
import unittest
from pathlib import Path
from tempfile import TemporaryDirectory

from embodied_p8 import Json
from risk_policy import RiskPolicy
from run_change import folder, inspect_run, trial
from run_risk import charge, inputs, totals


class RiskTests(unittest.TestCase):
    """Change one input at a time without changing the task or policy."""

    def setUp(self) -> None:
        """Start from identical calibrated controls and a known two-body response."""
        self.data, self.prices = inputs()
        self.need = {"a": [0, 1], "b": [1, -1]}
        self.memory = {
            "controls": ["x", "y", "z"],
            "effects": {"x": {"effect": self.need, "at": 1}},
            "clock": 3,
            "surprise": False,
        }

    def calibrated(self, price: Json, seconds: float = 1.2) -> RiskPolicy:
        """Use three equally timed physical observations."""
        agent = RiskPolicy(price)
        for key in self.memory["controls"]:
            agent.observe(key, "calibrate", False, seconds)
        return agent

    def test_material_price(self) -> None:
        """The same risk warrants an extra inspection only for the expensive full stroke."""
        for profile, expected in (("rush", "work"), ("scarce", "probe")):
            agent = self.calibrated(self.prices[profile])
            self.assertEqual(agent.decide(self.memory, self.need, False, [])["kind"], "pulse")
            full = agent.decide(self.memory, self.need, True, [])
            self.assertAlmostEqual(full["risk"], 0.2)
            self.assertEqual(full["kind"], expected)
            self.assertEqual(agent.decide(self.memory, self.need, True, ["x"])["kind"], "work")

    def test_observed_delay(self) -> None:
        """Slower checks or higher fees can outweigh identical failure exposure."""
        price = {"inspection": 1, "delay_per_s": 1, "failure": 20, "scrap": 0}
        for fees, time, expected in (
            (price, 1, "probe"),
            (price, 3, "pulse"),
            (price | {"inspection": 4}, 1, "pulse"),
            (price | {"delay_per_s": 4}, 1, "pulse"),
        ):
            self.assertEqual(
                self.calibrated(fees, time).decide(self.memory, self.need, False, [])["kind"], expected
            )

    def test_surprise(self) -> None:
        """Multiple contradictory checks during a job count once and affect the next choice."""
        price = {"inspection": 1, "delay_per_s": 0, "failure": 6, "scrap": 0}
        for mismatch, expected in ((True, "probe"), (False, "pulse")):
            agent = self.calibrated(price)
            for key in ("y", "z"):
                agent.observe(key, "probe", mismatch, 1)
            agent.observe("x", "pulse", False, 1)
            self.assertEqual(agent.surprises, int(mismatch))
            self.assertEqual(agent.decide(self.memory, self.need, False, [])["kind"], expected)

    def test_stale_evidence(self) -> None:
        """Risk increases for an unobserved control even with a successful intervening job."""
        agent = self.calibrated(self.prices["rush"])
        agent.observe("y", "pulse", False, 1)
        decision = agent.decide(self.memory, self.need, True, [])
        self.assertAlmostEqual(decision["risk"], 1 - (5 / 6) ** 2)

    def test_prices_and_clock(self) -> None:
        """Reject unusable price schedules and invalid durations."""
        for v in (-1, float("nan"), float("inf")):
            with self.assertRaises(ValueError):
                RiskPolicy(self.prices["rush"] | {"failure": v})
            with self.assertRaises(ValueError):
                self.calibrated(self.prices["rush"], v)

    def test_ledger(self) -> None:
        """A missed pulse consumes no material. A wrong full stroke wastes one unit."""
        run = {
            "initial": {"observation": {"time_s": 2}},
            "final_state": {"observation": {"time_s": 7}},
            "history": [{"action": {"kind": kind}} for kind in ("calibrate", "probe", "pulse", "work")],
            "outcomes": ["miss", "wrong_commit"],
        }
        row = charge(run, self.prices["rush"])
        self.assertEqual((row["failures"], row["scrapped"], row["total"]), (2, 1, 29))
        bill = row | {"profile": "rush", "policy": "risk", "probes": 1, "perfect": False, "commands": 10}
        self.assertEqual(totals([bill, bill])[0]["total"], 58)
        run["outcomes"][-1] = "unresolved"
        self.assertEqual(charge(run, self.prices["rush"])["scrapped"], 0)

    @unittest.skipUnless(os.getenv("FORMA_TRANSFER_BINARY"), "needs native service")
    def test_blind(self) -> None:
        """Only the material price changes before the hidden last-job remap."""
        layout = self.data["layouts"][0]
        stream = next(s for s in self.data["streams"] if s["name"] == "blind")
        histories = []
        with TemporaryDirectory() as tmp:
            root = Path(tmp)
            for profile, scrap in (("rush", 1), ("scarce", 0)):
                price = self.prices[profile]
                trial(
                    root,
                    Path(os.environ["FORMA_TRANSFER_BINARY"]).resolve(),
                    layout,
                    stream,
                    profile,
                    None,
                    prices=price,
                )
                dest = folder(root, layout, stream, profile)
                run = inspect_run(dest, layout, stream, profile, False, price)
                histories.append([s for s in run["history"] if s.get("job", -1) < 4])
                self.assertEqual(charge(run, price)["scrapped"], scrap)
                with self.assertRaises(ValueError):
                    inspect_run(dest, layout, stream, profile, False, self.prices["precision"])
            self.assertEqual(*histories)


if __name__ == "__main__":
    unittest.main()
