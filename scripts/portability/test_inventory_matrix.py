"""Exercise positive and negative matrix qualification without a browser build."""

from __future__ import annotations

import hashlib
import json
import unittest
from copy import deepcopy
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest.mock import patch

from inventory_matrix import BROWSER, TRACES, extend, metadata, stage
from run import BASELINE

from evidence import Record, markdown, matrix


class InventoryMatrixTests(unittest.TestCase):
    """Require complete candidate evidence while keeping release results immutable."""

    def setUp(self) -> None:
        """Construct small, independently pinned traces."""
        passed = {
            "scene-edit-reopen": [h for h in BASELINE["hosts"] if h != "python-local"],
            "advisory-planning": ["native"],
            "eco-water-tracer": ["native", "python-http"],
        }
        self.report: Record = {
            "candidate": "abc",
            "baseline": BASELINE,
            "matrix": matrix(BASELINE, passed),
            "passed": passed,
            "platform": "test",
            "command": "run",
            "evidence_url": "local",
        }
        self.results: Record = {}
        pins = {}
        for name, winner in (
            ("contention", "west"),
            ("warehouse", "express"),
            ("shift-mill", "a"),
            ("shift-warehouse", "b"),
        ):
            hosts = ["native", "node", "studio"]
            trace = [{"after": {"revision": 1, "receipts": [winner]}}]
            self.results[name] = {
                "hosts": hosts,
                "winners": dict.fromkeys(hosts, winner),
                "chromium": "test",
                "abortedStudioWrite": True,
                "trace": trace,
            }
            pins[name] = hashlib.sha256(
                json.dumps(trace, sort_keys=True, separators=(",", ":")).encode()
            ).hexdigest()
        self.enterContext(patch.dict(TRACES, pins))

    def test_candidate_only(self) -> None:
        """Verify all cases without crediting frozen npm or workspace payloads."""
        original = deepcopy(self.report["matrix"])
        extend(self.report, {"candidate": "abc", "results": self.results})
        self.assertEqual(original, self.report["baseline_matrix"])
        result = self.report["matrix"]
        self.assertEqual((result["verified"], result["declared"]), (5, 70))
        row = result["rows"]["inventory-scheduling"]
        self.assertTrue(all(row[k] == "blocked" for k in BASELINE["hosts"]))
        self.assertEqual(row["candidate-node"], "experimental")
        self.assertEqual(row["candidate-native"], "verified")
        self.assertEqual(row["candidate-studio"], "verified")
        self.assertIn("warehouse matched", markdown(self.report))

    def test_incomplete_or_changed(self) -> None:
        """Withhold all three cells on a missing case, host, abort or changed receipt."""
        original = deepcopy(self.report)
        for fault in ("missing", "shift", "host", "abort", "receipt", "revision"):
            with self.subTest(fault=fault):
                results = deepcopy(self.results)
                case = results["warehouse"]
                if fault == "missing":
                    del results["contention"]
                elif fault == "shift":
                    del results["shift-warehouse"]
                elif fault == "host":
                    case["hosts"].pop()
                elif fault == "abort":
                    case["abortedStudioWrite"] = False
                elif fault == "receipt":
                    case["trace"][0]["after"]["receipts"].clear()
                with self.assertRaises(ValueError):
                    extend(
                        self.report,
                        {
                            "candidate": "old" if fault == "revision" else "abc",
                            "results": results,
                        },
                    )
                self.assertEqual(self.report, original)

    def test_kit_identity(self) -> None:
        """Reject a wrong revision or an altered payload of the same size."""
        with TemporaryDirectory() as tmp:
            root = Path(tmp)
            for name in BROWSER:
                (root / name).parent.mkdir(parents=True, exist_ok=True)
                (root / name).write_bytes(b"abc")
            manifest = {
                "candidate": "abc",
                "files": {n: metadata(root / n) for n in BROWSER},
            }
            (root / "manifest.json").write_text(json.dumps(manifest), encoding="utf-8")
            with self.assertRaisesRegex(ValueError, "revision"):
                stage(root, root / "consumer", "old")
            (root / BROWSER[-1]).write_bytes(b"xyz")
            with self.assertRaisesRegex(ValueError, "payload"):
                stage(root, root / "consumer", "abc")
