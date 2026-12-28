"""Regression checks for inventory drift and migration audit failures."""
from __future__ import annotations

import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "scripts"))
import audit_cad_migration as audit  # noqa: E402


class MigrationTest(unittest.TestCase):
    """Ensure that missing evidence cannot silently turn into a pass."""

    def test_dependency_drift(self) -> None:
        """Include new sources, changed pins and legacy binaries, excluding test data."""
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            subprocess.run(["git", "init", "-q"], cwd=root, check=True)
            (root / "tests").mkdir()
            (root / "tests/helper.py").write_text("import OCP\n")
            path = root / "client.py"
            path.write_text("import cadquery as cq\n")
            old = audit.scan(root)
            self.assertEqual(list(old), ["client.py"])
            roles = {"adapter": {"client.py": audit.fingerprint(old["client.py"])}}
            path.write_text("\nimport cadquery as cq\n")
            self.assertEqual(audit.compare_sites(roles, audit.scan(root)), [])
            path.write_text("import cadquery as cq\nfrom OCP import Bnd\n")
            (root / "loader.py").write_text("importlib.import_module('opencad')\n")
            (root / "formacad-0.2.5.whl").touch()
            changes = audit.compare_sites(roles, audit.scan(root))
            self.assertEqual(len(changes), 3)
            path.unlink()
            self.assertIn("Missing dependency evidence: client.py",
                          audit.compare_sites(roles, audit.scan(root)))

    def test_operation_coverage(self) -> None:
        """Reject unmapped operations, bogus statuses and mismatched probe types."""
        sources = audit.load("sources.json")
        cases = audit.load("cases.json")
        for row in (None, ["partial", "box", "invalid"], ["exact", None, "untested"],
                    ["exact", "table", "unrelated"], ["exact", "sphere", "rejected"], ["approximate", "unknown", "absent"]):
            ops = audit.load("operations.json")
            if row is None:
                del ops["create_box"]
            else:
                ops["create_box"] = row
            with self.subTest(row=row), self.assertRaises(ValueError):
                audit.check_operations(sources, ops, cases)
        with self.assertRaises(ValueError):
            json.loads('{"op":1,"op":2}', object_pairs_hook=audit.unique)

    def test_decisions(self) -> None:
        """Keep preview and retired exceptions separate from outstanding work."""
        operations = audit.load("operations.json")
        decisions = audit.dispositions(operations, audit.load("dispositions.json"))
        self.assertEqual(len(decisions), 4)
        self.assertEqual(sum(row["decision"] == "native_required" for row in decisions.values()), 0)
        self.assertEqual(decisions["export_stl"]["decision"], "preview_only")
        self.assertEqual(operations["cad_mujoco.mesh_collision"][:2], ["exact", "physics"])
        self.assertEqual(decisions["local_authoring.execute_model_py"]["decision"], "retire")

    def test_strict_gate(self) -> None:
        """Passing fixture probes alone cannot clear the outstanding native contracts."""
        def passed(_bins: object, case: dict, _table: bytes) -> dict:
            """Supply only the cross-version measurements consumed by the gate."""
            return {"geometry": {"volume_mm3": case.get("volume_mm3")}, "sha256": {}}

        with patch.object(audit, "build", return_value={}), patch.object(audit, "probe", passed):
            report = audit.audit(None, True)
        self.assertTrue(report["audit_passed"], report["errors"])
        self.assertTrue(report["passed"])
        self.assertTrue(report["retirement_ready"])
        self.assertEqual(report["review_required"], [])
        # Reintroduce a missing capability and verify that strict mode still blocks.
        pending = {"cad_generation.hardware_ir": {"decision": "native_required"}}
        with patch.object(audit, "build", return_value={}), patch.object(audit, "probe", passed), \
                patch.object(audit, "dispositions", return_value=pending):
            report = audit.audit(None, True)
        self.assertFalse(report["passed"])
        self.assertFalse(report["retirement_ready"])
        self.assertIn("cad_generation.hardware_ir", report["review_required"])
        self.assertNotIn("export_stl", report["review_required"])
        self.assertNotIn("kernel.get_native_shape", report["review_required"])

    def test_policy_drift(self) -> None:
        """Reject omissions, double counting, missing migrations and new exemptions."""
        operations = audit.load("operations.json")
        operations["cad_generation.hardware_ir"] = ["unsupported", None, "pending"]
        for fault in ("missing", "duplicate", "exact", "retire", "preview", "blank", "mismatch"):
            policy = audit.load("dispositions.json")
            groups = policy["native_required"]
            rows = groups["generators"] = {"cad_generation.hardware_ir": "pending"}
            if fault == "missing":
                del rows["cad_generation.hardware_ir"]
            elif fault == "duplicate":
                groups["geometry"] = {"cad_generation.hardware_ir": "Also here"}
            elif fault == "exact":
                rows["create_box"] = "Already covered"
            elif fault in ("retire", "preview"):
                bucket = policy["retire" if fault == "retire" else "preview_only"]
                bucket["cad_generation.hardware_ir"] = {"reason": "skip", "migration": rows.pop("cad_generation.hardware_ir")}
            elif fault == "blank":
                policy["retire"]["kernel.get_native_shape"]["migration"] = " "
            else:
                operations = {**operations, "export_stl": ["unsupported", None, "no exporter"]}
            with self.subTest(fault=fault), self.assertRaises(ValueError):
                audit.dispositions(operations, policy)

    def test_rejection_must_be_clean(self) -> None:
        """Reject a worker that reports the expected error but leaks a partial file."""
        def dirty(*args: object, **kwargs: object) -> subprocess.CompletedProcess[bytes]:
            """Emulate a failed worker after an incorrect publication."""
            (Path(str(kwargs["cwd"])) / "model.step").touch()
            return subprocess.CompletedProcess([], 1, b"", b"axis_labels")

        with patch.object(audit.subprocess, "run", side_effect=dirty):
            with self.assertRaisesRegex(ValueError, "clean rejection"):
                audit.probe({"forma-solid": Path("unused")}, audit.load("cases.json")["engraving"], b"")

    def test_pinned_inputs(self) -> None:
        """Detect a modified analytic fixture before starting a compiler."""
        with tempfile.TemporaryDirectory() as folder:
            data = Path(folder)
            for name in ("cases.json", "sources.json", "operations.json", "dependencies.json"):
                (data / name).write_bytes((audit.DATA / name).read_bytes())
            cases = audit.load("cases.json")
            cases["plate_v1"]["volume_mm3"] += 1
            (data / "cases.json").write_text(json.dumps(cases))
            with patch.object(audit, "DATA", data), self.assertRaisesRegex(ValueError, "Case drift"):
                audit.audit(None, False)


if __name__ == "__main__":
    unittest.main()
