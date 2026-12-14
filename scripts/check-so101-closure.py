"""Compare isolated immediate closure with the original SO-101 approaches, offline."""
from __future__ import annotations

import argparse
import gzip
import json
from pathlib import Path
import runpy
import subprocess
import tempfile
from typing import Any

ROOT = Path(__file__).resolve().parents[1]
Json = dict[str, Any]


def exercise(binary: Path, fixture: Path, approach: str, expect_fault: bool) -> Json:
    """Exercise the same command with a stale revision, a checked close and a retry."""
    archive = ROOT / f"evidence/embodied-p5.2/native-original/{approach}-5108/trace.json.gz"
    recorded = json.loads(gzip.decompress(archive.read_bytes()))
    events: list[Json] = []
    with subprocess.Popen([str(binary), "interactive", str(fixture / "machine-package.json"),
                           str(fixture / "observation.json")], stdin=subprocess.PIPE,
                          stdout=subprocess.PIPE, text=True) as process:
        assert process.stdout and process.stdin and json.loads(process.stdout.readline())["ready"]

        def call(command: Json, ok: bool = True) -> Json:
            """Send one command and retain native evidence for replay."""
            assert process.stdin and process.stdout
            print(json.dumps(command), file=process.stdin, flush=True)
            reply = json.loads(process.stdout.readline())
            assert reply["ok"] is ok, str(reply)[:250]
            events.append({"command": command, "reply": reply})
            return reply["result"] if ok else reply

        def observe() -> Json:
            """Read the live state without advancing the scheduler."""
            return call({"op": "observe"})["observation"]

        initial = observe()
        assert call({"op": "settle", "epoch": initial["identity"]["epoch"],
                     "expected_revision": 0, "record_observations": True})["status"] == "settled"
        for entry in recorded:
            cmd = entry["command"]
            if cmd["op"] == "check_grasp_feasibility":
                break
            if cmd["op"] in {"move_end_effector", "set_gripper"}:
                cmd["action"]["expected_revision"] = observe()["identity"]["runtime_revision"]
                assert call(cmd)["receipt"]["status"] == "completed"
        before = observe()
        revision = before["identity"]["runtime_revision"]
        goal = dict(cmd["goal"], expected_revision=revision, position_scene_m=before["tcp_scene_m"],
                    close_parameters={"position": -9.0}, dynamic=False)
        assert call({"op": "check_grasp_feasibility", "goal": goal})["status"] == "geometric_interference"
        action = dict(recorded[-1]["command"]["action"], parameters=goal["close_parameters"],
                      expected_revision=revision)
        close = {"op": "checked_gripper", "record_observations": True, "action": action}
        for invalid in [dict(action, expected_revision=revision-1), dict(action, epoch="wrong"),
                        dict(action, parameters={"position": -999.0})]:
            call(dict(close, action=invalid), False)
        assert observe() == before
        outcome = call(close)
        preview = outcome["closure_preview"]
        assert preview["action"] == action and preview["preview_only"]
        if expect_fault:
            assert outcome["status"] == "closure_declined" and not outcome["executed"]
            assert preview["status"] == "predicted_physical_fault" and observe() == before
            # Historical low-level command intentionally exercises the unchanged live guard.
            result = call(dict(close, op="set_gripper"))
            assert result["status"] == "faulted" and result["feedback_valid"] is False
            diagnostic = result["receipt"]["fault_diagnostic"]
            assert diagnostic["code"] == "penetration_limit"
            assert diagnostic["penetration"]["limit_mm"] == 3.0
            assert diagnostic == preview["fault_diagnostic"]
            assert call({"op": "observe"}, False)["fault_diagnostic"] == diagnostic
        else:
            assert preview["status"] == "completed_candidate_closure"
            assert outcome["receipt"]["status"] == "completed"
            assert outcome["receipt"]["closure_measurements"] == preview["closure_measurements"]
            after = observe()
            assert after["identity"]["runtime_revision"] > revision
            assert call(close)["receipt"] == outcome["receipt"]
            call(dict(close, action=dict(action, parameters={"position": -8.0})), False)
            assert observe() == after
        process.stdin.close()
        process.wait(timeout=10)
    return {"approach": approach, "result": outcome["status"], "events": events}


def main() -> None:
    """Restore the frozen baseline and compare both approaches on both policies."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("fixture", type=Path)
    parser.add_argument("--fault-events", type=Path, help="Optional native-only JSON test input")
    args = parser.parse_args()
    package = json.loads((args.fixture / "machine-package.json").read_text())
    config = json.loads((args.fixture / "configuration.json").read_text())
    grip = next(a for a in package["actions"] if a["handler"] == "grip")
    policy = grip["completion"]["contact_control"]
    assert policy == config["contact_control"][grip["action_id"]]
    assert policy["hold"]["minimum_hold_force_n"] == 2
    with tempfile.TemporaryDirectory() as tmp:
        legacy = Path(tmp) / "legacy"
        source = ROOT / "evidence/embodied-p5"
        frozen = json.loads((source / "frozen-suite.json").read_text())
        row = next(r for r in frozen["fixtures"] if str(r["seed"]) == "5108")
        prepare = runpy.run_path(str(ROOT / "scripts/prepare-embodied-p56.py"))
        prepare["restore"](source / "fixtures/5108", ROOT / "evidence/embodied-p5.3/input-blobs",
                           legacy, row["fixture_sha256"])
        for fixture in (legacy, args.fixture):
            for approach in ("failure", "reference"):
                fault = fixture == legacy and approach == "failure"
                trial = exercise(args.binary.resolve(), fixture, approach, fault)
                print(fixture.name, approach, trial["result"], flush=True)
                if fault and args.fault_events:
                    args.fault_events.write_text(json.dumps(trial["events"]))


if __name__ == "__main__":
    main()
