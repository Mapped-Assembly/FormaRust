"""Check installer records against the exact archives used by clean CI."""
import hashlib
import io
import json
from pathlib import Path
import sys
import tarfile
import tempfile
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "scripts"))
from stage_release import stage  # noqa: E402


class ReleaseTests(unittest.TestCase):
    """Exercise both platform layouts and stale acceptance evidence."""

    def test_manifest(self) -> None:
        """Check versioned URLs, wheel selection and rejection after replacement."""
        for platform, name in (("linux-x86_64", "workspace.json"),
                               ("windows-x86_64", "workspace-windows-x86_64.json")):
            with self.subTest(platform=platform), tempfile.TemporaryDirectory() as tmp:
                wheel = "forma_rust_client-0.3.0-py3-none-any.whl"
                build = {"forma_version": "0.3.0", "protocol": "1",
                         "workspace_launcher": {"python": "3.12", "platform": platform},
                         "python_client": {"version": "0.3.0", "sha256": hashlib.sha256(b"wheel").hexdigest()},
                         "runtime": {"forma_revision": "tested"}}
                path = Path(tmp) / f"forma-workspace-{platform}.tar.gz"
                with tarfile.open(path, "w:gz") as package:
                    for key, data in (("manifest.json", json.dumps(build).encode()), ("wheels/"+wheel, b"wheel")):
                        info = tarfile.TarInfo("forma-demo/"+key)
                        info.size = len(data)
                        package.addfile(info, io.BytesIO(data))
                digest = hashlib.sha256(path.read_bytes()).hexdigest()
                receipt = path.with_suffix(".asset-slide.json")
                receipt.write_text(json.dumps({"revision": "other", "archive_sha256": digest}))
                with self.assertRaises(ValueError):
                    stage(path)
                receipt.write_text(json.dumps({"revision": "tested", "archive_sha256": digest}))
                result = stage(path)
                self.assertEqual(result.name, name)
                record = json.loads(result.read_bytes())
                self.assertEqual(record["sha256"], digest)
                self.assertTrue(record["url"].endswith("/v0.3.0/"+path.name))
                self.assertEqual(path.with_name(wheel).exists(), platform == "linux-x86_64")
                path.write_bytes(b"changed")
                with self.assertRaises(ValueError):
                    stage(path)
