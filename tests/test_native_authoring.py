"""Run #184 through the native job executor, scene publisher and durable resolver."""
from __future__ import annotations

import hashlib
import json
import math
import os
from pathlib import Path
import queue
import subprocess
import sys
import tempfile
import threading
import time
from typing import Any
import unittest
from urllib.request import ProxyHandler, build_opener

from forma_client import Client, ServiceError
from test_http import BINARY, FIXTURE, ROOT

Record = dict[str, Any]
CASES = json.loads((ROOT / "fixtures/cad175/cases.json").read_bytes())


class NativeAuthoringTests(unittest.TestCase):
    """Use a clean service process without an interpreter, installed CAD packages or PATH."""

    def setUp(self) -> None:
        """Allocate a private durable scene store and workspace."""
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.workspace = self.root / "workspace"
        self.start()
        self.client.load_oi("room", FIXTURE)

    def start(self) -> None:
        """Start only the Rust executable and wait for its readiness receipt."""
        process = subprocess.Popen(
            [BINARY.resolve(), "serve", "--data-dir", self.root / "data",
             "--asset-workspace", self.workspace], cwd=self.root,
            env={**os.environ, "PATH": "", "PYTHONPATH": ""},
            stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
        self.process = process
        self.addCleanup(self.stop, process)
        lines: queue.Queue[str] = queue.Queue()
        assert process.stdout
        threading.Thread(target=lambda: lines.put(process.stdout.readline()), daemon=True).start()
        line = lines.get(timeout=15)
        if not line:
            self.fail(process.communicate(timeout=5)[1])
        self.endpoint = json.loads(line)["endpoint"]
        self.client = Client(self.endpoint)

    @staticmethod
    def stop(process: subprocess.Popen[str]) -> None:
        """Reap a test-owned service before restarting or deleting its workspace."""
        if process.poll() is None:
            process.terminate()
            process.communicate(timeout=15)

    def job(self, name: str, spec: Record, base: Record | None = None,
            *, success: bool = True) -> Record:
        """Submit a full replacement declaration and verify idempotent terminal delivery."""
        request = {
            "job_version": "1", "job_id": name, "scene_id": "room",
            "expected_scene_revision": self.client.snapshot("room")["revision"],
            "scope": ({"kind": "replace", "instance_ids": ["plate"]} if base else
                      {"kind": "insert", "instance_id": "plate"}),
            "request": {"operation": "edit" if base else "generate",
                        **({"base": base} if base else {}),
                        "input": {"kind": "declarative", "specification": spec}}}
        job = self.client.submit_job(request)
        deadline = time.monotonic() + 30
        while job["state"]["status"] in {"queued", "running"}:
            self.assertLess(time.monotonic(), deadline, job)
            time.sleep(.025)
            job = self.client.job(name)
        self.assertEqual(job["state"]["status"], "succeeded" if success else "failed", job)
        self.assertEqual(self.client.submit_job(request), job)
        return job["state"].get("result", {})

    def verify(self, result: Record, version: int, parent: Record | None) -> dict[str, bytes]:
        """Check every byte against its pins and the analytic plate dimensions."""
        folder = (self.workspace / result["manifest_path"]).parent
        files = {p.name: p.read_bytes() for p in folder.iterdir()}
        self.assertEqual(set(files), {"manifest.json", "specification.json", "model.tree.json",
                                     "model.step", "model.stl"})
        manifest = json.loads(files["manifest.json"])
        self.assertEqual(result["source_digest"], "sha256:" + hashlib.sha256(files["manifest.json"]).hexdigest())
        self.assertEqual(manifest["schema_id"], "forma.authored-asset/2")
        self.assertEqual(manifest["asset"], result["asset"])
        self.assertEqual(manifest["asset"]["version"], version)
        self.assertEqual(manifest["base"], parent and parent["asset"])
        self.assertEqual(manifest["provenance"]["base_digest"], parent and parent["source_digest"])
        self.assertEqual(manifest["provenance"]["job_id"], f"plate{version}")
        self.assertEqual(manifest["provenance"]["author"], "forma-solid")
        self.assertEqual(manifest["material"], "aluminum")
        self.assertEqual(json.loads(files["specification.json"])["material"], "aluminum")
        nodes = json.loads(files["model.tree.json"])["nodes"]
        self.assertEqual([node["id"] for node in nodes], list(range(1, 9)))
        self.assertTrue(all(node["material"] == "aluminum" for node in nodes))
        geo = manifest["geometry"]
        self.assertEqual(geo["solid_count"], 1)
        self.assertEqual(geo["dimensions_xyz_mm"], [100, 60, 12])
        self.assertAlmostEqual(geo["volume_mm3"], CASES[f"plate_v{version}"]["volume_mm3"], places=6)
        self.assertEqual({f["path"] for f in manifest["files"]}, set(files) - {"manifest.json"})
        for item in manifest["files"]:
            data = files[item["path"]]
            self.assertEqual(item["bytes"], len(data))
            self.assertEqual(item["sha256"], hashlib.sha256(data).hexdigest())
        return files

    def test_geometry_publication(self) -> None:
        """Publish every geometry family and reject a self-intersecting revision."""
        controls = json.loads((ROOT / "fixtures/cad175/geometry.json").read_bytes())
        spec = {"schema_id": "forma.solid-asset/1", "material": "aluminum",
                "geometry": {"origin": [1, 2, 3], "axis": [0, 0, 1]}}
        parent = None
        for i, (name, operation) in enumerate(controls.items()):
            spec["geometry"]["operation"] = operation
            result = self.job(name.replace("_", ""), spec, parent)
            self.assertEqual(result["asset"]["version"], i)
            folder = (self.workspace / result["manifest_path"]).parent
            self.assertEqual(json.loads((folder / "specification.json").read_bytes()), spec)
            self.assertTrue((folder / "model.step").read_bytes().startswith(b"ISO-10303-21"))
            parent = result["asset"]
        spec["geometry"]["operation"] = dict(controls["torus"], minor_radius=8)
        self.job("invalidtorus", spec, parent, success=False)
        self.assertFalse((folder.parent / f"v{len(controls)}").exists())

    def test_edit_older_pending_pin(self) -> None:
        """Allocate above the highest existing version while preserving the named parent."""
        spec = CASES["plate_v0"]["spec"]
        first = self.job("plate0", dict(spec, material="aluminum"))
        second = self.job("plate1", CASES["plate_v1"]["spec"], first["asset"])
        prior = self.verify(second, 1, first)
        branch = self.job("branch", dict(spec, material="steel"), first["asset"])
        self.assertEqual(branch["asset"], dict(first["asset"], version=2))
        manifest = json.loads((self.workspace / branch["manifest_path"]).read_bytes())
        self.assertEqual(manifest["base"], first["asset"])
        self.assertEqual(manifest["provenance"]["base_digest"], first["source_digest"])
        self.assertEqual(manifest["material"], "steel")
        self.assertEqual(self.verify(second, 1, first), prior)
        self.assertEqual(self.client.snapshot("room")["revision"], 0)
        self.job("missing", spec, dict(first["asset"], version=3), success=False)
        self.job("unsafe", spec, {"asset_id": "../escape", "version": 0}, success=False)
        self.assertFalse((self.workspace / "escape").exists())

    def simulate(self, scene: Record, result: Record, files: dict[str, bytes]) -> Record:
        """Compare the installed engine with an independent analytic spring solution."""
        process = subprocess.run(
            [BINARY.resolve(), "asset-slide", self.workspace, "plate"],
            cwd=self.root, input=json.dumps(scene), capture_output=True, text=True, timeout=60,
            env={**os.environ, "PATH": "", "PYTHONPATH": ""})
        self.assertEqual(process.returncode, 0, process.stderr)
        report = json.loads(process.stdout)
        self.assertEqual(report["pin"], result)
        self.assertEqual(report["engine"], "4.1.0")
        self.assertEqual(report["step_sha256"], hashlib.sha256(files["model.step"]).hexdigest())
        volume = CASES[f"plate_v{result['asset']['version']}"]["volume_mm3"]
        mass = volume * 2700e-9
        self.assertAlmostEqual(report["volume_mm3"], volume, delta=1e-6)
        self.assertAlmostEqual(report["mass_kg"], mass, delta=1e-12)
        omega = math.sqrt(10 / mass)
        self.assertEqual([s["tick"] for s in report["samples"]], [50, 100, 150, 200])
        for sample in report["samples"]:
            phase = omega * sample["tick"] / 1000
            self.assertAlmostEqual(sample["position_mm"], 10 * (1 - math.cos(phase)), delta=1e-6)
            self.assertAlmostEqual(sample["velocity_mm_s"], 10 * omega * math.sin(phase), delta=1e-6)
        return report

    def reopen_and_simulate(self, result: Record, files: dict[str, bytes]) -> Record:
        """Export the selected STEP, restart, then measure the saved instance from disk."""
        asset = result["asset"]
        url = (f"{self.endpoint}/v1/scenes/room/assets/{asset['asset_id']}"
               f"/versions/{asset['version']}/step")
        with build_opener(ProxyHandler({})).open(url, timeout=10) as response:
            self.assertEqual(response.read(), files["model.step"])
        snapshot = self.client.snapshot("room")
        self.stop(self.process)
        self.start()
        reopened = self.client.open_saved("room")
        self.assertEqual(reopened, snapshot)
        return self.simulate(reopened, result, files)

    def test_plate_publication(self) -> None:
        """Deepen the pocket, reject bad edits, reopen both versions and revert."""
        first = self.job("plate0", dict(CASES["plate_v0"]["spec"], material="aluminum"))
        old = self.verify(first, 0, None)
        asset_id = first["asset"]["asset_id"]
        instance = {"id": "plate", "name": "Plate", "asset_id": asset_id, "asset_version": 0,
                    "cloud_version_id": None, "parent_id": None, "visible": True,
                    "transform": {"translation_m": [2, 0, 3], "rotation_xyz_deg": [0, 37, 0]}}
        self.client.publish("room", {"command_id": "insert", "expected_scene_revision": 0,
                                    "source": {"kind": "job", "job_id": "plate0"},
                                    "placement": {"kind": "insert", "instance": instance}})
        evidence = os.environ.get("FORMA_ASSET_SLIDE_REPORT")
        if evidence:
            baseline = self.reopen_and_simulate(first, old)
        before = self.client.snapshot("room")
        second = self.job("plate1", CASES["plate_v1"]["spec"], first["asset"])
        self.assertEqual(second["asset"]["asset_id"], asset_id)
        new = self.verify(second, 1, first)
        for name in ("model.step", "model.stl", "model.tree.json"):
            self.assertNotEqual(old[name], new[name])
        edit = {"command_id": "deepen", "expected_scene_revision": 1,
                "source": {"kind": "job", "job_id": "plate1"},
                "placement": {"kind": "replace", "instance_ids": ["plate"], "base": first["asset"]}}
        folder = (self.workspace / second["manifest_path"]).parent
        step = folder / "model.step"
        step.write_bytes(b"corrupt")
        with self.assertRaises(ServiceError) as error:
            self.client.publish("room", edit)
        self.assertEqual(error.exception.code, "ARTIFACT_INVALID")
        self.assertEqual(self.client.snapshot("room"), before)
        step.write_bytes(new["model.step"])
        self.client.publish("room", edit)
        accepted = self.client.snapshot("room")
        self.assertEqual(accepted["revision"], 2)
        stock = CASES["plate_v0"]["spec"]["operations"][0]
        self.job("empty", {"schema_id": "forma.solid-asset/1",
                           "operations": [stock, dict(stock, operation="cut")]},
                 second["asset"], success=False)
        for name in ("engraving", "sphere"):
            self.job(name, CASES[name]["spec"], second["asset"], success=False)
        step.write_bytes(b"invalid base")
        self.job("broken", CASES["plate_v0"]["spec"], second["asset"], success=False)
        step.write_bytes(new["model.step"])
        self.assertEqual({p.name for p in folder.parent.iterdir()}, {"v0", "v1"})
        self.assertEqual(self.client.snapshot("room"), accepted)
        self.stop(self.process)
        self.start()
        self.assertEqual(self.client.open_saved("room"), accepted)
        report = self.client.scene_artifact_status("room")
        self.assertEqual({a["asset"]["version"]: a["status"] for a in report["assets"]},
                         {0: "resolved", 1: "resolved"})
        for version, files in enumerate((old, new)):
            for kind, name in (("step", "model.step"), ("tree", "model.tree.json"),
                               ("preview", "model.stl"), ("specification", "specification.json")):
                url = f"{self.endpoint}/v1/scenes/room/assets/{asset_id}/versions/{version}/{kind}"
                with build_opener(ProxyHandler({})).open(url, timeout=5) as response:
                    self.assertEqual(response.read(), files[name])
        if evidence:
            reopened = self.client.snapshot("room")
            # Substitute the valid older STEP while retaining the edited version's pin.
            step.write_bytes(old["model.step"])
            try:
                rejected = subprocess.run(
                    [BINARY.resolve(), "asset-slide", self.workspace, "plate"],
                    input=json.dumps(reopened), cwd=self.root, capture_output=True, text=True, timeout=60)
                self.assertNotEqual(rejected.returncode, 0)
                self.assertIn("Artifact length or digest mismatch", rejected.stderr)
                self.assertFalse(rejected.stdout)
            finally:
                step.write_bytes(new["model.step"])
            edited = self.reopen_and_simulate(second, new)
            self.assertAlmostEqual(baseline["mass_kg"] - edited["mass_kg"], 0.000864, delta=1e-12)
            self.assertGreater(edited["samples"][-1]["position_mm"], baseline["samples"][-1]["position_mm"])
        self.client.publish("room", {"command_id": "revert", "expected_scene_revision": 2,
                                    "source": {"kind": "registered", "asset": first["asset"]},
                                    "placement": {**edit["placement"], "base": second["asset"]}})
        self.assertEqual(self.client.snapshot("room")["instances"], before["instances"])
        self.assertEqual(self.verify(first, 0, None), old)
        self.assertEqual(self.verify(second, 1, first), new)
        if evidence:
            restored = self.reopen_and_simulate(first, old)
            self.assertEqual(restored, baseline)
            Path(evidence).write_text(json.dumps({
                "platform": sys.platform, "baseline": baseline, "edited": edited,
                "stale_step_rejected": True, "rollback_identical": True,
            }, indent=2) + "\n", encoding="utf-8")
