"""Launch an extracted, self-contained Linux demo with persistent scene data."""
from __future__ import annotations

import argparse
from functools import partial
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
import json
from pathlib import Path
import queue
import signal
import subprocess
import threading
from urllib.parse import urlencode

from forma_client import Client


def main() -> None:
    """Start the bundled service/UI, reopen the demo, and stop both on Ctrl-C."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--bundle", type=Path, required=True)
    parser.add_argument("--data-dir", type=Path, default=Path.home() / ".local/share/forma-demo")
    parser.add_argument("--port", type=int, default=0, help="Rust API port; 0 selects a free port")
    parser.add_argument("--ui-port", type=int, default=0)
    args = parser.parse_args()
    bundle, data = args.bundle.resolve(), args.data_dir.resolve()
    manifest = json.loads((bundle / "manifest.json").read_text())
    for name in ("bin/forma-service", "ui/index.html", "fixtures/room-table.oi.json"):
        if not (bundle / name).is_file():
            parser.error(f"Incomplete bundle: missing {name}")
    ui = ThreadingHTTPServer(("127.0.0.1", args.ui_port), partial(SimpleHTTPRequestHandler, directory=str(bundle / "ui")))
    origin = f"http://127.0.0.1:{ui.server_port}"
    process = subprocess.Popen([str(bundle / "bin/forma-service"), "serve", "--port", str(args.port), "--data-dir", str(data), "--allow-origin", origin], stdout=subprocess.PIPE, text=True)
    stop = threading.Event()
    signal.signal(signal.SIGTERM, lambda *_: stop.set())
    signal.signal(signal.SIGINT, lambda *_: stop.set())
    started = False
    try:
        lines: queue.Queue[str] = queue.Queue()
        assert process.stdout is not None
        threading.Thread(target=lambda: lines.put(process.stdout.readline()), daemon=True).start()
        endpoint = json.loads(lines.get(timeout=20))["endpoint"]
        client = Client(endpoint)
        scene_id = "room-table"
        saved = data / (scene_id.encode().hex() + ".json")
        if saved.exists():
            client.open_saved(scene_id)  # Corruption must fail loudly, never reset the saved scene.
        else:
            client.load_oi(scene_id, json.loads((bundle / "fixtures/room-table.oi.json").read_text()))
        threading.Thread(target=ui.serve_forever, daemon=True).start()
        started = True
        print(json.dumps({"status": "ready", "endpoint": endpoint, "url": origin + "/?" + urlencode({"runtime": "rust", "endpoint": endpoint, "scene": scene_id}), "versions": manifest}), flush=True)
        while not stop.wait(.25):
            if process.poll() is not None:
                raise RuntimeError("Forma service stopped unexpectedly")
    finally:
        if started:
            ui.shutdown()
        ui.server_close()
        process.terminate()
        try:
            process.wait(timeout=5)
        except subprocess.TimeoutExpired:
            process.kill()
            process.wait()
        if process.stdout:
            process.stdout.close()


if __name__ == "__main__":
    main()
