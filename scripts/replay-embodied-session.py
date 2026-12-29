"""Replay recorded agent commands on a fresh pinned native runtime, without LLM inference."""
from __future__ import annotations

import argparse
import json
import math
import subprocess
from collections.abc import Callable
from pathlib import Path
from typing import Any


def compare(a: Any, b: Any, path: str = "$") -> None:
    """Compare full scoped measurements and receipts with numerical tolerance."""
    if isinstance(a, bool) or isinstance(b, bool):
        if a is not b:
            raise ValueError(f"{path}: boolean mismatch")
    elif isinstance(a, int) and isinstance(b, int):
        if a != b:
            raise ValueError(f"{path}: integer mismatch {a} != {b}")
    elif isinstance(a, (int, float)) and isinstance(b, (int, float)):
        if not math.isclose(a, b, rel_tol=1e-9, abs_tol=1e-8):
            raise ValueError(f"{path}: {a} != {b}")
    elif isinstance(a, dict) and isinstance(b, dict):
        if a.keys() != b.keys():
            raise ValueError(f"{path}: keys differ")
        for key in a:
            compare(a[key], b[key], f"{path}.{key}")
    elif isinstance(a, list) and isinstance(b, list):
        if len(a) != len(b):
            raise ValueError(f"{path}: lengths differ")
        for i, (x, y) in enumerate(zip(a, b)):
            compare(x, y, f"{path}[{i}]")
    elif a != b:
        raise ValueError(f"{path}: {a!r} != {b!r}")


def replay(binary: Path, fixture: Path, session: dict[str, Any], *,
           certificate: Path | None = None,
           checkpoint: Path | None = None,
           locator: bool = False,
           after_replay: Callable[[Callable], None] | None = None) -> dict[str, Any]:
    """Replay the ordered canonical protocol and compare every result."""
    commands = 0
    launch = [str(binary.resolve()), "interactive", str(fixture / "machine-package.json"),
              str(fixture / "observation.json")]
    if locator:
        launch.append("--verify-locator")
    if checkpoint is not None:
        launch.extend(["--save-live", str(checkpoint)])
    if certificate is not None:
        launch.extend(["--tool-certificate", str(certificate)])
    if "vision" in session["trace"]:
        launch.append("--scoped-vision")
    with subprocess.Popen(
        launch,
        stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True,
    ) as child:
        try:
            assert child.stdin is not None and child.stdout is not None
            def read() -> dict[str, Any]:
                """Read one newline-delimited JSON response."""
                line = child.stdout.readline()
                if not line:
                    raise RuntimeError("Native runtime exited")
                return json.loads(line)

            def call(command: dict[str, Any]) -> dict[str, Any]:
                """Send a recorded command to the original runtime protocol."""
                nonlocal commands
                assert child.stdin is not None
                child.stdin.write(json.dumps(command) + "\n")
                child.stdin.flush()
                commands += 1
                return read()

            if not read().get("ready"):
                raise RuntimeError("Runtime not ready")
            compare(call({"op": "observe"})["result"], session["initial"], "initial")
            allowed = {
                "observe", "capture_image", "check_reachability", "check_grasp_feasibility",
                "check_trajectory_feasibility", "plan_trajectory", "move_end_effector",
                "set_gripper", "checked_gripper", "wait", "settle", "dispatch",
            }
            for entry in session["trace"]["timeline"]:
                command = entry.get("command")
                if command is None and entry.get("tool") == "observe":
                    command = {"op": "observe"}
                if command is None:
                    continue
                if command.get("op") not in allowed:
                    raise ValueError("Unexpected replay operation")
                reply = call(command)
                if entry.get("error") is not None:
                    compare(reply.get("ok"), False)
                    # The harness prefixes the native rejection text.
                    compare("runtime rejected request: " + json.dumps(reply.get("error"), ensure_ascii=False, separators=(",", ":")), entry["error"])
                else:
                    compare(reply.get("ok"), True)
                    compare(reply["result"], entry["result"], f"command[{commands}]")
            if session.get("final_state") is not None:
                compare(call({"op": "observe"})["result"], session["final_state"], "final")
            elif session.get("final_error"):
                reply = call({"op": "observe"})
                compare(reply.get("ok"), False)
                compare("runtime rejected request: " + json.dumps(reply.get("error"), ensure_ascii=False, separators=(",", ":")), session["final_error"])
            replayed = commands
            if after_replay is not None:
                after_replay(call)
            return {"passed": True, "commands_replayed": replayed, "provider_calls": 0,
                    "comparison": "Full ordered receipts and scoped observations; exact integers, float abs 1e-8 / rel 1e-9"}
        except (ValueError, KeyError, RuntimeError, AssertionError) as error:
            return {"passed": False, "commands_replayed": commands, "error": str(error), "provider_calls": 0}
        finally:
            child.kill()


def main() -> None:
    """Run replay with a whole-process deadline."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("fixture", type=Path)
    parser.add_argument("session", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    report = replay(args.binary, args.fixture, json.loads(args.session.read_text()))
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(json.dumps(report, indent=2) + "\n")
    print(json.dumps(report, indent=2))
    raise SystemExit(0 if report["passed"] else 1)


if __name__ == "__main__":
    main()
