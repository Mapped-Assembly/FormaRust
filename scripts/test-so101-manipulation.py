"""Exercise real SO-101 primitives on one persistent native MuJoCo instance.

This is a scripted integration reference, never evidence of autonomous reasoning.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import math
from pathlib import Path
import subprocess
from typing import Any


def run(binary: Path, fixture: Path) -> dict[str, Any]:
    """Run the reference motion sequence and verify measured outcomes."""
    process = subprocess.Popen([str(binary.resolve()), "interactive", str(fixture / "machine-package.json"),
                                str(fixture / "observation.json")], stdin=subprocess.PIPE,
                               stdout=subprocess.PIPE, text=True, bufsize=1)
    trace: list[dict[str, Any]] = []
    try:
        assert process.stdin is not None and process.stdout is not None
        ready = json.loads(process.stdout.readline())
        assert ready["ready"]
        def call(command: dict[str, Any], *, accepted: bool = True) -> dict[str, Any]:
            """Send one protocol request and retain the complete result."""
            assert process.stdin is not None and process.stdout is not None
            process.stdin.write(json.dumps(command) + "\n")
            process.stdin.flush()
            line = process.stdout.readline()
            if not line:
                raise RuntimeError("Native process exited")
            reply = json.loads(line)
            trace.append(dict(command=command, reply=reply))
            assert reply["ok"] == accepted, reply
            return reply.get("result", {})
        state = call({"op": "observe"})
        start = state["observation"]
        epoch = start["identity"]["epoch"]
        holding = False
        direction = [0.0, 1.0, 0.0]
        def execute(op: str, action_id: str, **kwargs: Any) -> dict[str, Any]:
            """Dispatch using only the current revision and configured action."""
            nonlocal state
            revision = state["observation"]["identity"]["runtime_revision"]
            parameters = kwargs.pop("parameters", {})
            command = dict(op=op, action=dict(request_id=f"ref-{len(trace)}", epoch=epoch,
                           expected_revision=revision, action_id=action_id, parameters=parameters),
                           record_observations=True, **kwargs)
            receipt = call(command)
            assert receipt["receipt"]["status"] == "completed", receipt
            state = call({"op": "observe"})
            if op == "move_end_effector":
                retry = call(command)
                assert retry["receipt"] == receipt["receipt"], "Cartesian retry changed its receipt"
                assert call({"op": "observe"}) == state, "Cartesian retry advanced physical state"
                stale = {**command, "action": {**command["action"], "request_id": f"stale-{len(trace)}"}}
                call(stale, accepted=False)
                assert call({"op": "observe"}) == state, "Stale Cartesian request mutated state"
            return receipt
        def move(point: list[float]) -> None:
            """Solve in scratch state, then execute the Cartesian primitive."""
            before = state["observation"]
            check = call(dict(op="check_reachability", position_scene_m=point, tool_z_scene=direction))
            assert check["reachable"] and not check["executed"]
            unchanged = call({"op": "observe"})["observation"]
            assert unchanged == before, "IK mutated live state"
            result = execute("move_end_effector", "arm_joints", position_scene_m=point, tool_z_scene=direction)
            assert result["cartesian_verified"], result
            if holding:
                for sample in result.get("recorded_observations", []):
                    assert min(sample["gripper_contact_force_n"]["cube"]) >= .01, "Bilateral contact lost in transit"
                    object_position = sample["objects"]["cube"]["body_origin_scene_m"]
                    assert math.dist(object_position, sample["tcp_scene_m"]) < .05, "Object not retained at tool"
        def cube() -> list[float]:
            """Return current measured cube center, in scene meters."""
            return state["observation"]["objects"]["cube"]["body_origin_scene_m"]
        def wait(seconds: float) -> None:
            nonlocal state
            state = call(dict(op="wait", epoch=epoch,
                             expected_revision=state["observation"]["identity"]["runtime_revision"],
                             seconds=seconds))
        def contacts() -> list[float]:
            return state["observation"]["gripper_contact_force_n"]["cube"]
        source = cube()
        target = start["objects"]["target"]["body_origin_scene_m"]
        for invalid in [
            dict(op="wait",epoch=epoch,expected_revision=0,seconds=2.1),
            dict(op="wait",epoch="stale",expected_revision=0,seconds=.02),
            dict(op="set_gripper",action=dict(request_id="wrong-scope",epoch=epoch,
                 expected_revision=0,action_id="arm_joints",parameters={}))
        ]:
            call(invalid,accepted=False)
            assert call({"op":"observe"})["observation"] == start
        call(dict(op="check_reachability", position_scene_m=[10.0, 10.0, 10.0], tool_z_scene=direction), accepted=False)
        assert call({"op": "observe"})["observation"] == start
        execute("set_gripper", "open_gripper")
        move([source[0], .07, source[2]])
        move([source[0], .015, source[2]])
        closed = execute("set_gripper", "close_gripper", parameters={"position": 0.0})
        assert closed["completion"]["dwell_s"] >= .2 - 1e-9
        scope = json.loads((fixture / "observation.json").read_text())["scope"]
        assert closed["completion"]["contact_object"] == scope["bodies"]["cube"]
        assert min(contacts()) >= .01
        holding = True
        move([source[0], .07, source[2]])
        lifted = cube()
        assert lifted[1] - source[1] > .035, lifted
        for _ in range(10):
            wait(.05)
            assert cube()[1] - source[1] > .035 and min(contacts()) >= .01
        move([target[0], .07, target[2]])
        transported = cube()
        assert transported[1] - source[1] > .035 and min(contacts()) >= .01
        move([target[0], .015, target[2]])
        holding = False
        execute("set_gripper", "open_gripper")
        move([target[0], .07, target[2]])
        settled = 0.0
        for _ in range(100):
            wait(.02)
            obj = state["observation"]["objects"]["cube"]
            stable = (max(contacts()) < .01 and obj["linear_speed_m_s"] < .01
                      and obj["angular_speed_rad_s"] < .1
                      and abs(cube()[1]-.015) < .008
                      and math.hypot(cube()[0]-target[0],cube()[2]-target[2]) < .025)
            settled = settled+.02 if stable else 0.0
            if settled >= .5:
                break
        assert settled >= .5, "Release/settling dwell not established"
        final = cube()
        assert math.hypot(final[0] - target[0], final[2] - target[2]) < .025, final
        assert abs(final[1] - .015) < .008, final
        assert state["observation"]["time_s"] > start["time_s"]
        return dict(passed=True, controller="scripted-reference", source="simulated_feedback",
                    initial=start, final=state["observation"], lift_m=lifted[1]-source[1],
                    trace=trace, retention_s=.5, settled_s=settled,
                    transported=transported, limitations=["flat target, not container", "scripted primitive reference"])
    except Exception as error:
        return dict(passed=False, error=str(error), trace=trace, controller="scripted-reference")
    finally:
        process.terminate()
        process.wait(timeout=10)


def main() -> None:
    """Run the test and write evidence even on failed assertions."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("fixture", type=Path)
    parser.add_argument("evidence", type=Path)
    args = parser.parse_args()
    result = run(args.binary, args.fixture)
    result["fixture_sha256"] = {name: hashlib.sha256((args.fixture/name).read_bytes()).hexdigest()
                               for name in ["model.xml", "configuration.json", "machine-package.json", "observation.json"]}
    args.evidence.parent.mkdir(parents=True, exist_ok=True)
    args.evidence.write_text(json.dumps(result, indent=2) + "\n", encoding="utf-8")
    print(f"passed={result['passed']} evidence={args.evidence}")
    if not result["passed"]:
        raise SystemExit(1)


if __name__ == "__main__":
    main()
