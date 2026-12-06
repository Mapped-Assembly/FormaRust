"""Real-process durable restart and failure preservation tests."""
from __future__ import annotations
import json
from pathlib import Path
import subprocess
import tempfile
import unittest
from typing import Any
from forma_client import Client, ServiceError
from test_http import BINARY, FIXTURE


class PersistenceTests(unittest.TestCase):
    """Exercise disk failures against an isolated data directory."""
    def setUp(self) -> None:
        """Allocate a private store and start its owner."""
        self.temp = tempfile.TemporaryDirectory()
        self.root = Path(self.temp.name)
        self.start()

    def start(self) -> None:
        """Start a real service; startup failure returns EOF rather than hanging."""
        self.process = subprocess.Popen([str(BINARY), "serve", "--data-dir", str(self.root)], stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
        assert self.process.stdout
        self.client = Client(json.loads(self.process.stdout.readline())["endpoint"])

    def stop(self) -> None:
        """Stop the test's service and close pipes."""
        self.process.terminate()
        self.process.communicate(timeout=5)

    def tearDown(self) -> None:
        """Release processes and temporary disk state."""
        self.stop()
        self.temp.cleanup()

    def test_asset_color_survives_save_and_restart(self) -> None:
        """Scene appearance remains authoritative across durable reopen."""
        scene = self.client.load_oi("color-source", FIXTURE)
        scene["id"] = "colored"
        scene["assets"][0]["color_rgb"] = [0.7, 0.15, 0.03]
        self.client.load_snapshot(scene)
        self.client.save("colored", 0)
        self.stop()
        self.start()
        self.assertEqual(self.client.open_saved("colored")["assets"][0]["color_rgb"], [0.7, 0.15, 0.03])

    def test_restart_preserves_full_scene_and_clears_history(self) -> None:
        """Edits, source geometry, IDs and versions survive a fresh process byte-for-byte."""
        self.client.load_oi("restart", FIXTURE)
        self.client.move("restart", "table-01", 0, (2, 0, 3), (0, 45, 0), command_id="move")
        region: dict[str, Any] = {"id":"zone", "name":"zone", "parent_id":"table-01", "transform":{"translation_m":[0,.1,0],"rotation_xyz_deg":[0,20,0]}, "size_xz_m":[2,3]}
        self.client.command("restart", 1, {"operation":"create_region", "region":region}, command_id="zone")
        expected = self.client.snapshot("restart")
        self.assertEqual(self.client.save("restart", 2)["saved_revision"], 2)
        self.stop()
        self.start()
        self.assertEqual(self.client.open_saved("restart"), expected)
        with self.assertRaises(ServiceError) as caught:
            self.client.undo("restart", 2, command_id="undo")
        self.assertEqual(caught.exception.code, "NOTHING_TO_UNDO")
        with self.assertRaises(ServiceError):
            self.client.open_saved("restart")
        self.assertEqual(self.client.snapshot("restart"), expected)

    def test_item_inventory_survives_restart(self) -> None:
        """Presentation membership persists without changing component identities or poses."""
        before = self.client.load_oi("items", FIXTURE)
        self.client.command("items", 0, {"operation": "set_items", "items": [
            {"id": "table-item", "name": "table_1", "instance_ids": ["table-01"]}
        ]}, command_id="group")
        expected = self.client.snapshot("items")
        self.assertEqual(expected["instances"], before["instances"])
        self.client.save("items", 1)
        self.stop()
        self.start()
        self.assertEqual(self.client.open_saved("items"), expected)

    def test_failed_write_stale_save_and_corrupt_load_preserve_state(self) -> None:
        """Disk write failure and invalid load cannot replace good bytes or live state."""
        scene = self.client.load_oi("safe", FIXTURE)
        self.client.save("safe", 0)
        path = self.root / (b"safe".hex()+".json")
        original = path.read_bytes()
        path.with_suffix(".tmp").mkdir()
        with self.assertRaises(ServiceError):
            self.client.save("safe", 0)
        self.assertEqual(path.read_bytes(), original)
        with self.assertRaises(ServiceError) as caught:
            self.client.save("safe", 99)
        self.assertEqual(caught.exception.code, "REVISION_CONFLICT")
        path.write_text('{"schema_version":"invalid"}')
        with self.assertRaises(ServiceError):
            self.client.open_saved("safe")
        self.assertEqual(self.client.snapshot("safe"), scene)
        path.write_bytes(original)

    def test_second_owner_is_rejected_and_paths_cannot_escape(self) -> None:
        """OS file locks prevent two writers; user IDs never become filesystem paths."""
        result = subprocess.run([str(BINARY), "serve", "--data-dir", str(self.root)], capture_output=True, text=True, timeout=10)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("already in use", result.stderr)
        self.client.load_oi("../escape", FIXTURE)
        self.client.save("../escape", 0)
        self.assertTrue((self.root / (b"../escape".hex()+".json")).exists())

    def test_restart_rejects_cached_import_without_publication_history(self) -> None:
        """A stale UI/Python cache cannot replace an ordinary saved scene after restart."""
        stale = self.client.load_oi("authority", FIXTURE)
        self.client.move("authority", "table-01", 0, (2, 0, 3), (0, 0, 0), command_id="move")
        expected = self.client.snapshot("authority")
        self.client.save("authority", 1)
        path = self.root / (b"authority".hex() + ".json")
        saved = path.read_bytes()
        self.stop()
        self.start()
        for load in (
            lambda: self.client.load_snapshot(stale),
            lambda: self.client.load_oi("authority", FIXTURE),
        ):
            with self.assertRaises(ServiceError) as caught:
                load()
            self.assertEqual(caught.exception.code, "REVISION_CONFLICT")
            self.assertEqual(path.read_bytes(), saved)
        self.assertEqual(self.client.open_saved("authority"), expected)

    def test_import_compares_content_not_only_revision(self) -> None:
        """Forging the saved revision cannot bless different contents; exact copies work."""
        scene = self.client.load_oi("identity", FIXTURE)
        self.client.save("identity", 0)
        self.stop()
        self.start()
        changed = json.loads(json.dumps(scene))
        changed["instances"][0]["transform"]["translation_m"][0] += 1
        with self.assertRaises(ServiceError) as caught:
            self.client.load_snapshot(changed)
        self.assertEqual(caught.exception.code, "REVISION_CONFLICT")
        self.assertEqual(self.client.load_snapshot(scene), scene)
        changed["id"] = "explicit-copy"
        self.assertEqual(self.client.load_snapshot(changed), changed)

    def test_corrupt_saved_scene_cannot_be_replaced_by_client_cache(self) -> None:
        """Corrupt durable state fails closed rather than being treated as absent."""
        stale = self.client.load_oi("corrupt", FIXTURE)
        self.client.save("corrupt", 0)
        self.stop()
        path = self.root / (b"corrupt".hex() + ".json")
        path.write_text("corrupt")
        self.start()
        with self.assertRaises(ServiceError) as caught:
            self.client.load_snapshot(stale)
        self.assertEqual(caught.exception.code, "STORAGE")
        self.assertEqual(path.read_text(), "corrupt")
