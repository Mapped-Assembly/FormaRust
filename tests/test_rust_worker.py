"""Exercise opt-in dispatch through the installed FormaRust authoring worker."""
from __future__ import annotations

import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from typing import Any


@unittest.skipUnless(os.environ.get("FORMA_CAD_BACKEND") == "rust", "Requires the Rust authoring environment")
class RustWorkerTests(unittest.TestCase):
    """Exercise a real native binary with the matching OpenForma migration build."""

    def test_worker(self) -> None:
        """Generate and edit through the isolated worker, then reject an unsupported edit."""
        with tempfile.TemporaryDirectory() as root:
            def submit(height: int, base: dict[str, Any] | None = None, labels: bool = False) -> dict[str, Any]:
                """Send a single declarative job using the service's subprocess protocol."""
                spec = {"schema_id": "forma.solid-asset/1", "operations": [
                    {"shape": "box", "size": {"x_mm": 10, "y_mm": 20, "z_mm": height}, "axis_labels": labels}
                ]}
                if labels:
                    spec["operations"].append({"shape": "box", "size": {"x_mm": 1, "y_mm": 1, "z_mm": 1}})
                job = {
                    "job_id": f"box-{height}", "scene_id": "demo", "expected_scene_revision": 0,
                    "scope": {"kind": "insert", "instance_id": "part"} if not base else
                             {"kind": "replace", "instance_ids": ["part"]},
                    "request": {"operation": "edit" if base else "generate", "base": base,
                                "input": {"kind": "declarative", "specification": spec}},
                }
                response = subprocess.run(
                    [sys.executable, "-I", "-m", "forma_client.authoring", "--workspace", root],
                    input=json.dumps(job), capture_output=True, text=True, check=True, timeout=60,
                )
                return json.loads(response.stdout)

            first = submit(3)["result"]
            second = submit(6, first["asset"])["result"]
            self.assertEqual(first["asset"]["asset_id"], second["asset"]["asset_id"])
            for index, result in enumerate([first, second]):
                manifest = json.loads((Path(root) / result["manifest_path"]).read_text())
                self.assertEqual(manifest["provenance"]["backend"], "rust")
                self.assertEqual(manifest["asset"]["version"], index)
                self.assertAlmostEqual(manifest["geometry"]["volume_mm3"], 600*(index+1))
            self.assertEqual(submit(9, second["asset"], True)["error"]["code"], "INPUT_INVALID")
            self.assertFalse((Path(root) / "assets" / first["asset"]["asset_id"] / "v2").exists())


if __name__ == "__main__":
    unittest.main()
