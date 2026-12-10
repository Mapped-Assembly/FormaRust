"""Replay retained P5 commands without inference; compare all old authoritative output."""
import argparse
import importlib.util
import json
from pathlib import Path
import subprocess

parser=argparse.ArgumentParser()
parser.add_argument("binary",type=Path)
parser.add_argument("baseline",type=Path)
parser.add_argument("output",type=Path)
parser.add_argument("--seeds",type=int,nargs="+",default=list(range(5101,5113)))
args=parser.parse_args()
args.output.mkdir(parents=True,exist_ok=False)
spec=importlib.util.spec_from_file_location("replay",Path(__file__).with_name("replay-embodied-session.py"))
replay=importlib.util.module_from_spec(spec)
spec.loader.exec_module(replay)

def old_fields(value):
    if isinstance(value,dict):return {k:old_fields(v) for k,v in value.items() if k!="fault_diagnostic"}
    if isinstance(value,list):return [old_fields(v) for v in value]
    return value

rows=[]
for seed in args.seeds:
    folder=args.baseline/str(seed)
    baseline=json.loads((folder/"session.stdout").read_text())
    out=args.output/str(seed)
    out.mkdir()
    fixture=folder/"fixture"
    config=json.loads((fixture/"configuration.json").read_text())
    scope=json.loads((fixture/"observation.json").read_text())["scope"]
    process=subprocess.Popen([str(args.binary),"interactive",str(fixture/"machine-package.json"),
                              str(fixture/"observation.json")],stdin=subprocess.PIPE,stdout=subprocess.PIPE,
                             stderr=(out/"stderr.log").open("w"),text=True)
    actual=[]
    def call(command):
        process.stdin.write(json.dumps(command)+"\n");process.stdin.flush()
        reply=json.loads(process.stdout.readline())
        actual.append({"command":command,"reply":reply})
        return reply
    row={"seed":seed,"passed":False}
    try:
        assert json.loads(process.stdout.readline())["ready"]
        replay.compare(call({"op":"observe"})["result"],baseline["initial"])
        fault=None
        original_fault=None
        for entry in baseline["trace"]["timeline"]:
            command=entry.get("command") or ({"op":"observe"} if entry.get("tool")=="observe" else None)
            if command is None:continue
            reply=call(command)
            if entry.get("error"):
                assert reply["ok"] is False
                assert "runtime rejected request: "+json.dumps(reply["error"],separators=(",",":"))==entry["error"]
            else:
                assert reply["ok"]
                replay.compare(old_fields(reply["result"]),entry["result"])
                if reply["result"].get("status")=="faulted":
                    fault=reply["result"]["receipt"]["fault_diagnostic"]
                    original_fault=entry["result"]["receipt"]
                    assert reply["result"]["observation"] is None
                    assert reply["result"]["receipt"]["time_s"]==original_fault["time_s"]
                    assert reply["result"]["receipt"]["runtime_revision"]==original_fault["runtime_revision"]
        if baseline.get("final_state"):
            replay.compare(call({"op":"observe"})["result"],baseline["final_state"])
        elif baseline.get("final_error"):
            final=call({"op":"observe"})
            assert not final["ok"]
            assert "runtime rejected request: "+json.dumps(final["error"],separators=(",",":"))==baseline["final_error"]
        row["baseline_outputs_match"]=True
        if fault:
            assert fault["code"]=="penetration_limit" and fault["feedback_valid"] is False
            assert fault["request_id"]==original_fault["request_id"]
            assert fault["action_id"]==original_fault["action_id"]
            assert fault["last_valid_time_s"]==original_fault["time_s"]
            assert abs(fault["sample_time_s"]-fault["last_valid_time_s"]-.002)<1e-9
            assert fault["fault_revision"]==original_fault["runtime_revision"]
            assert fault["last_valid_revision"]+1==fault["fault_revision"]
            p=fault["penetration"]
            assert p["limit_mm"]==config["physical_limits"]["penetration_mm"]==3
            assert p["measured_max_mm"]>3 and p["violating_pairs"]
            assert p["pair_telemetry_complete"]
            import mujoco
            model=mujoco.MjModel.from_xml_path(str(fixture/"model.xml"))
            for pair in p["violating_pairs"]:
                assert set(pair["geometry_pair"])<=set(scope["geoms"])
                assert pair["penetration_mm"]>3 and pair["normal_force_n"]>=0
                expected=[]
                for geom in pair["geometry_pair"]:
                    body=model.body(int(model.geom_bodyid[model.geom(geom).id])).name
                    expected.append(next((key for key,value in scope["bodies"].items() if value==body),None))
                assert pair["scoped_body_pair"]==expected
            for command in [
                {"op":"observe"},
                {"op":"wait","epoch":fault["epoch"],"expected_revision":fault["fault_revision"],"seconds":.02},
                {"op":"set_gripper","action":{"request_id":"after-fault","action_id":"open_gripper",
                   "epoch":fault["epoch"],"expected_revision":fault["fault_revision"],"parameters":{}}}
            ]:
                reply=call(command)
                assert not reply["ok"] and reply["fault_diagnostic"]==fault
            cancel=call({"op":"cancel"})
            row["cancel_reports_terminal"]=cancel["result"]["status"]=="faulted"
            assert row["cancel_reports_terminal"]
            assert not call({"op":"observe"})["ok"]
            assert call({"op":"fault_diagnostic"})["result"]["fault_diagnostic"]==fault
            row.update(diagnostic=fault,fault_timing_unchanged=True,terminal_enforced=True)
        row["passed"]=True
    except Exception as error:
        row["error"]=str(error)
    finally:
        process.kill();process.wait()
    (out/"replay.json").write_text(json.dumps(actual))
    (out/"result.json").write_text(json.dumps(row,indent=2)+"\n")
    rows.append(row)
    (args.output/"summary.json").write_text(json.dumps(rows,indent=2)+"\n")
    print(json.dumps(row),flush=True)
raise SystemExit(0 if all(r["passed"] for r in rows) else 1)
