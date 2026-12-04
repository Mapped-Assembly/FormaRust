"""Asset-job protocol, crash recovery and failed-write integration tests over real TCP."""
from __future__ import annotations

import concurrent.futures
import json
from pathlib import Path
import queue
import subprocess
import tempfile
import threading
import unittest
from typing import Any

from forma_client import Client, ServiceError
from test_http import BINARY, FIXTURE


def request(job_id: str = "table-job") -> dict[str, Any]:
    """Return a supported declarative generation request with explicit scene scope."""
    return {"job_version": "1", "job_id": job_id, "scene_id": "room", "expected_scene_revision": 0,
            "scope": {"kind": "insert", "instance_id": "generated-table"},
            "request": {"operation": "generate", "input": {"kind": "declarative", "specification": {"type": "table", "width_m": 2}}}}


class JobHTTPTests(unittest.TestCase):
    """Own a real service and durable directory for each independently tested scenario."""
    def setUp(self) -> None:
        """Allocate storage and start the authoritative job service."""
        self.temp = tempfile.TemporaryDirectory()
        self.root = Path(self.temp.name)
        self.start()

    def start(self, *, durable: bool = True) -> None:
        """Wait for explicit readiness with a deadline, reporting startup errors."""
        self.process = subprocess.Popen([str(BINARY), "serve", *(["--data-dir", str(self.root)] if durable else [])], stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
        lines: queue.Queue[str] = queue.Queue()
        assert self.process.stdout
        threading.Thread(target=lambda: lines.put(self.process.stdout.readline()), daemon=True).start()
        try:
            self.endpoint = json.loads(lines.get(timeout=15))["endpoint"]
        except Exception:
            self.process.kill()
            out, err = self.process.communicate()
            raise RuntimeError(f"No readiness: {out} {err}")
        self.client = Client(self.endpoint)

    def stop(self) -> None:
        """Stop only the test-owned service process."""
        self.process.terminate()
        self.process.communicate(timeout=5)

    def tearDown(self) -> None:
        """Release process and temporary storage even after assertion failure."""
        self.stop()
        self.temp.cleanup()

    def test_manual_and_agent_clients_share_retry_identity_without_scene_changes(self) -> None:
        """Both callers use the same endpoints; accepting a job does not edit a scene."""
        original = self.client.load_oi("room", FIXTURE)
        agent = Client(self.endpoint)
        job = self.client.submit_job(request())
        self.assertEqual(job["state"], {"status": "queued"})
        self.assertEqual(agent.submit_job(request()), job)
        self.assertEqual(agent.job("table-job"), job)
        self.assertEqual(agent.snapshot("room"), original)
        caps = self.client.capabilities()["asset_jobs"]
        self.assertTrue(caps["durable"])
        self.assertFalse(caps["executor_available"])
        changed = request(); changed["expected_scene_revision"] = 1
        with self.assertRaises(ServiceError) as caught:
            agent.submit_job(changed)
        self.assertEqual((caught.exception.code, caught.exception.status), ("JOB_ID_REUSED", 409))
        cancelled = agent.cancel_job("table-job")
        self.assertEqual(cancelled["state"], {"status": "cancelled"})
        self.assertEqual(self.client.cancel_job("table-job"), cancelled)
        self.assertEqual(self.client.submit_job(request()), cancelled)
        with self.assertRaises(ServiceError) as caught:
            self.client.job("missing")
        self.assertEqual((caught.exception.code, caught.exception.status), ("JOB_NOT_FOUND", 404))

    def test_unsupported_requests_and_unpinned_edits_fail_before_queueing(self) -> None:
        """Invalid schemas/operations and missing base versions never reserve an ID."""
        cases = []
        for field, value in [("job_version", "99"), ("request", {"operation": "shell", "command": "x"}), ("request", {"operation": "edit", "input": {"kind": "prompt", "text": "wider"}})]:
            bad = request(); bad[field] = value; cases.append(bad)
        bad = request(); bad["unexpected"] = True; cases.append(bad)
        for bad in cases:
            with self.assertRaises(ServiceError):
                self.client.submit_job(bad)
            with self.assertRaises(ServiceError) as caught:
                self.client.job("table-job")
            self.assertEqual(caught.exception.code, "JOB_NOT_FOUND")
        oversized = request(); oversized["request"]["input"] = {"kind": "prompt", "text": "x" * 65536}
        with self.assertRaises(ServiceError) as caught:
            self.client.submit_job(oversized)
        self.assertEqual((caught.exception.code, caught.exception.status), ("BODY_LIMIT", 413))
        edit = request(); edit["scope"] = {"kind": "replace", "instance_ids": ["table-01"]}
        edit["request"] = {"operation": "edit", "base": {"asset_id": "table", "version": 0}, "input": {"kind": "prompt", "text": "Make the tabletop wider"}}
        self.assertEqual(self.client.submit_job(edit)["request"], edit)

    def test_concurrent_conflicting_submissions_have_one_winner(self) -> None:
        """The service lock serializes competing payloads under the same retry ID."""
        def submit(revision: int) -> str:
            """Return the accepted or rejected result of one concurrent caller."""
            payload = request(); payload["expected_scene_revision"] = revision
            try:
                Client(self.endpoint).submit_job(payload)
                return "accepted"
            except ServiceError as error:
                return error.code
        with concurrent.futures.ThreadPoolExecutor(max_workers=2) as pool:
            results = list(pool.map(submit, [0, 1]))
        self.assertCountEqual(results, ["accepted", "JOB_ID_REUSED"])

    def test_restart_retains_completed_cancelled_and_interrupted_outcomes(self) -> None:
        """Recovery consumes persisted executor states without inventing a scene commit."""
        queued = self.client.submit_job(request("queued"))
        self.client.submit_job(request("cancelled")); cancelled = self.client.cancel_job("cancelled")
        self.stop()
        ledger = json.loads((self.root / "jobs.json").read_text())
        authored = {"request": request("completed"), "state": {"status": "succeeded", "result": {"asset": {"asset_id": "asset", "version": 0}, "manifest_path": "assets/asset/v0/manifest.json", "source_digest": "test-executor-digest"}, "application": {"status": "blocked", "error": {"code": "REVISION_CONFLICT", "path": "scene", "message": "Scene changed", "retryable": True}}}}
        running = {"request": request("interrupted"), "state": {"status": "running", "progress": 40}}
        ledger["jobs"].extend([authored, running])
        (self.root / "jobs.json").write_text(json.dumps(ledger))
        self.start()
        self.assertEqual(self.client.submit_job(request("queued")), queued)
        self.assertEqual(self.client.submit_job(request("cancelled")), cancelled)
        self.assertEqual(self.client.submit_job(request("completed")), authored)
        interrupted = self.client.submit_job(request("interrupted"))
        self.assertEqual(interrupted["state"]["error"]["code"], "INTERRUPTED")
        with self.assertRaises(ServiceError) as caught:
            self.client.cancel_job("completed")
        self.assertEqual(caught.exception.code, "JOB_TRANSITION")
        # Recovery itself is persisted before readiness, so another restart is stable.
        self.stop(); self.start()
        self.assertEqual(self.client.job("interrupted"), interrupted)
        self.assertEqual(self.client.job("completed"), authored)

    def test_failed_journal_write_preserves_disk_and_requires_recovery(self) -> None:
        """A failed mutation cannot be acknowledged or followed by divergent writes."""
        job = self.client.submit_job(request())
        path = self.root / "jobs.json"
        original = path.read_bytes()
        (self.root / "jobs.tmp").mkdir()
        with self.assertRaises(ServiceError) as caught:
            self.client.cancel_job("table-job")
        self.assertEqual(caught.exception.code, "JOB_STORAGE")
        self.assertEqual(path.read_bytes(), original)
        with self.assertRaises(ServiceError) as caught:
            self.client.submit_job(request("another"))
        self.assertEqual(caught.exception.code, "JOB_RECOVERY_REQUIRED")
        with self.assertRaises(ServiceError):
            self.client.job("table-job")
        self.stop(); (self.root / "jobs.tmp").rmdir(); self.start()
        self.assertEqual(self.client.submit_job(request()), job)
        self.assertEqual(self.client.cancel_job("table-job")["state"]["status"], "cancelled")

    def test_corrupt_ledger_aborts_startup_without_resetting_it(self) -> None:
        """Malformed durable state is never silently replaced by an empty ledger."""
        self.stop()
        path = self.root / "jobs.json"; path.write_text('{"job_version":"99","jobs":[]}')
        original = path.read_bytes()
        result = subprocess.run([str(BINARY), "serve", "--data-dir", str(self.root)], capture_output=True, text=True, timeout=10)
        self.assertNotEqual(result.returncode, 0)
        self.assertNotIn('"status":"ready"', result.stdout)
        self.assertEqual(path.read_bytes(), original)

    def test_memory_mode_is_explicit_and_does_not_create_a_ledger(self) -> None:
        """No data directory means accepted jobs are intentionally session-only."""
        self.stop(); self.start(durable=False)
        self.assertFalse(self.client.capabilities()["asset_jobs"]["durable"])
        self.client.submit_job(request())
        self.assertFalse((self.root / "jobs.json").exists())
