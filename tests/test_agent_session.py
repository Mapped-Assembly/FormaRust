"""Offline HTTP integration against a recorded Goose failure and the real evaluator."""
from __future__ import annotations

import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import time
import unittest
from typing import Any

from forma_client import Client, ServiceError

ROOT = Path(__file__).resolve().parents[1]
BASE = "/v1/agent/sessions"


@unittest.skipUnless(os.name == "posix" and shutil.which("gzip"), "POSIX replay harness")
class AgentSessionTest(unittest.TestCase):
    """Exercise the service process without a provider, network access or a model key."""

    def test_session(self) -> None:
        """Reject stale or conflicting writers, cancel, restart and independently score."""
        with tempfile.TemporaryDirectory() as tmp:
            trial = Path(tmp)
            source = ROOT / "evidence/embodied-p5/fixtures/5108"
            (trial / "fixture").mkdir()
            for name in ("machine-package.json", "observation.json", "goal.json", "objective.txt"):
                folder = trial / "fixture" if name.endswith(("package.json", "observation.json")) else trial
                shutil.copy(source / name, folder / name)
            runner = trial / "replay"
            runner.write_text("""#!/bin/sh
set -eu
if test "${FORMA_AGENT_SETTLED_START:-}" = 1; then
    test "$1" = --settled-session
else
    test "$1" = --session
fi
test -s "$5"
if test "$FORMA_AGENT_PROVIDER" = openrouter; then
    test "$FORMA_REASONING_MODEL" = org/test
    test -z "${OPENAI_API_KEY:-}"
fi
echo '{"event":"message","value":"private-provider-data"}' >> "$FORMA_SESSION_JOURNAL"
if mkdir "$FORMA_AGENT_TRIAL/first" 2>/dev/null; then
    echo '{"event":"native_request","command":{"op":"observe"}}' >> "$FORMA_SESSION_JOURNAL"
    while ! test -f "$FORMA_AGENT_CONTROL/control-1.json"; do sleep .05; done
    echo '{"event":"control","sequence":1,"action":"pause","paused":true}' >> "$FORMA_SESSION_JOURNAL"
    while ! test -f "$FORMA_AGENT_CONTROL/control-2.json"; do sleep .05; done
    echo '{"event":"control","sequence":2,"action":"revise","paused":true,"objective":"new"}' >> "$FORMA_SESSION_JOURNAL"
    exec sleep 30
fi
if test -f "$FORMA_AGENT_TRIAL/fault.jsonl"; then
    cat "$FORMA_AGENT_TRIAL/fault.jsonl" >> "$FORMA_SESSION_JOURNAL"
else
    gzip -dc "$ARCHIVE/journal.jsonl.gz" >> "$FORMA_SESSION_JOURNAL"
fi
gzip -dc "$ARCHIVE/session.stdout.gz"
exit 1
""")
            runner.chmod(0o700)
            env = dict(os.environ, FORMA_AGENT_TRIAL=tmp, FORMA_AGENT_RUNNER=str(runner),
                       FORMA_AGENT_EVALUATOR=str(ROOT / "scripts/evaluate-embodied-session.py"),
                       ARCHIVE=str(ROOT / "evidence/embodied-p5.6/live-A/5108"),
                       OPENAI_API_KEY="offline-secret", FORMA_REASONING_MODEL="offline",
                       FORMA_AGENT_HISTORY=str(trial / "history"), FORMA_OPENAI_MODELS="offline",
                       OPENROUTER_API_KEY="second-secret", FORMA_OPENROUTER_MODELS="org/test")
            env.pop("FORMA_INFERENCE_ALLOCATION_USD", None)
            binary = os.environ.get("FORMA_SERVICE_BIN", ROOT / "target/debug/forma-service")
            with subprocess.Popen([binary, "serve"], env=env, stdout=subprocess.PIPE, text=True) as service:
                try:
                    assert service.stdout
                    client = Client(json.loads(service.stdout.readline())["endpoint"])
                    machine = client._request("POST", "/v1/agent/machine", {})
                    request = {key: machine[key] for key in ("scene_id", "revision", "objective")}
                    self.assertEqual(machine["choices"], [{"provider": "openai", "model": "offline"},
                                                          {"provider": "openrouter", "model": "org/test"}])
                    for invalid in (dict(request, revision=100), dict(request, runner="/tmp/x"),
                                    dict(request, provider="openrouter", model="offline"),
                                    dict(request, provider="fake", model="org/test")):
                        with self.assertRaises(ServiceError):
                            client._request("POST", BASE, invalid)
                    run = client._request("POST", BASE, request)
                    path = BASE + "/" + run["session_id"]
                    first = self.wait_for(client, path, "running", 2)
                    self.assertEqual(first["events"][1], {"tool": "observe", "action": None})
                    with self.assertRaisesRegex(ServiceError, "AGENT_SESSION"):
                        client.undo(request["scene_id"], request["revision"], command_id="conflict")
                    with self.assertRaisesRegex(ServiceError, "AGENT_SESSION"):
                        client._request("POST", BASE, request)
                    control = path + "/control"
                    pause = {"action": "pause", "sequence": 1}
                    for invalid in (dict(pause, action="resume"), dict(pause, sequence=2),
                                    dict(pause, action="revise", text="new")):
                        with self.assertRaisesRegex(ServiceError, "AGENT_SESSION"):
                            client._request("POST", control, invalid)
                    queued = client._request("POST", control, pause)
                    self.assertEqual(queued["pending"], "pause")
                    paused = self.wait_for(client, path, "paused", 4)
                    self.assertIsNone(paused["pending"])
                    with self.assertRaisesRegex(ServiceError, "AGENT_SESSION"):
                        client._request("POST", control, pause)
                    with self.assertRaisesRegex(ServiceError, "AGENT_SESSION"):
                        client.undo(request["scene_id"], request["revision"], command_id="paused")
                    client._request("POST", control, {"action": "revise", "sequence": 2, "text": "new"})
                    revised = self.wait_for(client, path, "paused", 6)
                    self.assertEqual(revised["events"][-1]["objective"], "new")
                    client._request("POST", path + "/cancel", {})
                    self.wait_for(client, path, "cancelled", 2)
                    second = client._request("POST", BASE, {**request, **machine["choices"][1]})
                    path = BASE + "/" + second["session_id"]
                    result = self.wait_for(client, path, "failed", 2)
                    self.assertEqual(result["evaluation"]["source"], "independent_trace_evaluation")
                    self.assertIn("released", result["evaluation"]["failures"])
                    self.assertNotIn("private-provider-data", json.dumps(result))
                    self.assertTrue(any(e.get("observation") for e in result["events"]))
                    self.assertEqual(client._request("GET", path + "?after=" + str(result["cursor"]))["events"], [])
                    diagnostic = dict(code="penetration_limit", action_id="close_gripper",
                                      fault_revision=11, last_valid_revision=10, sample_time_s=1.1,
                                      last_valid_time_s=1.0, private="private-provider-data",
                                      penetration=dict(limit_mm=3, measured_max_mm=3.01,
                                                       violating_pairs=[dict(geometry_pair=["block", "table"],
                                                                             normal_force_n=15)]))
                    entries = [
                        {"event": "native_response", "reply": {"ok": True, "result": {
                            "status": "closure_declined", "closure_preview": {
                                "status": "predicted_physical_fault", "fault_diagnostic": diagnostic}}}},
                        {"event": "native_response", "reply": {"ok": True, "result": {
                            "feedback_valid": False, "observation": {"time_s": 1.1},
                            "recorded_observations": [{"time_s": 0.98}],
                            "receipt": {"status": "faulted", "fault_diagnostic": diagnostic}}}},
                        {"event": "native_request", "command": {"op": "observe"}},
                        {"event": "native_response", "reply": {"ok": False, "error": "unavailable"}},
                        {"event": "outcome", "failure": "provider_error"},
                    ]
                    (trial / "fault.jsonl").write_text("".join(json.dumps(e) + "\n" for e in entries))
                    third = client._request("POST", BASE, request)
                    fault = self.wait_for(client, BASE + "/" + third["session_id"], "failed", 3)
                    self.assertEqual(fault["failure"], "physical_fault")
                    self.assertEqual(fault["fault"]["geometry_pair"], ["block", "table"])
                    self.assertEqual(fault["events"][1]["declined"], "predicted_physical_fault")
                    self.assertNotIn("fault", fault["events"][1])
                    self.assertEqual(fault["events"][-1]["observation"], {"time_s": 0.98})
                    self.assertEqual(fault["events"][-1]["fault"], fault["fault"])
                    self.assertEqual(fault["evaluation"], result["evaluation"])
                    self.assertNotIn("private-provider-data", json.dumps(fault))
                finally:
                    service.terminate()
                    service.wait(timeout=8)
            with subprocess.Popen([binary, "serve"], env=env, stdout=subprocess.PIPE, text=True) as reopened:
                try:
                    assert reopened.stdout
                    client = Client(json.loads(reopened.stdout.readline())["endpoint"])
                    history = client._request("GET", "/v1/agent/history")
                    self.assertEqual([row["status"] for row in history["sessions"]], ["failed", "failed", "cancelled"])
                    restored = client._request("GET", "/v1/agent/history/" + third["session_id"])
                    self.assertEqual(restored["fault"], fault["fault"])
                    self.assertEqual(restored["failure"], "physical_fault")
                    self.assertEqual(restored["events"], fault["events"])
                    saved = client._request("GET", "/v1/agent/history/" + second["session_id"])
                    self.assertTrue(saved["archived"])
                    self.assertEqual(saved["choice"], machine["choices"][1])
                    self.assertEqual(saved["events"], result["events"])
                    self.assertEqual(saved["evaluation"], result["evaluation"])
                    self.assertFalse(any("secret" in path.read_text() for path in (trial / "history").rglob("*.json")))
                    with self.assertRaises(ServiceError):
                        client._request("POST", path + "/cancel", {})
                    self.assertIsNone(client._request("POST", "/v1/agent/machine", {})["session_id"])
                finally:
                    reopened.terminate()
                    reopened.wait(timeout=8)

    def wait_for(self, client: Client, path: str, status: str, count: int) -> dict[str, Any]:
        """Poll a bounded time for a state transition and minimum event count."""
        deadline = time.monotonic() + 10
        while time.monotonic() < deadline:
            run = client._request("GET", path)
            if run["status"] == status and run["cursor"] >= count:
                return run
            time.sleep(.1)
        self.fail(f"Missing {status} with {count} events")


if __name__ == "__main__":
    unittest.main()
