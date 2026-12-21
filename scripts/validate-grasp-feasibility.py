"""Credential-free predictions at recorded pre-closure states, plus matched execution.

Only this external experiment client selects cases. Runtime code knows no fixture,
object, robot, grasp coordinates, reference controller or expected outcome.
"""
import argparse
import gzip
import hashlib
import json
from pathlib import Path
import subprocess
import time

p=argparse.ArgumentParser()
p.add_argument("binary",type=Path)
p.add_argument("cases",type=Path)
p.add_argument("output",type=Path)
a=p.parse_args()
a.output.mkdir(parents=True,exist_ok=False)
rows=[]
for case in json.loads(a.cases.read_text()):
    out=a.output/case["id"];out.mkdir()
    fixture=Path(case["fixture"])
    source=Path(case["session"])
    session=json.loads(gzip.decompress(source.read_bytes()) if source.suffix==".gz" else source.read_bytes())
    timeline=session["trace"]["timeline"] if isinstance(session["trace"],dict) else [
        {"command":e["command"],"result":e["reply"].get("result"),"error":e["reply"].get("error")}
        for e in session["trace"]]
    pkg=json.loads((fixture/"machine-package.json").read_text())
    close_ids={act["action_id"] for act in pkg["actions"] if act["handler"]=="grip"}
    request=json.loads((fixture/"observation.json").read_text())
    opening=case.get("open_action_id","open_gripper")
    row={"id":case["id"],"expected":case["expected"],"passed":False}
    trace=[]
    child=subprocess.Popen([str(a.binary),"interactive",str(fixture/"machine-package.json"),
        str(fixture/"observation.json")],stdin=subprocess.PIPE,stdout=subprocess.PIPE,
        stderr=(out/"stderr.log").open("w"),text=True)
    def call(cmd):
        child.stdin.write(json.dumps(cmd)+"\n");child.stdin.flush()
        raw=child.stdout.readline()
        if not raw:raise RuntimeError("Native process exited")
        reply=json.loads(raw)
        trace.append({"command":cmd,"reply":reply})
        return reply
    try:
        assert json.loads(child.stdout.readline())["ready"]
        close_index=next(i for i,e in enumerate(timeline) if
            ((e.get("command") or {}).get("action") or {}).get("action_id") in close_ids and not e.get("error"))
        stop=close_index
        approach=None
        if case.get("query_before_approach"):
            arm_id=json.loads((fixture/"configuration.json").read_text())["cartesian"]["action_id"]
            stop=max(i for i,e in enumerate(timeline[:close_index]) if
                ((e.get("command") or {}).get("action") or {}).get("action_id")==arm_id and not e.get("error"))
            approach=timeline[stop]["command"]
        for entry in timeline[:stop]:
            cmd=entry.get("command")
            if not cmd:continue
            reply=call(cmd)
            assert reply["ok"]==(not bool(entry.get("error"))),(cmd,reply)
        entry=timeline[close_index];cmd=entry["command"]
        before=call({"op":"observe"})["result"]
        obs=before["observation"]
        goal={"epoch":obs["identity"]["epoch"],"expected_revision":obs["identity"]["runtime_revision"],
              "object_id":case["object_id"],"position_scene_m":obs["tcp_scene_m"],"tool_z_scene":None,
              "open_action_id":opening,"open_parameters":case.get("open_parameters",{}),
              "close_action_id":cmd["action"]["action_id"],"close_parameters":cmd["action"]["parameters"],
              "dynamic":True}
        if approach:
            assert approach["op"]=="move_end_effector","Approach case requires a recorded Cartesian proposal"
            goal.update(position_scene_m=approach["position_scene_m"],tool_z_scene=approach.get("tool_z_scene"))
        row["preview_origin"]="before_final_approach" if approach else "before_closure"
        goal.update(case.get("proposal_overrides",{}))
        start=time.perf_counter()
        prediction=call({"op":"check_grasp_feasibility","goal":goal})
        row["latency_s"]=time.perf_counter()-start
        assert prediction["ok"],prediction
        repeated=call({"op":"check_grasp_feasibility","goal":goal})
        assert repeated==prediction,"Prediction not deterministic"
        after=call({"op":"observe"})["result"]
        assert after==before,"Preview changed live observation/capabilities/revision"
        row.update(goal=goal,prediction=prediction["result"],read_only_observation=True,repeat_identical=True)
        invalids=[]
        for change in [{"expected_revision":goal["expected_revision"]+1},{"epoch":"invalid"},
                       {"object_id":"not-authorized"},{"open_action_id":"not-authorized"},
                       {"close_parameters":{"not-a-parameter":1}}]:
            bad=call({"op":"check_grasp_feasibility","goal":dict(goal,**change)})
            assert not bad["ok"],change
            invalids.append({"change":change,"error":bad.get("error")})
        assert call({"op":"observe"})["result"]==before
        row["invalid_query_rejections"]=invalids
        if case.get("matched_execution"):
            arm_id=json.loads((fixture/"configuration.json").read_text())["cartesian"]["action_id"]
            arm=next(action for action in pkg["actions"] if action["action_id"]==arm_id)
            solved=prediction["result"].get("ik",{}).get("targets")
            if solved is None:
                row["actual"]={"ok":False,"error":"No authorized IK target established"}
                row["passed"]=True
                raise RuntimeError("Unknown IK proposal; no live execution authorized")
            arm_parameters={name:solved[axis] for name,axis in arm["parameter_axes"].items()}
            stages=[]
            for i,(op,action,params) in enumerate([
                ("set_gripper",opening,goal["open_parameters"]),
                ("dispatch",arm_id,arm_parameters),
                ("set_gripper",goal["close_action_id"],goal["close_parameters"])]):
                current=call({"op":"observe"})["result"]["observation"]["identity"]
                command={"op":op,"action":{"request_id":f"matched-{i}","epoch":current["epoch"],
                    "expected_revision":current["runtime_revision"],"action_id":action,"parameters":params}}
                if op=="move_end_effector":
                    command.update(position_scene_m=goal["position_scene_m"],tool_z_scene=goal["tool_z_scene"])
                result=call(command)
                stages.append(result)
                if not result["ok"] or result["result"]["receipt"]["status"]!="completed":break
            row["actual"]=stages[-1]
            row["matched_stages"]=stages
            dynamic=prediction["result"].get("dynamic",{})
            if dynamic.get("status")=="predicted_physical_fault":
                actual=row["actual"]["result"]["receipt"]
                assert actual["status"]=="faulted"
                forecast=dynamic["stages"][-1]["fault_diagnostic"]
                measured=actual["fault_diagnostic"]
                assert {k:v for k,v in forecast.items() if k!="request_id"}=={
                    k:v for k,v in measured.items() if k!="request_id"},"Matched execution differs from forecast"
                row["matched_fault_diagnostic_exact"]=True
            elif dynamic.get("status")=="completed_candidate_closure":
                assert row["actual"]["result"]["receipt"]["status"]=="completed"
                row["matched_completed_closure"]=True
        else:
            row["actual"]=call(cmd)
            assert row["actual"]["ok"]
            expected=entry["result"]
            assert row["actual"]["result"]["receipt"]["status"]==expected["receipt"]["status"]
            assert row["actual"]["result"]["receipt"]["time_s"]==expected["receipt"]["time_s"]
            assert row["actual"]["result"]["receipt"]["runtime_revision"]==expected["receipt"]["runtime_revision"]
            row["baseline_fault_or_completion_unchanged"]=True
        row["passed"]=True
    except Exception as e:
        row["error"]=str(e)
    finally:
        child.kill();child.wait()
    (out/"trace.json").write_text(json.dumps(trace))
    (out/"result.json").write_text(json.dumps(row,indent=2)+"\n")
    rows.append(row)
    print(json.dumps({k:row.get(k) for k in ["id","passed","latency_s","error"]}),flush=True)
    (a.output/"summary.json").write_text(json.dumps(rows,indent=2)+"\n")
raise SystemExit(0 if all(r["passed"] for r in rows) else 1)
