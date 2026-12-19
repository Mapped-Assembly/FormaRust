"""Exercise matched observations, hidden updates and comparison boundaries without weights."""

from __future__ import annotations

import json
import os
import unittest
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest.mock import Mock, patch

from production_event import reveal
from run_uncertainty import (
    CELLS,
    FREEZE,
    evaluate,
    schedule,
    setup,
    trial,
    verify,
    witnesses,
)
from team_objectives import Coordinator
from team_production import catalog
from uncertain_policy import BUDGET, MODES, decide


class UncertaintyTests(unittest.TestCase):
    """Guard against event leakage, cross-trial drift and accidental planner access."""

    def test_schedule(self) -> None:
        """Ten matched trials plus one control per policy and environment."""
        seals = verify()
        self.assertEqual(len(set(schedule(seals))), 99)
        with (
            patch.dict(FREEZE["policy"], {"scripts/uncertain_policy.py": "wrong"}),
            self.assertRaisesRegex(ValueError, "Changed policy"),
        ):
            verify()

    def test_paired(self) -> None:
        """Both event alternatives must start with identical menus and model prompts."""
        for name in verify():
            for seed in range(0, 10, 2):
                views = []
                for variant in (seed, seed + 1):
                    with TemporaryDirectory() as tmp:
                        world = Path(tmp) / "world"
                        event = setup(CELLS / name, world, variant, False)
                        spec = json.loads((world / "cell.json").read_text())
                        self.assertIn(True, witnesses(spec, event, variant))
                        order, bindings = catalog(spec, variant)
                        view = []
                        for mode in MODES:
                            model = Mock(return_value={"label": "A"})
                            step = decide(order, Coordinator(model, BUDGET, [], 0), mode, 0)
                            if mode == "deterministic":
                                model.assert_not_called()
                            if mode == "llm":
                                self.assertGreaterEqual(step["options"], 2)
                            route = [bindings[k]["axis"] for k in step.get("route", [])]
                            view.append((route, model.call_args))
                        views.append(view)
                self.assertEqual(views[0], views[1])

    def test_controls(self) -> None:
        """Removing the opening body makes either outcome impossible."""
        for name in verify():
            for seed in (0, 1):
                with TemporaryDirectory() as tmp:
                    world = Path(tmp) / "world"
                    event = setup(CELLS / name, world, seed, True)
                    spec = json.loads((world / "cell.json").read_text())
                    self.assertEqual(set(witnesses(spec, event, seed)), {False})

    def test_inspection(self) -> None:
        """A latent classification must retain the same physical body."""
        spec = {"units": {"raw": "body"}, "goal": {"ready": 1}, "capabilities": []}
        order, _ = catalog(spec, 0)
        lots = {next(iter(order["stock"])): ["body"]}
        event = {"disable": [], "reclassify": {"from": "raw", "to": "ready"}}
        updated = reveal(order, {}, event, 0, lots)
        self.assertEqual(updated["stock"], order["goal"])
        self.assertEqual(list(lots.values()), [["body"]])
        with self.assertRaises(ValueError):
            reveal(updated, {}, event, 0, lots)

    @unittest.skipUnless(os.getenv("FORMA_TRANSFER_BINARY"), "needs native service")
    def test_physical_audit(self) -> None:
        """Reject incorrect physical provenance in native reports."""
        name = next(
            key
            for key in verify()
            if "goal" in json.loads((CELLS / key / "scenario.json").read_text())["events"][0]
        )
        with TemporaryDirectory() as tmp:
            root = Path(tmp)
            params = (name, 0, False, "deterministic")
            trial(root, Path(os.environ["FORMA_TRANSFER_BINARY"]).resolve(), Path("unused"), *params)
            row = evaluate(root, *params)
            self.assertTrue(row["revealed"])
            self.assertEqual(row["calls"], 0)
            dest = next(root.iterdir())
            path = dest / "report.json"
            report = json.loads(path.read_text())
            report["lots"] = {}
            path.write_text(json.dumps(report))
            with self.assertRaisesRegex(ValueError, "terminal evidence"):
                evaluate(root, *params)

    def test_direct(self) -> None:
        """Direct inference has immediate legality only, with distinct budget stops."""
        spec = {
            "units": {"raw": "body"},
            "goal": {"ready": 1},
            "capabilities": [
                {"axis": k, "machine": k, "inputs": {"raw": 1}, "outputs": {k: 1}} for k in ("spent", "ready")
            ],
        }
        order, _ = catalog(spec, 0)
        team = Coordinator(Mock(return_value={"label": "A"}), BUDGET, [], 0)
        with patch("uncertain_policy.distance", side_effect=AssertionError):
            self.assertEqual(decide(order, team, "llm", 0)["options"], 2)
        for mode in MODES:
            self.assertEqual(decide(order, team, mode, BUDGET)["status"], "exhausted")
        self.assertEqual(decide(order, team, "hybrid", 0)["options"], 1)
        self.assertEqual(team.calls, 1)


if __name__ == "__main__":
    unittest.main()
