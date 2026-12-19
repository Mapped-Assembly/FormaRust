"""Check public transfer contracts without model downloads or API credentials."""

from __future__ import annotations

import json
import os
import unittest
import xml.etree.ElementTree as ET
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest.mock import Mock

from run_transfer import LIMIT, snapshot, verify_travel
from servo_assembly import reachable, run
from team_objectives import Coordinator
from team_production import catalog, ready, select

ROOT = Path(__file__).resolve().parents[1] / "fixtures"
CASES = json.loads((ROOT / "production/trials.json").read_text())


class TransferTests(unittest.TestCase):
    """Use the same policy entry point on every manifest row."""

    def test_missing(self) -> None:
        """An omission removes the original body and makes the goal unreachable."""
        for item in CASES:
            with self.subTest(cell=item["cell"]), TemporaryDirectory() as tmp:
                source = ROOT / item["cell"]
                body = json.loads((source / "cell.json").read_text())["units"][item["omit"]]
                world = Path(tmp) / "world"
                snapshot(source, world, item["omit"])
                spec = json.loads((world / "cell.json").read_text())
                self.assertNotIn(item["omit"], spec["units"])
                self.assertNotIn(body, [e.get("name") for e in ET.parse(world / "cell.xml").iter("body")])
                outputs = set(spec["units"])
                for op in reachable(spec):
                    outputs.update(op["outputs"])
                self.assertFalse(outputs.issuperset(spec["goal"]))

    def test_contract(self) -> None:
        """Vary operation order without offering machine names to the policy."""
        for item in CASES:
            spec = json.loads((ROOT / item["cell"] / "cell.json").read_text())
            for seed in (0, 1):
                order, bindings = catalog(spec, seed)
                self.assertGreater(len(ready(order)), 1)
                model = Mock(return_value={"label": "A"})
                leader = Coordinator(model, LIMIT, [], 0)
                for _ in range(LIMIT + 1):
                    decision = select(order, bindings, leader, None)
                    if decision["status"] == "complete":
                        break
                    for op in spec["capabilities"]:
                        self.assertNotIn(op["axis"] + " by ", model.call_args.args[0])
                    order = order | {"stock": decision["expected"]}
                self.assertEqual(decision["status"], "complete")

    def test_displacement(self) -> None:
        """Reject an unchanged or non-finite body even with a declared completed lot."""
        for x in (0, float("nan")):
            frame = {"observation": {"objects": {"part": {"body_origin_scene_m": [x, 0, 0]}}}}
            with self.assertRaisesRegex(ValueError, "travel"):
                verify_travel({"initial": frame, "final_state": frame}, {"part": 1})

    @unittest.skipUnless(os.getenv("FORMA_TRANSFER_BINARY"), "requires native service")
    def test_native(self) -> None:
        """Smoke-test contacts and replay with a deterministic offline test double."""
        for item in CASES:
            with self.subTest(cell=item["cell"]), TemporaryDirectory() as tmp:
                model = Mock(return_value={"label": "A"})
                report = run(
                    Path(os.environ["FORMA_TRANSFER_BINARY"]).resolve(),
                    ROOT / item["cell"],
                    Path(tmp),
                    production_model=model,
                    call_limit=LIMIT,
                )
                self.assertTrue(report["passed"], report["failure"])
                self.assertTrue(report["replay"]["passed"])
                self.assertGreater(model.call_count, 0)


if __name__ == "__main__":
    unittest.main()
