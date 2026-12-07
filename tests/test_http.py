"""Actual TCP/process integration tests using the published Python interface."""
from __future__ import annotations

import concurrent.futures
import copy
import json
import os
from pathlib import Path
import queue
import socket
import subprocess
import sys
import threading
import unittest
from typing import Any
from urllib.error import HTTPError
from urllib.request import Request, build_opener, ProxyHandler

from forma_client import Client, ServiceError

ROOT = Path(__file__).resolve().parents[1]
BINARY = Path(os.environ.get("FORMA_SERVICE_BIN", ROOT / "target/debug/forma-service"))
FIXTURE = json.loads((ROOT / "fixtures/room-table.oi.json").read_text())


class HTTPTests(unittest.TestCase):
    """Own a real ephemeral-port service; never mutate any external running server."""

    @classmethod
    def setUpClass(cls) -> None:
        """Start the binary and wait for its explicit readiness line with a deadline."""
        cls.process = subprocess.Popen(
            [str(BINARY), "serve", "--port", "0", "--allow-origin", "http://localhost:5173"],
            stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True,
        )
        lines: queue.Queue[str] = queue.Queue()
        assert cls.process.stdout is not None
        threading.Thread(target=lambda: lines.put(cls.process.stdout.readline()), daemon=True).start()
        try:
            cls.endpoint = json.loads(lines.get(timeout=15))["endpoint"]
        except Exception:
            cls.process.kill()
            out, err = cls.process.communicate()
            raise RuntimeError(f"Service never became ready: {out} {err}")
        cls.a, cls.b = Client(cls.endpoint), Client(cls.endpoint)

    @classmethod
    def tearDownClass(cls) -> None:
        """Stop only the process started by this test suite."""
        cls.process.terminate()
        try:
            cls.process.communicate(timeout=5)
        except subprocess.TimeoutExpired:
            cls.process.kill()
            cls.process.communicate()

    def load(self, name: str) -> dict[str, Any]:
        """Load an independent scene for one test."""
        return self.a.load_oi(name, FIXTURE)

    def raw(
        self, path: str, *, method: str = "GET", data: bytes | None = None,
        headers: dict[str, str] | None = None,
    ) -> tuple[int, Any, dict[str, str]]:
        """Send a raw request for protocol rejection and CORS tests."""
        identity = self.a.health()["identity"]
        request = Request(self.endpoint + path, data=data, method=method, headers={
            "X-Forma-Workspace": identity["workspace_id"], "X-Forma-Session": identity["session_id"], **(headers or {})})
        try:
            response = build_opener(ProxyHandler({})).open(request, timeout=10)
        except HTTPError as error:
            response = error
        with response:
            body = response.read()
            return response.status, json.loads(body) if body else None, dict(response.headers)

    def test_health_and_shared_scene_edit_undo_redo(self) -> None:
        """Two independent clients observe the same committed revision and retries."""
        self.assertEqual(self.a.health()["status"], "ready")
        self.assertFalse(self.a.capabilities()["durable"])
        scene = self.load("shared")
        result = self.a.move("shared", "table-01", 0, (4, 0, 1), (0, 30, 0), command_id="move")
        self.assertEqual(self.b.snapshot("shared")["revision"], 1)
        with self.assertRaises(ServiceError) as caught:
            self.b.move("shared", "table-01", 0, (9, 0, 1), (0, 0, 0), command_id="stale")
        self.assertEqual((caught.exception.status, caught.exception.code, caught.exception.scene_revision), (409, "REVISION_CONFLICT", 1))
        self.a.undo("shared", 1, command_id="undo")
        retry = self.b.move("shared", "table-01", 0, (4, 0, 1), (0, 30, 0), command_id="move")
        self.assertEqual(retry["receipt"], result["receipt"])
        self.assertEqual(retry["scene_revision"], 2)
        self.assertEqual(self.b.snapshot("shared")["instances"], scene["instances"])
        self.a.redo("shared", 2, command_id="redo")
        self.assertEqual(self.b.snapshot("shared")["instances"][0]["transform"]["translation_m"], [4, 0, 1])
        self.assertIn("create_region", self.a.capabilities("shared")["capabilities"]["operations"])

    def test_global_and_scene_edit_capabilities_agree(self) -> None:
        """Discover grouping and all scene operations before issuing a command."""
        global_ops = self.a.capabilities()["operations"]
        self.assertIn("set_items", global_ops)
        self.assertIn("set_dependencies", global_ops)
        self.load("capability-contract")
        scene_ops = self.b.capabilities("capability-contract")["capabilities"]["operations"]
        self.assertEqual(global_ops, scene_ops)
        self.a.command("capability-contract", 0, {"operation": "set_items", "items": [
            {"id": "bench", "name": "Bench", "instance_ids": ["table-01"]}
        ]}, command_id="discover-and-group")
        self.assertEqual(self.b.snapshot("capability-contract")["items"][0]["id"], "bench")

    def test_concurrent_writers_have_one_winner(self) -> None:
        """Simultaneous same-revision writes cannot both commit."""
        self.load("race")
        def write(index: int) -> str:
            """Use independent HTTP connections to race two commands."""
            try:
                Client(self.endpoint).move("race", "table-01", 0, (index, 0, 0), (0, 0, 0), command_id=f"writer-{index}")
                return "ok"
            except ServiceError as error:
                return error.code
        with concurrent.futures.ThreadPoolExecutor(max_workers=2) as pool:
            results = list(pool.map(write, [4, 5]))
        self.assertCountEqual(results, ["ok", "REVISION_CONFLICT"])
        self.assertEqual(self.a.snapshot("race")["revision"], 1)

    def test_load_never_replaces_and_native_import(self) -> None:
        """Existing scene IDs retain state/history; snapshots can start a new scene."""
        original = self.load("load-once")
        self.a.move("load-once", "table-01", 0, (3, 0, 0), (0, 0, 0), command_id="x")
        with self.assertRaises(ServiceError) as caught:
            self.b.load_oi("load-once", FIXTURE)
        self.assertEqual(caught.exception.code, "SCENE_EXISTS")
        self.assertEqual(self.b.snapshot("load-once")["revision"], 1)
        original["id"] = "native"
        self.assertEqual(self.a.load_snapshot(original), original)

    def test_invalid_requests_do_not_mutate(self) -> None:
        """Malformed, unsupported, mismatched and invalid edits leave the snapshot intact."""
        before = self.load("invalid")
        for action in [
            {"operation": "delete_everything"},
            {"operation": "undo", "extra": True},
            {"operation": "set_instance_transform", "instance_id": "missing",
             "transform": {"translation_m": [0, 0, 0], "rotation_xyz_deg": [0, 0, 0]}},
        ]:
            with self.assertRaises(ServiceError):
                self.a.command("invalid", 0, action, command_id="bad")
        self.assertEqual(self.a.snapshot("invalid"), before)
        status, body, _ = self.raw("/v1/scenes", method="POST", data=b"{", headers={"Content-Type": "application/json"})
        self.assertEqual((status, body["error"]["code"]), (400, "JSON"))
        status, body, _ = self.raw("/v1/scenes", method="POST", data=b"{}", headers={"Content-Type": "text/plain"})
        self.assertEqual(status, 415)
        self.assertEqual(body["error"]["code"], "JSON")

    def test_missing_scene_and_transport_failure(self) -> None:
        """Missing scene and stopped/unreachable endpoint are distinguishable."""
        with self.assertRaises(ServiceError) as caught:
            self.a.snapshot("absent")
        self.assertEqual((caught.exception.status, caught.exception.code), (404, "SCENE_NOT_FOUND"))
        with socket.socket() as bound:
            bound.bind(("127.0.0.1", 0))
            endpoint = f"http://127.0.0.1:{bound.getsockname()[1]}"
            with self.assertRaises(ServiceError) as caught:
                Client(endpoint, timeout=1).health()
        self.assertEqual(caught.exception.code, "UNAVAILABLE")

    def test_cors_and_host_reject_before_mutation(self) -> None:
        """Only explicitly allowed browser origins can read or write."""
        status, _, headers = self.raw("/health", headers={"Origin": "http://localhost:5173"})
        self.assertEqual(status, 200)
        self.assertEqual(headers["access-control-allow-origin"], "http://localhost:5173")
        for origin in ["https://evil.example", "null", "http://localhost:5174"]:
            status, body, _ = self.raw("/v1/scenes", method="POST", data=b"{}", headers={"Origin": origin, "Content-Type": "application/json"})
            self.assertEqual((status, body["error"]["code"]), (403, "ORIGIN"))
        status, body, _ = self.raw("/health", headers={"Host": "evil.example"})
        self.assertEqual((status, body["error"]["code"]), (403, "HOST"))
        status, _, _ = self.raw("/v1/scenes", method="OPTIONS", headers={
            "Origin": "http://localhost:5173", "Access-Control-Request-Method": "POST",
            "Access-Control-Request-Headers": "Content-Type"})
        self.assertEqual(status, 204)
        status, _, _ = self.raw("/v1/scenes", method="OPTIONS", headers={
            "Origin": "http://localhost:5173", "Access-Control-Request-Method": "DELETE"})
        self.assertEqual(status, 403)

    def test_limits_and_protocol_fallbacks(self) -> None:
        """Body/entity limits and unknown routes produce structured errors."""
        status, body, _ = self.raw("/v1/scenes", method="POST", data=b" " * (8 * 1024 * 1024 + 1), headers={"Content-Type": "application/json"})
        self.assertEqual((status, body["error"]["code"]), (413, "BODY_LIMIT"))
        too_many = copy.deepcopy(FIXTURE)
        too_many["instances"] *= 4097
        with self.assertRaises(ServiceError) as caught:
            self.a.load_oi("oversized", too_many)
        self.assertEqual(caught.exception.code, "ENTITY_LIMIT")
        status, body, _ = self.raw("/unknown")
        self.assertEqual((status, body["error"]["code"]), (404, "NOT_FOUND"))
        status, body, _ = self.raw("/health", method="DELETE")
        self.assertEqual((status, body["error"]["code"]), (405, "METHOD"))

    def test_warehouse_instances_share_assets_and_authoritative_edits(self) -> None:
        """Repeated warehouse geometry exceeds the old limit without raising asset budgets."""
        fixture = copy.deepcopy(FIXTURE)
        template = fixture["instances"][0]
        fixture["instances"] = [dict(template, id=f"pallet-{index}", position=[index % 24, 0, index // 24]) for index in range(1200)]
        scene = self.a.load_oi("warehouse", fixture)
        self.assertEqual(len(scene["instances"]), 1200)
        self.assertEqual(len(scene["assets"]), 1)
        self.a.move("warehouse", "pallet-1199", 0, (3, 0, 4), (0, 0, 0), command_id="move-warehouse")
        observed = self.b.snapshot("warehouse")
        self.assertEqual(observed["revision"], 1)
        self.assertEqual(observed["instances"][-1]["transform"]["translation_m"], [3, 0, 4])
        oversized_assets = copy.deepcopy(FIXTURE)
        oversized_assets["assets"] *= 129
        with self.assertRaises(ServiceError) as caught:
            self.a.load_oi("too-many-assets", oversized_assets)
        self.assertEqual(caught.exception.code, "ENTITY_LIMIT")

    def test_mixed_process_cell_scene_generalizes(self) -> None:
        """Import a non-grid, mixed-asset process hall without warehouse conventions."""
        import hashlib
        import math

        fixture: dict[str, Any] = {
            "format": "astra.scene", "version": 1, "units": "m", "upAxis": "Y",
            "room": [90, 90, 8], "assets": [], "instances": [],
            "animation": {"duration": 3, "loop": False, "tracks": []},
        }
        # Synthetic metadata only: no claim of fabricated geometry or physical simulation.
        types = {"reactor": [1.2, 2.4, 1.2], "pump": [0.6, 0.5, 0.4],
                 "valve": [0.2, 0.3, 0.2], "sensor": [0.1, 0.15, 0.1]}
        for name, dimensions in types.items():
            digest = hashlib.sha256(json.dumps([name, dimensions]).encode()).hexdigest()
            fixture["assets"].append({
                "id": name, "name": name, "dimensions": dimensions,
                "source": {"kind": "generated", "generator": "oi-fixture",
                           "filename": name + ".json", "digest": digest},
            })
        # Sixteen radial workcells, each with 24 mixed placements; nonuniform heights/yaws.
        names = list(types)
        for cell in range(16):
            angle = 2 * math.pi * cell / 16
            for index in range(24):
                kind = names[(cell + index) % len(names)]
                radius = 12 + 0.9 * index
                fixture["instances"].append({
                    "id": f"cell-{cell}-{index}", "name": kind, "assetId": kind,
                    "position": [45 + radius * math.cos(angle), (index % 3) * 0.4,
                                 45 + radius * math.sin(angle)],
                    "rotation": [0, cell * 22.5, 0], "visible": index % 7 != 0,
                })
        scene = self.a.load_oi("mixed-process", fixture)
        self.assertEqual(len(scene["instances"]), 384)
        self.assertEqual(len(scene["assets"]), 4)
        self.assertEqual(scene["source_oi"], fixture)
        by_id = {item["id"]: item for item in scene["instances"]}
        for item in fixture["instances"]:
            actual = by_id[item["id"]]
            self.assertEqual(actual["asset_id"], item["assetId"])
            self.assertEqual(actual["visible"], item["visible"])
            for got, expected in zip(actual["transform"]["translation_m"], item["position"]):
                self.assertAlmostEqual(got, expected)
            self.assertEqual(actual["transform"]["rotation_xyz_deg"], item["rotation"])
        self.a.move("mixed-process", "cell-15-23", 0, (12, 1, 17), (0, 45, 0),
                    command_id="mixed-edit")
        observed = self.b.snapshot("mixed-process")
        self.assertEqual(observed["revision"], 1)
        changed = {item["id"]: item for item in observed["instances"]}
        expected = copy.deepcopy(by_id["cell-15-23"])
        expected["transform"] = {"translation_m": [12, 1, 17], "rotation_xyz_deg": [0, 45, 0]}
        by_id["cell-15-23"] = expected
        self.assertEqual(changed, by_id)
        self.assertEqual(observed["assets"], scene["assets"])
        self.b.undo("mixed-process", 1, command_id="mixed-undo")
        self.assertEqual(self.a.snapshot("mixed-process")["instances"], scene["instances"])
        invalid = copy.deepcopy(fixture)
        invalid["instances"][-1]["assetId"] = "missing-type"
        with self.assertRaises(ServiceError) as caught:
            self.a.load_oi("mixed-invalid", invalid)
        self.assertEqual(caught.exception.code, "REFERENCE")

    def test_asset_colors_round_trip_and_validate(self) -> None:
        """The authority retains explicit RGB and rejects invalid colors before committing."""
        scene = self.load("color-source")
        self.assertNotIn("color_rgb", scene["assets"][0])
        scene["id"] = "color-native"
        scene["assets"][0]["color_rgb"] = [0.8, 0.2, 0.05]
        loaded = self.a.load_snapshot(scene)
        self.assertEqual(loaded["assets"][0]["color_rgb"], [0.8, 0.2, 0.05])
        self.assertEqual(self.b.snapshot("color-native")["assets"][0]["color_rgb"], [0.8, 0.2, 0.05])
        for index, color in enumerate(([-0.1, 0, 0], [0, 1.1, 0], [0, 0], [0, 0, 0, 1])):
            invalid = copy.deepcopy(scene)
            invalid["id"] = f"invalid-color-{index}"
            invalid["assets"][0]["color_rgb"] = color
            with self.assertRaises(ServiceError):
                self.a.load_snapshot(invalid)

    def test_startup_errors_are_actionable(self) -> None:
        """Invalid origins and unavailable requested ports fail rather than claiming readiness."""
        result = subprocess.run([str(BINARY), "serve", "--allow-origin", "https://evil.example"],
                                capture_output=True, text=True, timeout=10)
        self.assertNotEqual(result.returncode, 0)
        self.assertEqual(result.stdout, "")
        with socket.socket() as bound:
            bound.bind(("127.0.0.1", 0))
            bound.listen()
            result = subprocess.run([str(BINARY), "serve", "--port", str(bound.getsockname()[1])],
                                    capture_output=True, text=True, timeout=10)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("--port 0", result.stderr)

    def test_serialized_region_workflow_through_http(self) -> None:
        """Replay every core operation through TCP and observe it from another client."""
        self.load("region-flow")
        commands = json.loads((ROOT / "fixtures/edit-commands.json").read_text())
        for command in commands:
            command["scene_id"] = "region-flow"
            result = self.a.submit(command)
            self.assertEqual(self.b.snapshot("region-flow")["revision"], result["scene_revision"])
        scene = self.b.snapshot("region-flow")
        self.assertEqual(scene["revision"], 5)
        self.assertEqual(scene["regions"][0]["size_xz_m"], [1, 0.5])
        self.assertEqual(scene["source_oi"], FIXTURE)

    def test_python_module_demo(self) -> None:
        """Execute the documented Python module against this running service."""
        result = subprocess.run(
            [sys.executable, "-m", "forma_client", "--endpoint", self.endpoint,
             "--fixture", str(ROOT / "fixtures/room-table.oi.json")],
            capture_output=True, text=True, timeout=15,
        )
        self.assertEqual(result.returncode, 0, result.stderr)
        output = json.loads(result.stdout)
        self.assertEqual(output["result"]["scene_revision"], 1)
        self.assertEqual(output["observed_pose"]["translation_m"], [3, 0, 1])

    def test_command_quota_preserves_successful_retries(self) -> None:
        """Bounding history must not turn a successful retry into another mutation."""
        self.load("quota")
        limit = self.a.capabilities()["max_commands_per_scene"]
        first = None
        for revision in range(limit):
            result = self.a.move("quota", "table-01", revision, (3, 0, 1), (0, 0, 0), command_id=f"q-{revision}")
            if revision == 0:
                first = result["receipt"]
        with self.assertRaises(ServiceError) as caught:
            self.a.undo("quota", limit, command_id="over-limit")
        self.assertEqual(caught.exception.code, "COMMAND_LIMIT")
        retry = self.b.move("quota", "table-01", 0, (3, 0, 1), (0, 0, 0), command_id="q-0")
        self.assertEqual(retry["receipt"], first)
        self.assertEqual(retry["scene_revision"], limit)


if __name__ == "__main__":
    unittest.main()
