"""Check failure reporting in disposable browsers. Intentionally crash one test renderer."""
from __future__ import annotations

import argparse
import json
from pathlib import Path
import runpy
from tempfile import TemporaryDirectory
from typing import Any
from unittest.mock import patch

from playwright.sync_api import Page


def main() -> None:
    """Require failed arms to stay failed without suppressing the control."""
    if not __debug__:
        raise ValueError("Run with assertions enabled")
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("html", type=Path)
    parser.add_argument("native", type=Path)
    args = parser.parse_args()
    verifier = runpy.run_path(str(Path(__file__).with_name("verify-blends.py")))
    trace = verifier["Trace"]
    sample = trace.sample

    def inject(probe: Any, page: Page) -> None:
        """Interrupt a pending diagnostic call in the first arm only."""
        sample(probe, page)
        if probe.location["mode"] == "persistent":
            probe.emit("deliberate_test_crash")
            probe.cdp.send("Page.crash")

    def check_handles(probe: Any, page: Page) -> None:
        """Detect tree buttons retained across document replacements after collection."""
        sample(probe, page)
        if probe.location["phase"] == "complete" and probe.location["round"] == 3:
            probe.cdp.send("DOM.enable")
            probe.cdp.send("HeapProfiler.collectGarbage")
            roots = probe.cdp.send("DOM.getDetachedDomNodes")["detachedNodes"]
            stale = [item["treeNode"] for item in roots
                     if item["treeNode"]["nodeName"] == "BUTTON"
                     and "data-id" in item["treeNode"].get("attributes", [])[::2]]
            assert not stale, f"{len(stale)} detached feature buttons after three rounds"

    def expect_failure(log: Path, native: Path) -> list[dict[str, Any]]:
        """Run both arms against one fixture and read the durable failure record."""
        options = argparse.Namespace(html=args.html, native=native, session_log=log,
                                     mode="both", rounds=1, load_only=True)
        try:
            verifier["compare"](options, ("corner",))
        except RuntimeError:
            return [json.loads(line) for line in log.read_text().splitlines()]
        raise AssertionError("Verifier accepted a failed run")

    with TemporaryDirectory() as tmp:
        root = Path(tmp)
        with patch.object(trace, "sample", check_handles), (root / "gc.jsonl").open("w") as log:
            verifier["exercise"](args.html, args.native, ("corner",), log=log,
                                 rounds=3, load_only=True)
        print("No detached feature buttons after three load/reopen rounds", flush=True)

        with patch.object(trace, "sample", inject):
            records = expect_failure(root / "injected.jsonl", args.native)
        assert any(r["event"] == "page_crash" and r["phase"] == "ready" for r in records)
        assert [r["mode"] for r in records if r["event"] == "arm_failed"] == ["persistent"]
        assert [r["mode"] for r in records if r["event"] == "verified"] == ["fresh"]
        print("Deliberate crash recorded and fresh control completed", flush=True)

        # A bad reference must fail both arms even when browser results agree.
        for name in ("corner.step", "corner.json"):
            (root / name).write_bytes((args.native / name).read_bytes())
        with (root / "corner.step").open("ab") as output:
            output.write(b"!")
        records = expect_failure(root / "mismatch.jsonl", root)
        assert [r["mode"] for r in records if r["event"] == "failed"
                and "native STEP" in r["detail"]] == ["persistent", "fresh"]
        assert not any(r["event"] == "verified" for r in records)
        print("Both arms rejected a one-byte native STEP mismatch")


if __name__ == "__main__":
    main()
