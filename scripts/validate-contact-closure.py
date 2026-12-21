"""Recorded configurations, measured closure/lift/retention, no inference.

Scene-Y lift is an explicit external experiment (50 mm, then 1 s retention).
No robot-specific controller logic is introduced. Output directories are immutable.
"""
import argparse
import copy
import gzip
import json
from pathlib import Path
import subprocess
import time

p=argparse.ArgumentParser()
p.add_argument("binary")
p.add_argument("cases",type=Path)
p.add_argument("output",type=Path)
a=p.parse_args()
a.output.mkdir(parents=True,exist_ok=False)
rows=[]
for case in json.loads(a.cases.read_text()):
    folder=a.output/case["id"];folder.mkdir()
    fixture=Path(case["fixture"])
    request=json.loads((fixture/"observation.json").read_text())
    config=json.loads((fixture/"configuration.json").read_text())
    package=json.loads((fixture/"machine-package.json").read_text())
    data=Path(case["session"]).read_bytes()
    session=json.loads(gzip.decompress(data) if str(case["session"]).endswith(".gz") else data)
    timeline=session["trace"]["timeline"] if isinstance(session["trace"],dict) else [
        dict(command=e["command"],result=e["reply"].get("result"),error=e["reply"].get("error")) for e in session["trace"]]
    close_ids={v["action_id"] for v in package["actions"] if v["handler"]=="grip"}
    index=next(i for i,e in enumerate(timeline) if e.get("command",{}).get("action",{}).get("action_id") in close_ids and not e.get("error"))
    row=dict(case,passed=False,host="native",trace=[])
    child=subprocess.Popen([a.binary,"interactive",str(fixture/"machine-package.json"),str(fixture/"observation.json")],
        stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=(folder/"stderr.log").open("w"),text=True)
    def call(cmd):
        child.stdin.write(json.dumps(cmd)+"\n");child.stdin.flush()
        result=json.loads(child.stdout.readline())
        row["trace"].append(dict(command=cmd,reply=result))
        return result
    def observe():
        return call({"op":"observe"})["result"]["observation"]
    def motion(cmd):
        cmd=copy.deepcopy(cmd)
        identity=observe()["identity"]
        if "action" in cmd:
            cmd["action"].update(expected_revision=identity["runtime_revision"],epoch=identity["epoch"])
        else:cmd.update(expected_revision=identity["runtime_revision"],epoch=identity["epoch"])
        cmd["record_observations"]=True
        return call(cmd)
    try:
        assert json.loads(child.stdout.readline())["ready"]
        for e in timeline[:index]:
            if not e.get("command"):continue
            reply=call(e["command"])
            assert reply["ok"]==(not bool(e.get("error"))),(e["command"],reply)
        if case.get("preclosure_pose"):
            moved=motion(dict(op="move_end_effector",position_scene_m=case["preclosure_pose"],tool_z_scene=None,
                action=dict(request_id="negative-pose",action_id=config["cartesian"]["action_id"],parameters={})))
            assert moved["ok"] and moved["result"]["receipt"]["status"]=="completed"
        before=observe()
        row["preclosure"]=before
        close=timeline[index]["command"]
        goal=dict(epoch=before["identity"]["epoch"],expected_revision=before["identity"]["runtime_revision"],
            object_id=case["object_id"],position_scene_m=before["tcp_scene_m"],tool_z_scene=None,
            open_action_id="open_gripper",open_parameters={},close_action_id=close["action"]["action_id"],
            close_parameters=close["action"]["parameters"],dynamic=True)
        if not case.get("skip_preview"):
            started=time.perf_counter()
            preview=call(dict(op="check_grasp_feasibility",goal=goal))
            assert preview["ok"],preview
            assert call(dict(op="check_grasp_feasibility",goal=goal))==preview
            assert observe()==before
            row.update(prediction=preview["result"],preview_read_only=True,preview_repeat_identical=True,preview_latency_s=time.perf_counter()-started)
        if case.get("matched"):
            arm=next(v for v in package["actions"] if v["action_id"]==config["cartesian"]["action_id"])
            solved=preview["result"]["ik"]["targets"]
            for i,(op,act,params) in enumerate([
                ("set_gripper","open_gripper",{}),
                ("dispatch",arm["action_id"],{k:solved[v] for k,v in arm["parameter_axes"].items()})]):
                r=motion(dict(op=op,action=dict(request_id=f"match-{i}",action_id=act,parameters=params)))
                assert r["ok"] and r["result"]["receipt"]["status"]=="completed",r
            before=observe()
        row["closure_start"]=before
        result=motion(close)
        assert result["ok"],result
        row["closure"]=result["result"]
        receipt=result["result"]["receipt"]
        row["closure_status"]=receipt["status"]
        row["closure_duration_s"]=receipt["time_s"]-before["time_s"]
        row["measurements"]=receipt.get("closure_measurements")
        if case.get("legacy"):
            assert receipt["status"]==timeline[index]["result"]["receipt"]["status"]
            assert receipt["time_s"]==timeline[index]["result"]["receipt"]["time_s"]
        if case.get("matched"):
            predicted=preview["result"]["dynamic"]
            expected={"completed_candidate_closure":"completed","predicted_physical_fault":"faulted"}
            if predicted["status"] in expected:
                assert receipt["status"]==expected[predicted["status"]]
            elif predicted["status"]=="preview_action_not_completed":
                assert receipt["status"]==predicted["stages"][-1]["status"]
            if predicted["status"]!="preview_budget_exhausted":
                assert receipt.get("closure_measurements")==predicted["stages"][-1].get("closure_measurements")
                assert receipt.get("contact_control")==predicted["stages"][-1].get("contact_control")
                row["matched_measurements_exact"]=True
            if receipt["status"]=="faulted":
                clean=lambda d:{k:v for k,v in d.items() if k!="request_id"}
                assert clean(receipt["fault_diagnostic"])==clean(predicted["stages"][-1]["fault_diagnostic"])
            row["matched_prediction_verified"]=predicted["status"]!="preview_budget_exhausted"
        row.update(lift_status="not_attempted",lift_success=False,retention_status="not_attempted",retention_success=False)
        if receipt["status"]=="completed":
            current=observe()
            row["postclosure"]=current
            if case.get("generation")=="v3":
                assert current["grasp_hold"] is not None
                assert current["grasp_hold"]["stable_grasp_verified"] is False
            if case.get("release_cycle"):
                released=motion(dict(op="set_gripper",action=dict(request_id="explicit-release",
                    action_id="open_gripper",parameters={})))
                assert released["result"]["receipt"]["status"]=="completed"
                assert observe()["grasp_hold"] is None
                regrasp=copy.deepcopy(close);regrasp["action"]["request_id"]="explicit-regrasp"
                row["regrasp"]=motion(regrasp)
                assert row["regrasp"]["result"]["receipt"]["status"]=="completed"
                current=observe()
                assert current["grasp_hold"]["status"]=="holding"
                row["release_regrasp_verified"]=True
            pose=current["tcp_scene_m"].copy();pose[1]+=.05
            command=dict(op="move_end_effector",position_scene_m=pose,tool_z_scene=None,
                action=dict(request_id="validation-lift",action_id=config["cartesian"]["action_id"],parameters={}))
            lift=motion(command)
            row["lift"]=lift
            row["lift_status"]=lift.get("result",{}).get("receipt",{}).get("status","rejected")
            if row["lift_status"]=="completed":
                raised=observe()
                row["postlift"]=raised
                initial_y=before["objects"][case["object_id"]]["body_origin_scene_m"][1]
                rise=raised["objects"][case["object_id"]]["body_origin_scene_m"][1]-initial_y
                row["lift_rise_m"]=rise
                row["lift_success"]=rise>=.03
                retention=motion(dict(op="wait",seconds=1.0))
                row["retention"]=retention
                row["retention_status"]="completed" if retention["ok"] else "faulted"
                if not retention["ok"]:
                    row["retention_fault_diagnostic"]=call({"op":"fault_diagnostic"})
                if retention["ok"] and retention["result"].get("observation"):
                    end=retention["result"]["observation"]
                    final_rise=end["objects"][case["object_id"]]["body_origin_scene_m"][1]-initial_y
                    row["retained_rise_m"]=final_rise
                    row["retention_success"]=row["lift_success"] and final_rise>=.03 and abs(final_rise-rise)<=.01
        elif receipt["status"]=="timed_out":
            row["post_timeout_wait"]=motion(dict(op="wait",seconds=.2))
        row["execution_duration_s"]=max(
            [e["reply"].get("result",{}).get("receipt",{}).get("time_s",before["time_s"])
             for e in row["trace"]]+[row.get("retention",{}).get("result",{}).get("observation",{}).get("time_s",before["time_s"])]
        )-before["time_s"]
        row["passed"]=True
    except Exception as e:
        row["error"]=str(e)
    finally:
        child.kill();child.wait()
    (folder/"result.json").write_text(json.dumps(row)+"\n")
    render=dict(initial=row.get("closure_start"),trace=row["trace"][
        next((i for i,e in enumerate(row["trace"]) if e["command"].get("action",{}).get("action_id") in close_ids),len(row["trace"])):])
    (folder/"render.json").write_text(json.dumps(render))
    row.pop("trace")
    rows.append(row)
    (a.output/"summary.json").write_text(json.dumps(rows,indent=2)+"\n")
    print(json.dumps({k:row.get(k) for k in ["id","passed","closure_status","closure_duration_s","lift_status","lift_success","retention_success","measurements","error"]}),flush=True)
raise SystemExit(not all(r["passed"] for r in rows))
