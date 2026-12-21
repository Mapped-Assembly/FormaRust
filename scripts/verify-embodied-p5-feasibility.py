"""Credential-free canonical reference. Never provided to the autonomous agent."""
import argparse
import hashlib
import importlib.util
import json
import math
from pathlib import Path
import subprocess

parser = argparse.ArgumentParser()
parser.add_argument("binary", type=Path)
parser.add_argument("suite", type=Path)
parser.add_argument("output", type=Path)
parser.add_argument("--height", type=float, default=.07)
parser.add_argument("--seed", type=int)
parser.add_argument("--align-yaw", type=float, default=0, help="Reference-only wrist rotation multiplier")
args = parser.parse_args()
args.output.mkdir(parents=True, exist_ok=False)
spec = importlib.util.spec_from_file_location("evaluator", Path(__file__).with_name("evaluate-embodied-session.py"))
evaluator = importlib.util.module_from_spec(spec)
spec.loader.exec_module(evaluator)
rows = []
for folder in sorted(args.suite.iterdir()):
    if not (folder/"scenario.json").exists():
        continue
    scene = json.loads((folder/"scenario.json").read_text())
    if args.seed is not None and scene["seed"] != args.seed:
        continue
    goal = json.loads((folder/"goal.json").read_text())
    fixture = folder/"fixture"
    output = args.output/folder.name
    output.mkdir()
    (output/"provenance.json").write_text(json.dumps({
        "seed":scene["seed"],"height_m":args.height,"align_yaw":args.align_yaw,
        "fixture_sha256":{p.relative_to(fixture).as_posix():hashlib.sha256(p.read_bytes()).hexdigest()
                          for p in fixture.rglob("*") if p.is_file()}},indent=2)+"\n")
    session = dict(controller="credential-free-reference", objective="Physical feasibility only",
                   trace=dict(timeline=[], physical_calls=[], terminal=False), protocol_completed=False)
    process = subprocess.Popen([str(args.binary.resolve()), "interactive",
                                str(fixture/"machine-package.json"), str(fixture/"observation.json")],
                               stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=(output/"stderr.log").open("w"),
                               text=True)
    state = None
    def call(command):
        process.stdin.write(json.dumps(command)+"\n")
        process.stdin.flush()
        reply = json.loads(process.stdout.readline())
        entry = dict(tool=command["op"], command=command, result=reply.get("result"),
                     error=None if reply["ok"] else "runtime rejected request: "+json.dumps(reply["error"],separators=(",",":")))
        session["trace"]["timeline"].append(entry)
        if command["op"] in ("move_end_effector","set_gripper","wait","dispatch"):
            session["trace"]["physical_calls"].append(entry)
        if not reply["ok"]:
            raise RuntimeError(entry["error"])
        result = reply["result"]
        if result.get("status") == "faulted":
            session["trace"]["terminal"] = True
            raise RuntimeError(json.dumps(result["receipt"]))
        return result
    def observe():
        global state
        state = call({"op":"observe"})
    def mutate(op, action_id=None, **kwargs):
        identity = state["observation"]["identity"]
        command = dict(op=op,record_observations=True,**kwargs)
        if action_id:
            command["action"] = dict(action_id=action_id,parameters=command.pop("parameters",{}),
                                    epoch=identity["epoch"],expected_revision=identity["runtime_revision"],
                                    request_id=f"reference-{len(session['trace']['timeline'])}")
        else:
            command.update(epoch=identity["epoch"],expected_revision=identity["runtime_revision"])
        result = call(command)
        if action_id and result["receipt"]["status"] != "completed":
            raise RuntimeError(json.dumps(result["receipt"]))
        observe()
    def move(position):
        check = call(dict(op="check_reachability",position_scene_m=position,tool_z_scene=[0,1,0]))
        if not check["reachable"]:
            raise RuntimeError("Reference IK did not converge")
        mutate("move_end_effector","arm_joints",position_scene_m=position,tool_z_scene=[0,1,0])
    try:
        assert json.loads(process.stdout.readline())["ready"]
        observe()
        session["initial"] = state
        source = state["observation"]["objects"][scene["object_id"]]["body_origin_scene_m"]
        target = state["observation"]["objects"]["target"]["body_origin_scene_m"]
        mutate("set_gripper","open_gripper")
        move([source[0],args.height,source[2]])
        if args.align_yaw:
            parameters={name:state["observation"]["axes"][name]["position"]
                        for name in ("shoulder_pan","shoulder_lift","elbow_flex","wrist_flex","wrist_roll")}
            parameters["wrist_roll"] += args.align_yaw*math.degrees(scene["yaw_rad"])
            mutate("dispatch","arm_joints",parameters=parameters)
            move([source[0],args.height,source[2]])
        move(source)
        mutate("set_gripper","close_gripper",parameters={"position":0})
        move([source[0],args.height,source[2]])
        mutate("wait",seconds=.6)
        move([target[0],args.height,target[2]])
        # Keep the drop short while leaving the opening jaws room above the floor.
        # Native Z is scene Y. Release one payload half-height above rest.
        resting_y = target[1] + goal["resting_center_offset_m"]
        release_y = resting_y + goal["object_half_native_m"][2]
        if release_y < args.height:
            move([target[0], release_y, target[2]])
        mutate("set_gripper","open_gripper")
        if release_y < args.height:
            # Clear the rim vertically before traversing back to the source.
            move([target[0], args.height, target[2]])
        move([source[0],args.height,source[2]])
        mutate("wait",seconds=1.0)
        session["protocol_completed"] = True
    except Exception as error:
        session["failure"] = str(error)
    finally:
        try:
            session["final_state"] = call({"op":"observe"})
        except Exception as error:
            session["final_error"] = str(error)
        process.kill()
        process.wait()
    (output/"session.json").write_text(json.dumps(session))
    try:
        evaluation = evaluator.evaluate(session,goal)
    except Exception as error:
        evaluation = dict(passed=False,error=str(error))
    (output/"evaluation.json").write_text(json.dumps(evaluation,indent=2))
    row = dict(seed=scene["seed"],passed=evaluation["passed"],failure=session.get("failure"),evaluation=evaluation)
    rows.append(row)
    (args.output/"summary.json").write_text(json.dumps(rows,indent=2))
    print(json.dumps(row),flush=True)
