"""Real installed OpenForma integration; enabled explicitly with FORMA_OPENFORMA_PYTHON."""
from __future__ import annotations
import copy
import hashlib
import json
import os
from pathlib import Path
import queue
import shutil
import importlib.util
import subprocess
import tempfile
import threading
import time
import unittest
from typing import Any
from forma_client import Client
from test_http import BINARY

PYTHON = os.environ.get("FORMA_OPENFORMA_PYTHON")
SPEC = json.loads((Path(__file__).resolve().parents[1] / "fixtures/authoring/table.json").read_text())


@unittest.skipUnless(PYTHON, "Set FORMA_OPENFORMA_PYTHON to the installed adapter environment")
class InstalledAuthoringTests(unittest.TestCase):
    """Drive the real Rust executor, isolated Python worker and native CAD kernel."""
    def setUp(self) -> None:
        """Create independent durable job and asset roots."""
        self.temp = tempfile.TemporaryDirectory()
        self.root = Path(self.temp.name)
        self.start()

    def start(self, *, python: str | None = None, timeout: int = 60) -> None:
        """Start the service outside all source checkouts and wait for readiness."""
        self.process = subprocess.Popen([str(BINARY), "serve", "--data-dir", str(self.root / "data"), "--openforma-python", python or PYTHON, "--asset-workspace", str(self.root / "workspace"), "--authoring-timeout", str(timeout)], cwd=self.root, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
        lines: queue.Queue[str] = queue.Queue()
        assert self.process.stdout
        threading.Thread(target=lambda: lines.put(self.process.stdout.readline()), daemon=True).start()
        try:
            self.client = Client(json.loads(lines.get(timeout=15))["endpoint"])
        except Exception:
            self.process.kill(); out, err = self.process.communicate()
            raise RuntimeError(f"Service not ready: {out} {err}")

    def stop(self) -> None:
        """Request shutdown, which also reaps the owned worker process."""
        self.process.terminate(); self.process.communicate(timeout=15)

    def tearDown(self) -> None:
        """Release all test-owned resources."""
        self.stop(); self.temp.cleanup()

    def request(self, job_id: str, *, base: dict[str, Any] | None = None, spec: dict[str, Any] | None = None) -> dict[str, Any]:
        """Build a shared job request with a complete declarative design."""
        return {"job_version": "1", "job_id": job_id, "scene_id": "room", "expected_scene_revision": 0,
                "scope": {"kind": "replace", "instance_ids": ["table"]} if base else {"kind": "insert", "instance_id": "table"},
                "request": {"operation": "edit" if base else "generate", **({"base": base} if base else {}),
                            "input": {"kind": "declarative", "specification": spec or SPEC}}}

    def wait(self, job_id: str) -> dict[str, Any]:
        """Wait for a terminal outcome without inventing success from elapsed time."""
        end = time.monotonic() + 90
        while time.monotonic() < end:
            job = self.client.job(job_id)
            if job["state"]["status"] in {"succeeded", "failed", "cancelled"}:
                return job
            time.sleep(.05)
        self.fail("Authoring job did not finish")

    def test_installed_table_edit_and_restart_keep_exact_geometry_and_versions(self) -> None:
        """Real native generation/edit preserves v0 bytes and durable successful receipts."""
        self.assertTrue(self.client.capabilities()["asset_jobs"]["executor_available"])
        payload = self.request("generate")
        self.client.submit_job(payload); first = self.wait("generate")
        self.assertEqual(first["state"]["status"], "succeeded", first)
        result = first["state"]["result"]
        manifest_path = self.root / "workspace" / result["manifest_path"]
        manifest = json.loads(manifest_path.read_text())
        original = {p.name: hashlib.sha256(p.read_bytes()).hexdigest() for p in manifest_path.parent.iterdir()}
        changed = copy.deepcopy(SPEC); changed["operations"][0]["size"]["x_mm"] = 1600
        self.client.submit_job(self.request("edit", base=result["asset"], spec=changed)); edited = self.wait("edit")
        self.assertEqual(edited["state"]["status"], "succeeded", edited)
        next_result = edited["state"]["result"]
        updated = json.loads((self.root / "workspace" / next_result["manifest_path"]).read_text())
        self.assertEqual((result["asset"]["version"], next_result["asset"]["version"]), (0, 1))
        self.assertEqual(result["asset"]["asset_id"], next_result["asset"]["asset_id"])
        self.assertEqual({p.name: hashlib.sha256(p.read_bytes()).hexdigest() for p in manifest_path.parent.iterdir()}, original)
        self.assertAlmostEqual(manifest["geometry"]["dimensions_xyz_mm"][0], 1200, places=4)
        self.assertAlmostEqual(updated["geometry"]["dimensions_xyz_mm"][0], 1600, places=4)
        self.assertGreater(updated["geometry"]["volume_mm3"], manifest["geometry"]["volume_mm3"])
        self.assertEqual(updated["base"], result["asset"])
        self.assertEqual(edited["state"]["application"], {"status": "pending"})
        self.assertEqual(self.client.submit_job(payload), first)
        self.stop(); self.start()
        self.assertEqual(self.client.submit_job(payload), first)
        self.assertEqual(self.client.job("edit"), edited)
        self.assertFalse((manifest_path.parent.parent / "v2").exists())

    def test_invalid_provider_missing_base_and_native_failure_are_job_failures(self) -> None:
        """No unsupported request is silently replaced with a hardcoded fixture."""
        invalid = self.request("invalid", spec={"schema_id": "unknown", "operations": []})
        prompt = self.request("prompt"); prompt["request"]["input"] = {"kind": "prompt", "text": "Make a table"}
        missing = self.request("missing", base={"asset_id": "absent", "version": 0})
        empty = self.request("empty", spec={"schema_id": "forma.solid-asset/1", "operations": [SPEC["operations"][0], {**SPEC["operations"][0], "operation": "cut"}]})
        for payload, code in [(invalid, "INPUT_INVALID"), (prompt, "PROVIDER_UNAVAILABLE"), (missing, "ARTIFACT_IO"), (empty, "AUTHORING_FAILED")]:
            self.client.submit_job(payload); job = self.wait(payload["job_id"])
            self.assertEqual(job["state"]["status"], "failed", job)
            self.assertEqual(job["state"]["error"]["code"], code, job)
            self.assertNotIn("result", job["state"])

    def test_missing_interpreter_maps_to_dependency_failure(self) -> None:
        """A broken runtime path is visible through the same job failure interface."""
        self.stop(); self.start(python=str(self.root / "missing-python"))
        self.client.submit_job(self.request("missing-runtime")); job = self.wait("missing-runtime")
        self.assertEqual(job["state"]["error"]["code"], "DEPENDENCY_MISSING")

    def test_missing_openforma_package_reports_dependency_failure(self) -> None:
        """An isolated interpreter with only the bridge installed cannot fake CAD output."""
        self.stop()
        isolated = self.root / "without-openforma"
        subprocess.run([PYTHON, "-m", "venv", "--without-pip", str(isolated)], check=True)
        python = str(isolated / "bin/python")
        site = Path(subprocess.check_output([python, "-c", "import sysconfig;print(sysconfig.get_paths()['purelib'])"], text=True).strip())
        package = importlib.util.find_spec("forma_client")
        assert package and package.submodule_search_locations
        shutil.copytree(package.submodule_search_locations[0], site / "forma_client")
        self.start(python=python)
        self.client.submit_job(self.request("missing-package")); job = self.wait("missing-package")
        self.assertEqual(job["state"]["error"]["code"], "DEPENDENCY_MISSING", job)

    def test_worker_timeout_and_invalid_protocol_fail_closed(self) -> None:
        """Fault injection checks subprocess bounds separately from real CAD API tests."""
        for number, source, code in [
            (0, "import time; time.sleep(30)", "AUTHORING_TIMEOUT"),
            (1, "print('x' * 100000)", "ADAPTER_PROTOCOL"),
            (2, 'print(\'{"result":{"asset":{"asset_id":"fake","version":0},"manifest_path":"../escape","source_digest":"test"}}\')', "ADAPTER_PROTOCOL"),
        ]:
            self.stop()
            worker = self.root / f"fault-worker-{number}"
            worker.write_text(f"#!{PYTHON}\n{source}\n")
            worker.chmod(0o700)
            self.start(python=str(worker), timeout=1)
            job_id = f"fault-{number}"
            self.client.submit_job(self.request(job_id)); job = self.wait(job_id)
            self.assertEqual(job["state"]["error"]["code"], code, job)
            self.assertNotIn("result", job["state"])

    def test_running_cancellation_is_terminal_and_never_publishes_a_result(self) -> None:
        """Cancel a genuinely dispatched installed worker, then verify persistence across restart."""
        payload = self.request("cancel")
        self.client.submit_job(payload)
        end = time.monotonic() + 10
        while self.client.job("cancel")["state"]["status"] == "queued" and time.monotonic() < end:
            time.sleep(.005)
        self.assertEqual(self.client.job("cancel")["state"]["status"], "running")
        cancelled = self.client.cancel_job("cancel")
        self.assertEqual(cancelled["state"], {"status": "cancelled"})
        self.stop(); self.start()
        self.assertEqual(self.client.submit_job(payload), cancelled)

    def test_generated_geometry_publication_and_selected_edit(self) -> None:
        """Publish real OCCT artifacts, pin two instances, then replace only the selected one."""
        from test_http import FIXTURE
        self.client.load_oi('room', FIXTURE)
        self.client.submit_job(self.request('generate'))
        generated = self.wait('generate')
        self.assertEqual(generated['state']['status'], 'succeeded', generated)
        result = generated['state']['result']
        instance = {'id': 'table', 'name': 'Generated table', 'asset_id': result['asset']['asset_id'], 'asset_version': 0, 'cloud_version_id': None, 'parent_id': None, 'transform': {'translation_m': [2, 0, 1], 'rotation_xyz_deg': [0, 30, 0]}, 'visible': True}
        insert = {'command_id': 'publish-generated', 'expected_scene_revision': 0, 'source': {'kind': 'job', 'job_id': 'generate'}, 'placement': {'kind': 'insert', 'instance': instance}}
        receipt = self.client.publish('room', insert)
        self.assertEqual(self.client.publish('room', insert), receipt)
        second = copy.deepcopy(insert); second['command_id'] = 'second'; second['expected_scene_revision'] = 1; second['source'] = {'kind': 'registered', 'asset': result['asset']}; second['placement']['instance']['id'] = 'second'
        self.client.publish('room', second)
        changed = copy.deepcopy(SPEC); changed['operations'][0]['size']['x_mm'] = 1600
        request = self.request('edit', base=result['asset'], spec=changed); request['expected_scene_revision'] = 2
        self.client.submit_job(request); edited = self.wait('edit')
        self.assertEqual(edited['state']['status'], 'succeeded', edited)
        self.client.publish('room', {'command_id': 'publish-edit', 'expected_scene_revision': 2, 'source': {'kind': 'job', 'job_id': 'edit'}, 'placement': {'kind': 'replace', 'instance_ids': ['table'], 'base': result['asset']}})
        scene = self.client.snapshot('room')
        instances = {i['id']: i for i in scene['instances']}
        self.assertEqual((instances['table']['asset_version'], instances['second']['asset_version']), (1, 0))
        self.assertEqual(instances['table']['transform'], instance['transform'])
        versions = {a['filesystem_version']: a for a in scene['assets'] if a['id'] == result['asset']['asset_id']}
        self.assertAlmostEqual(versions[0]['dimensions_xyz_m'][0], 1.2)
        self.assertAlmostEqual(versions[1]['dimensions_xyz_m'][0], 1.6)
        self.assertEqual(self.client.job('edit')['state']['application'], {'status': 'applied', 'scene_revision': 3})
        # Reopen a real two-version publication after restarting the service.
        self.client.command('room', 3, {'operation': 'create_region', 'region': {
            'id': 'fixture-zone', 'name': 'Fixture zone', 'parent_id': 'table',
            'transform': {'translation_m': [0, .1, 0], 'rotation_xyz_deg': [0, 0, 0]},
            'size_xz_m': [1, 1]}}, command_id='attach-zone')
        self.client.save('room', 4)
        expected = self.client.snapshot('room')
        self.stop()
        self.start()
        self.assertEqual(self.client.open_saved('room'), expected)
        self.assertEqual({a['asset']['version']: a['status']
                          for a in self.client.scene_artifact_status('room')['assets']},
                         {0: 'resolved', 1: 'resolved'})
        self.assertEqual(self.client.submit_job(request), self.client.job('edit'))
        self.assertEqual(self.client.publish('room', insert)['receipt'], receipt['receipt'])
        self.assertEqual(self.client.snapshot('room'), expected)

