"""Exercise the real HTTP service and built OpenIndustries UI with native fault evidence."""
from __future__ import annotations

import argparse
from functools import partial
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
from threading import Thread

from playwright.sync_api import sync_playwright


def main() -> None:
    """Feed native-only journal entries to the installed UI, then restart and scrub history."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("trial", type=Path)
    parser.add_argument("dist", type=Path)
    parser.add_argument("events", type=Path, help="check-so101-closure.py --fault-events output")
    parser.add_argument("output", type=Path)
    parser.add_argument("--chromium", type=str)
    args = parser.parse_args()
    args.output.mkdir(parents=True, exist_ok=True)
    events = json.loads(args.events.read_text())
    diagnostic = events[-2]["reply"]["result"]["receipt"]["fault_diagnostic"]
    peak = diagnostic["penetration"]["measured_max_mm"]
    static = partial(SimpleHTTPRequestHandler, directory=str(args.dist.resolve()))
    with tempfile.TemporaryDirectory() as tmp, ThreadingHTTPServer(("127.0.0.1", 0), static) as ui:
        root = Path(tmp)
        Thread(target=ui.serve_forever, daemon=True).start()
        origin = f"http://127.0.0.1:{ui.server_port}"
        # The offline adapter supplies only recorded native operations. No provider is configured.
        with (root / "journal").open("w") as file:
            for event in events:
                if not event["reply"]["ok"] and event["command"]["op"] != "observe":
                    continue  # Omit deliberately invalid test inputs.
                print(json.dumps(dict(event="native_request", command=event["command"])), file=file)
                print(json.dumps(dict(event="native_response", reply=event["reply"])), file=file)
            print(json.dumps(dict(event="outcome", failure="provider_error")), file=file)
        runner = root / "offline"
        runner.write_text('#!/bin/sh\ncat "$TEST_DATA/journal" >> "$FORMA_SESSION_JOURNAL"\nexit 1\n')
        runner.chmod(0o700)
        env = {k: v for k, v in os.environ.items() if not k.startswith(("OPENAI_", "OPENROUTER_", "FORMA_"))}
        env.update(OPENAI_API_KEY="offline", FORMA_REASONING_MODEL="offline-replay", TEST_DATA=tmp,
                   FORMA_AGENT_HISTORY=str(root / "history"), FORMA_AGENT_RUNNER=str(runner),
                   FORMA_AGENT_TRIAL=str(args.trial.resolve()), FORMA_AGENT_PYTHON=sys.executable,
                   FORMA_AGENT_EVALUATOR=str(Path(__file__).resolve().with_name("evaluate-embodied-session.py")))
        with sync_playwright() as playwright:
            browser = playwright.chromium.launch(executable_path=args.chromium,
                                                args=["--enable-unsafe-swiftshader"])
            for archive in (False, True):
                with subprocess.Popen([str(args.binary.resolve()), "serve", "--allow-origin", origin],
                                      env=env, stdout=subprocess.PIPE, text=True) as service:
                    try:
                        assert service.stdout
                        endpoint = json.loads(service.stdout.readline())["endpoint"]
                        page = browser.new_page(viewport={"width": 1440, "height": 1100})
                        page.set_default_timeout(15000)
                        page.goto(f"{origin}/?runtime=rust&agent=so101&endpoint={endpoint}")
                        page.get_by_role("button", name="SO-101 agent", exact=True).click()
                        if archive:
                            page.get_by_label("Session history").select_option(index=1)
                            page.get_by_text("Recorded session · Read only").wait_for()
                        else:
                            page.get_by_role("button", name="Start session").click()
                            page.get_by_text("physical fault", exact=True).wait_for()
                        alert = page.locator(".agent-fault")
                        alert.wait_for()
                        body = alert.inner_text().lower()
                        for expected in ["close gripper", "execution stopped", "penetration limit",
                                         "blue block against table", f"{peak:.6f}", "rejected sample",
                                         f"revision {diagnostic['last_valid_revision']}"]:
                            assert expected in body, body
                        assert "Runtime rejected request" not in page.locator("dialog").inner_text()
                        page.locator("dialog canvas").first.wait_for()
                        page.wait_for_timeout(400)
                        page.screenshot(path=args.output / ("restart.png" if archive else "session.png"))
                        if archive:
                            page.get_by_role("slider").press("ArrowLeft")
                            alert.wait_for(state="detached")
                            assert not page.get_by_role("button", name="Start session").count()
                        page.close()
                    finally:
                        service.terminate()
                        service.wait(timeout=10)
            browser.close()
        print("PASS session, restart, archive and scrub, zero provider requests")


if __name__ == "__main__":
    main()
