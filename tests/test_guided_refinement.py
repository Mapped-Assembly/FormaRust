"""Verify that a real or scripted provider only repeats a rejected refinement."""
from __future__ import annotations

import json
import os
import subprocess
import tempfile
import threading
import unittest
from http.client import HTTPConnection
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from typing import Any

ROOT = Path(__file__).resolve().parents[1]
BINARY = Path(os.environ.get("FORMA_SERVICE_BIN", ROOT / "target/debug/forma-service"))
CONCEPT = ROOT / "evidence/guided-decomposition/concept.json"


class RefinementTest(unittest.TestCase):
    """Continue the recorded v3 graph, deliberately invalidating a single mount."""

    def test_resume_refinement(self) -> None:
        """Reject oversize contact, restart and verify all prior decisions and budgets."""
        port = os.environ.get("FORMA_TEST_LLAMA_PORT")
        model = os.environ.get("FORMA_TEST_MODEL", "qwen-local" if port else "fixture")
        calls: list[dict[str, Any]] = []
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        path = Path(folder.name) / "journal.json"
        original = json.loads(CONCEPT.read_bytes())

        def read() -> dict[str, Any]:
            """Read the persisted state without contacting the model."""
            return json.loads(path.read_bytes())

        class Probe(BaseHTTPRequestHandler):
            """Forward requests to llama.cpp or serve the deterministic CI case."""

            def do_POST(self) -> None:
                """Capture the raw reply before corrupting the first holder contact."""
                data = self.rfile.read(int(self.headers["Content-Length"]))
                prompt = json.loads(json.loads(data)["messages"][-1]["content"])
                turn = read()
                action = turn["next_action"]
                task = action["task_id"]
                if port:
                    client = HTTPConnection("127.0.0.1", int(port), timeout=90)
                    try:
                        client.request("POST", self.path, data, {"Content-Type": "application/json"})
                        content = json.loads(client.getresponse().read())["choices"][0]["message"]["content"]
                    finally:
                        client.close()
                else:
                    reply: dict[str, Any] = {"material": "aluminum", "width_mm": 85, "height_mm": 90,
                                             "thickness_mm": 6, "rationale": "Desk-scale concept"}
                    if task == "component/phone_holder":
                        reply.update(width_mm=70, height_mm=120, mount_width_mm=45)
                    content = json.dumps(reply)
                event = {"task": task, "action_id": action["action_id"], "prompt": prompt,
                         "submission": turn["continuation"]["state"]["attempts"][-1]["submission_id"],
                         "raw_content": content}
                calls.append(event)
                if task == "component/phone_holder" and len(calls) == 2:
                    answer = json.loads(content)
                    answer["mount_width_mm"] = 999
                    event["injected_mount_width_mm"] = 999
                    content = json.dumps(answer)
                self.send_response(200)
                self.end_headers()
                self.wfile.write(json.dumps({"choices": [{"message": {"content": content}}]}).encode())

        server = ThreadingHTTPServer(("127.0.0.1", 0), Probe)
        self.addCleanup(server.server_close)
        threading.Thread(target=server.serve_forever, daemon=True).start()
        self.addCleanup(server.shutdown)
        subprocess.run([str(BINARY), "guided", "refine", str(path), str(CONCEPT)],
                       check=True, stdout=subprocess.DEVNULL)
        start = read()
        self.assertEqual(start["run_id"], original["run_id"])
        self.assertEqual(start["accepted"], original["accepted"])
        self.assertEqual(start["continuation"]["state"]["attempts"], original["continuation"]["state"]["attempts"])
        run = [str(BINARY), "guided", "run", str(path), str(server.server_port), model, "90"]
        subprocess.run([*run, "2"], check=True, stdout=subprocess.DEVNULL)
        failed = read()
        self.assertEqual(failed["remaining_attempts"], 1)
        self.assertIn("mount_width_mm", failed["next_action"]["findings"][0])
        self.assertEqual(list(failed["assumptions"]), ["base"])
        self.assertIsNone(failed["result"])
        subprocess.run(run, check=True, stdout=subprocess.DEVNULL)
        restored = read()
        self.assertEqual(restored["status"], "completed")
        self.assertEqual(restored["decomposition"], original["decomposition"])
        self.assertEqual(restored["tasks"][:-1], failed["tasks"][:-1])
        self.assertEqual(restored["accepted"][:-1], failed["accepted"])
        self.assertEqual(restored["assumptions"]["base"], failed["assumptions"]["base"])
        self.assertEqual([c["task"] for c in calls], ["component/base", "component/phone_holder", "component/phone_holder"])
        self.assertEqual(calls[1]["action_id"], calls[2]["action_id"])
        self.assertNotEqual(calls[1]["submission"], calls[2]["submission"])
        self.assertEqual(calls[1]["prompt"]["inputs"], calls[2]["prompt"]["inputs"])
        self.assertEqual(calls[2]["prompt"]["findings"], failed["next_action"]["findings"])
        result = restored["result"]
        self.assertEqual(result["design_status"], "provisional")
        self.assertEqual(result["status"], "partial")
        base, holder = result["artifact"]["parts"]
        self.assertEqual(calls[1]["prompt"]["inputs"]["supports"]["base"]["dimensions_mm"], base["dimensions_mm"])
        limit = min(base["dimensions_mm"]["width"], holder["dimensions_mm"]["width"])
        record = result["assumptions"]["phone_holder"]
        self.assertEqual(record["checks"]["max_mount_width_mm"], limit)
        self.assertLessEqual(record["proposed"]["mount_width_mm"], limit)
        self.assertLessEqual(json.loads(calls[1]["raw_content"])["mount_width_mm"], base["dimensions_mm"]["width"])
        self.assertTrue(record["requires_review"])
        subprocess.run(run, check=True, stdout=subprocess.DEVNULL)
        self.assertEqual(len(calls), 3)
        self.assertEqual(read(), restored)
        self.assertEqual(json.loads(CONCEPT.read_bytes()), original)
        if port and (dest := os.environ.get("FORMA_TEST_EVIDENCE")):
            out = Path(dest)
            out.mkdir(exist_ok=True, parents=True)
            for name, snapshot in (("requests", calls), ("failed", failed), ("restored", restored)):
                (out / f"{name}.json").write_text(json.dumps(snapshot, indent=2) + "\n", encoding="utf-8")


if __name__ == "__main__":
    unittest.main()
