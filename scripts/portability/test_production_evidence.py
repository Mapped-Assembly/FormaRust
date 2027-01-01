"""Negative controls for the independent production audit, without a browser or solver."""

from __future__ import annotations

import unittest

from production_evidence import ledger, stacks


class ProductionTests(unittest.TestCase):
    """Catch evidence regressions even when all runtimes agree on the same result."""

    def test_support_chain(self) -> None:
        """Full stack weight, settling and jaw release matter even with a perfect top unit."""
        single = 0.025 * 9.81
        cell = (40, 80)
        pose = [*cell, 15]
        lower = {
            "body": "base", "goal_mm": pose, "position_mm": pose, "support": "floor",
            "support_n": 2 * single, "expected_n": 2 * single, "left_n": 0, "right_n": 0,
            "speed_m_s": 0, "angular_speed_rad_s": 0,
        }
        upper = {
            **lower, "body": "parcel", "goal_mm": [*cell, 45], "position_mm": [*cell, 45],
            "support": "base", "support_n": single, "expected_n": single,
        }
        hardware = {"floor": "floor", "units": ["base", "parcel"]}
        cells = {cell: ["base", "parcel"]}
        stacks(hardware, {"stacks": [lower, upper]}, cells)
        for fault in (
            {"support_n": single, "expected_n": single},
            {"position_mm": [*cell, 10]}, {"support": "parcel"},
            {"right_n": 0.01}, {"speed_m_s": 0.01}, {"angular_speed_rad_s": 0.1},
        ):
            with self.subTest(fault=fault), self.assertRaises(AssertionError):
                stacks(hardware, {"stacks": [{**lower, **fault}, upper]}, cells)

    def test_tool_reservation(self) -> None:
        """A retained tool must exist separately from the material being consumed."""
        order = {
            "stock": {"unit": 2}, "goal": {"kit": 1}, "machines": ["bench"],
            "operations": [{"id": "fit", "machine": "bench", "inputs": {"unit": 1},
                            "tools": {"unit": 1}, "outputs": {"kit": 1}}],
        }
        lots = {k: {"resource": "unit", "bodies": [k]} for k in ("a", "b")}
        start = {"lots": lots, "stock": order["stock"], "receipts": [], "scrap": []}
        pending = {"operation": "fit", "machine": "bench", "inputs": ["a"],
                   "tools": ["b"], "output": "product"}
        held = {**start, "operation": "fit", "verified": 0, "held": 1, "reservation": pending}
        ledger(order, start, held, [])
        for fault in ({"tools": ["a"]}, {"tools": []}, {"output": "b"}):
            with self.subTest(fault=fault), self.assertRaises(AssertionError):
                ledger(order, start, {**held, "reservation": {**pending, **fault}}, [])
        receipt = {**pending, "resource": "kit", "bodies": ["a"], "tick": 42, "scrap": None}
        final = {
            "verified": 1, "held": 0, "reservation": None, "kind": "gantry",
            "lots": {"product": {"resource": "kit", "bodies": ["a"]}, "b": lots["b"]},
            "stock": {"unit": 1, "kit": 1}, "scrap": [], "receipts": [receipt],
        }
        ledger(order, start, final, [42])
        for fault in ({"tick": 41}, {"bodies": ["b"]}, {"bodies": ["a", "a"]}):
            with self.subTest(fault=fault), self.assertRaises(AssertionError):
                ledger(order, start, {**final, "receipts": [{**receipt, **fault}]}, [42])
