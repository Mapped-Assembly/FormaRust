"""Exercise the installed dashboard STEP worker without a CAD service."""
from __future__ import annotations

from functools import partial
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
import sys
import threading

from playwright.sync_api import sync_playwright


def verify(ui: Path, chromium: str) -> None:
    """Read four placed inch solids, then reject an invalid document."""
    fixture = Path(__file__).resolve().parents[1] / "fixtures/step179/ap203.step"
    handler = partial(SimpleHTTPRequestHandler, directory=str(ui))
    with ThreadingHTTPServer(("127.0.0.1", 0), handler) as server, sync_playwright() as pw:
        threading.Thread(target=server.serve_forever, daemon=True).start()
        try:
            browser = pw.chromium.launch(executable_path=chromium)
            page = browser.new_page()
            page.goto(f"http://127.0.0.1:{server.server_port}/step-worker.js")
            page.evaluate("""async text => {
              const read = source => new Promise((resolve, reject) => {
                const worker = new Worker('/step-worker.js');
                const timer = setTimeout(() => reject(Error('STEP timeout')), 30000);
                worker.onerror = e => reject(Error(e.message));
                worker.onmessage = ({data}) => {
                  if (data.status) return;
                  clearTimeout(timer);
                  worker.terminate();
                  resolve(data);
                };
                worker.postMessage({bytes: new TextEncoder().encode(source).buffer});
              });
              const {result, error} = await read(text);
              if (error || result.meshes.length !== 4 || result.root.children.length !== 4)
                throw Error(error || 'Wrong assembly');
              const xs = result.meshes.flatMap(m => m.attributes.position.array.filter((_, i) => i % 3 === 0));
              if (Math.abs(Math.max(...xs) - 177.8) > 1e-6) throw Error('Wrong unit or placement');
              if (!(await read('ISO-10303-21;')).error) throw Error('Invalid input accepted');
            }""", fixture.read_text())
            browser.close()
        finally:
            server.shutdown()


if __name__ == "__main__":
    verify(Path(sys.argv[1]), sys.argv[2])
