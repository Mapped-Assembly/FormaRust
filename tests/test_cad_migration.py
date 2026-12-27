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
