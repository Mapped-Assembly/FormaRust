"""Exercise a synthetic feedback program in separate native processes without inference."""

import argparse
import hashlib
import json
import math
import os
from pathlib import Path
import subprocess
import sys
from typing import Any


def feedback_probe() -> str:
    """Construct test-only source for tracking an arbitrary 3D goal using live readings."""
    target = [f"$/inputs/{axis}" for axis in "xyz"]
    error: Any = 0
    for index, axis in enumerate(target):
        delta = {"calc": ["-", axis, f"$/state/observation/tcp_scene_m/{index}"]}
        error = {"calc": ["+", error, {"calc": ["*", delta, delta]}]}
    return json.dumps({
        "version": 1, "name": "test motion", "inputs": {k: "number" for k in "xyz"},
        "output": "number", "result": error,
        "body": [
            {"op": "tool", "name": "wait", "args": {"seconds": 1}},
            {"op": "repeat", "count": 5, "body": [
                {"op": "set", "name": "error2", "value": error},
                {"op": "if", "test": {"calc": ["gt", "$/local/error2", 1e-6]},
                 "then": [{"op": "tool", "name": "plan_and_execute_step", "args": {
                     "action_id": "$/state/capabilities/cartesian_action",
                     "position_scene_m": target}}]},
            ]},
            {"op": "require", "test": {"calc": ["lt", error, 1e-6]},
             "reason": "measured goal outside tolerance"},
        ],
    }, separators=(",", ":"))


def check(runner: Path, service: Path, fixtures: Path, so101: Path, output: Path) -> None:
    """Verify measured branching, fresh restart, skill pinning, and full native replay."""
    output.mkdir(parents=True, exist_ok=False)
    library = output / "skills"
    env = {k: v for k, v in os.environ.items()
           if k not in {"OPENAI_API_KEY", "OPENROUTER_API_KEY", "FORMA_AGENT_CONTROL"}}
    env["FORMA_SKILL_DIR"] = str(library)
    source = feedback_probe()
    digest = hashlib.sha256(source.encode()).hexdigest()
    target = dict(x=0.32, y=0.12, z=0.0)
    scenes = [
        ("gantry-obstacle", fixtures / "gantry-obstacle", target),
        ("gantry", fixtures / "gantry", target),
        ("so101", so101, dict(x=0.18, y=0.08, z=-0.012)),
    ]
    paths = []
    for i, (name, fixture, goal) in enumerate(scenes):
        rubric = output / f"{name}-goal.json"
        rubric.write_text(json.dumps(dict(kind="tcp_position", position_scene_m=list(goal.values()),
                                          tolerance_m=0.001)))
        request = dict(action="trial", source=source) if i == 0 else dict(action="run", hash=digest)
        job = output / f"{name}-job.json"
        job.write_text(json.dumps({**request, "inputs": json.dumps(goal)}))
        cmd = [runner, "--program-only", service, fixture / "machine-package.json",
               fixture / "observation.json", job]
        if i == 0:
            cmd.append("--save-trial")
        record = output / f"{name}.json"
        with record.open("w") as stream:
            subprocess.run(cmd, env=env, check=True, stdout=stream, timeout=180)
        data = json.loads(record.read_text())
        assert data["protocol_completed"] and data["program"]["hash"] == digest
        assert data["trace"]["inference_requests"] == data["provider_calls"] == 0
        assert (library / f"{digest}.json").read_text() == source
        measured = data["final_state"]["observation"]["tcp_scene_m"]
        error = math.dist(measured, goal.values())
        assert error < 0.001 and math.isclose(error ** 2, data["program"]["output"])
        timeline = data["trace"]["timeline"]
        branches = [e["then"] for e in timeline if e.get("tool") == "program_branch"]
        legs = sum(e.get("tool") == "execute_planned_step" for e in timeline)
        assert legs == sum(branches) and legs >= 1
        paths.append(branches)
        subprocess.run([sys.executable, Path(__file__).with_name("evaluate-embodied-session.py"),
                        record, rubric, output / f"{name}-evaluation.json"], env=env,
                       check=True, timeout=30)
        replay = output / f"{name}-replay.json"
        subprocess.run([sys.executable, Path(__file__).with_name("replay-embodied-session.py"),
                        service, fixture, record, replay], env=env, check=True, timeout=180)
        assert json.loads(replay.read_text())["passed"]
        print(json.dumps(dict(scene=name, hash=digest, legs=legs, branches=branches,
                              error_mm=error * 1000, provider_calls=0)))
    assert paths[0] != paths[1] and sum(paths[0]) > 1


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for key in ("runner", "service", "fixtures", "so101", "output"):
        parser.add_argument(key, type=Path)
    check(**vars(parser.parse_args()))
