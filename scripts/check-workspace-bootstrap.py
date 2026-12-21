"""Verify same-origin discovery and stable dashboard-address recovery."""
from functools import partial
from http.server import ThreadingHTTPServer
import json
from pathlib import Path
import sys
from tempfile import TemporaryDirectory
import threading
import unittest
from urllib.error import HTTPError
from urllib.request import Request, urlopen

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "python"))
from forma_client.workspace import WorkspaceHandler, previous_ui_port


class BootstrapTests(unittest.TestCase):
    def test_discovery_is_uncached_and_static_files_still_work(self):
        with TemporaryDirectory() as directory:
            root = Path(directory)
            (root / "index.html").write_text("workspace")
            config = {"version": 1, "endpoint": "http://127.0.0.1:8123",
                      "scene_id": "workspace", "workspace_id": "workspace-identity"}
            server = ThreadingHTTPServer(("127.0.0.1", 0), partial(
                WorkspaceHandler, directory=directory, connection=config))
            thread = threading.Thread(target=server.serve_forever)
            thread.start()
            origin = f"http://127.0.0.1:{server.server_port}"
            try:
                with urlopen(origin + "/.well-known/forma-workspace") as response:
                    self.assertEqual(json.load(response), config)
                    self.assertEqual(response.headers["Cache-Control"], "no-store")
                    self.assertEqual(response.headers["Content-Type"], "application/json")
                    self.assertIsNone(response.headers["Access-Control-Allow-Origin"])
                with urlopen(Request(origin + "/.well-known/forma-workspace", method="HEAD")) as response:
                    self.assertEqual(response.read(), b"")
                    self.assertEqual(response.headers["Cache-Control"], "no-store")
                with urlopen(origin + "/") as response:
                    self.assertEqual(response.read(), b"workspace")
                with self.assertRaises(HTTPError) as failure:
                    urlopen(origin + "/.forma/services.json")
                self.assertEqual(failure.exception.code, 404)
            finally:
                server.shutdown()
                server.server_close()
                thread.join()

    def test_reuses_existing_url_without_browser_state(self):
        with TemporaryDirectory() as directory:
            root = Path(directory)
            self.assertEqual(previous_ui_port(root), 0)
            state = root / "services.json"
            for url in ("http://127.0.0.1:35243/", "http://127.0.0.1:35243/?runtime=rust&endpoint=old"):
                state.write_text(json.dumps({"url": url, "status": "stopped"}))
                self.assertEqual(previous_ui_port(root), 35243)
            for value in ('not json', 'null', '{}', '{"url":"https://example.com:35243/"}',
                          '{"url":"http://user@127.0.0.1:35243/"}',
                          '{"url":"http://127.0.0.1:999999/"}'):
                state.write_text(value)
                self.assertEqual(previous_ui_port(root), 0)


if __name__ == "__main__":
    unittest.main()
