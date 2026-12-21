"""Compare expected lost work with the price of inspecting a remembered control."""

from __future__ import annotations

import math

from change_policy import select
from embodied_p8 import Json


class RiskPolicy:
    """Track a smoothed per-job contradiction rate and observed inspection durations."""

    def __init__(self, prices: Json) -> None:
        """Start a cold episode with a Beta(1,4) prior on observed mismatch frequency."""
        if set(prices) != {"inspection", "delay_per_s", "failure", "scrap"} or any(
            type(v) not in (int, float) or not math.isfinite(v) or v < 0 for v in prices.values()
        ):
            raise ValueError("Invalid cost schedule")
        self.prices = prices.copy()
        self.jobs = self.surprises = self.samples = 0
        self.seconds = 0.0
        self.seen: dict[str, int] = {}
        self.changed = False

    def observe(self, control: str, kind: str, mismatch: bool, duration: float) -> None:
        """Count at most one discrepancy per job, irrespective of the number of checks."""
        if not math.isfinite(duration) or duration <= 0:
            raise ValueError("Invalid duration")
        if kind in {"calibrate", "probe", "pulse"}:
            self.seen[control] = self.jobs + int(kind != "calibrate")
            self.samples += 1
            self.seconds += duration
        if kind == "calibrate":
            return
        self.changed |= mismatch
        if kind in {"pulse", "work"}:
            self.jobs += 1
            self.surprises += int(self.changed)
            self.changed = False

    def decide(self, memory: Json, need: Json, irreversible: bool, tested: list[str]) -> Json:
        """Require a known effect, then compare checking and acting in common cost units."""
        direct = select(memory, need, irreversible, tested, "cache")
        if direct["kind"] in {"probe", "stop"} or tested:
            return direct
        if not self.samples:
            raise ValueError("Missing measured duration")
        # Within a job the control bindings stay fixed. Each new job adds exposure.
        age = 1 + self.jobs - self.seen[direct["control"]]
        frequency = (1 + self.surprises) / (5 + self.jobs)
        risk = 1 - (1 - frequency) ** age
        loss = risk * (self.prices["failure"] + (self.prices["scrap"] if irreversible else 0))
        unit = self.prices["inspection"] + self.prices["delay_per_s"] * self.seconds / self.samples
        # On mismatch, uniformly search the remaining controls without replacement.
        check = unit * (1 + risk * len(memory["controls"]) / 2)
        action = select(memory, need, irreversible, tested, "always") if loss > check else direct
        return action | {"reason": "cost", "risk": risk, "expected_loss": loss, "expected_check": check}
