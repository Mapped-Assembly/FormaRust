"""Host-only scripted gantry reference. Never import this into the agent."""

from __future__ import annotations

import json
import subprocess
from pathlib import Path

from embodied_p8 import Json


def reference(binary: Path, fixture: Path, spec: Json) -> Json:
    """Run a privileged reference policy through the authorized native interface."""
    with subprocess.Popen(
        [
            str(binary),
            "interactive",
            str(fixture / "machine-package.json"),
            str(fixture / "observation.json"),
        ],
        text=True,
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
    ) as child:
        assert child.stdout and child.stdin
        try:
            if not json.loads(child.stdout.readline())["ready"]:
                raise RuntimeError("Native startup failed")
            timeline: list[Json] = []

            def call(command: Json) -> Json:
                """Capture the full response so the normal replay checker can attest it."""
                assert child.stdin and child.stdout
                child.stdin.write(json.dumps(command) + "\n")
                child.stdin.flush()
                reply = json.loads(child.stdout.readline())
                if not reply["ok"]:
                    raise RuntimeError(str(reply.get("error")))
                result = reply["result"]
                timeline.append({"tool": command["op"], "command": command, "result": result})
                if (result.get("receipt") or {}).get("status", "completed") != "completed":
                    raise RuntimeError(str((command, result["receipt"])))
                return result

            initial = call({"op": "observe"})
            timeline.clear()
            state = initial["observation"]

            def execute(action: str, **params: float) -> None:
                """Resolve every revision from fresh measured feedback."""
                nonlocal state
                ident = state["identity"]
                auth = {"epoch": ident["epoch"], "expected_revision": ident["runtime_revision"]}
                if action == "wait":
                    call(dict(op="wait", seconds=0.6, record_observations=True, **auth))
                else:
                    call(
                        {
                            "op": "dispatch" if action == "arm_joints" else "set_gripper",
                            "record_observations": True,
                            "action": dict(
                                action_id=action, request_id=f"ref-{len(timeline)}", parameters=params, **auth
                            ),
                        }
                    )
                state = call({"op": "observe"})["observation"]

            def transfer(key: str, destination: str, height: float) -> None:
                """Move between measured centers with clearance above both blocks."""

                def move(obj: str, z_mm: float) -> None:
                    """Map Y-up scene coordinates back to native prismatic axes."""
                    x, _, z = state["objects"][obj]["body_origin_scene_m"]
                    execute("arm_joints", u=x * 1000, v=-z * 1000, w=z_mm)

                execute("open_gripper")
                move(key, 95)
                move(key, 15)
                execute("close_gripper", position=0)
                move(key, 95)
                move(destination, 95)
                move(destination, height)
                execute("open_gripper")
                move(destination, 110)
                execute("wait")

            stage = spec["family"] == "handoff"
            transfer(spec["first"], "stage" if stage else "target", 19 if spec["load"] else 15)
            handoff = None
            if spec["team"]:
                handoff = {"timeline_index": len(timeline)}
                state = call({"op": "observe"})["observation"]
            if stage:
                transfer(spec["first"], "target", 15)
            if spec["stack"]:
                transfer(spec["other"], "target", 45)
            return {
                "initial": initial,
                "final_state": timeline[-1]["result"],
                "handoff": handoff,
                "protocol_completed": True,
                "trace": {
                    "timeline": timeline,
                    "terminal": False,
                    "physical_calls": [e for e in timeline if e["tool"] != "observe"],
                },
            }
        finally:
            child.kill()
