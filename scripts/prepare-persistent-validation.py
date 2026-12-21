"""Predeclare V3 tuning and generate policy-only variants of restored P5 inputs."""
import argparse
import importlib.util
import json
from pathlib import Path

p=argparse.ArgumentParser()
p.add_argument("inputs",type=Path)
p.add_argument("output",type=Path)
a=p.parse_args()
a.output.mkdir(parents=True,exist_ok=False)
spec=importlib.util.spec_from_file_location("prepare",Path(__file__).with_name("prepare-regulated-closure.py"))
module=importlib.util.module_from_spec(spec);spec.loader.exec_module(module)
tuning=["failure-5101","failure-5107","reference-5102"]
protocol=dict(tuning_cases=tuning,held_out_count=18,
    policies={"hold-2n":2.0,"hold-5n":5.0},
    selection_rule="Native tuning only: most retained lifts, then fewest terminal faults across all phases, then most closures, then lexical policy name.",
    closure_policy=dict(maximum_force_n=15,approach_rate_fraction=.4,unload_rate_fraction=1,penetration_stop_fraction=.65),
    hold_thresholds=dict(slip_warning_mm=2,slip_loss_mm=8,slip_warning_deg=10,slip_loss_deg=30,loss_dwell_s=.1),
    reference_rule="First body of the package-declared first jaw group; fixed before evaluation.",
    lift=dict(scene_y_m=.05,required_payload_rise_m=.03,wait_s=1,maximum_retention_height_change_m=.01),
    note="The same three tuning cases as V2; remaining configurations are held out for this policy selection, not unseen historically. No inference.")
(a.output/"protocol.json").write_text(json.dumps(protocol,indent=2)+"\n")
legacy=json.loads((a.inputs/"legacy-cases.json").read_text())
selected=json.loads((a.inputs/"selected-cases.json").read_text())
def rows(cases,generation):
    return [dict(r,generation=generation,skip_preview=True,record_samples=True,
        split="tuning" if r["id"] in tuning else "held_out") for r in cases]
for name,cases in [("v1",rows(legacy,"v1")),("v2",rows(selected,"v2"))]:
    (a.output/(name+".json")).write_text(json.dumps(cases,indent=2)+"\n")
for policy,minimum in protocol["policies"].items():
    derived={}
    result=[]
    for row in rows(legacy,"v3"):
        source=Path(row["fixture"])
        if str(source) not in derived:
            package=json.loads((source/"machine-package.json").read_text())
            close=next(v for v in package["actions"] if v["handler"]=="grip")
            reference=close["completion"]["bilateral"]["jaw_groups"][0][0]
            dest=a.output/"fixtures"/policy/source.name
            module.prepare(source,dest,close["action_id"],"open_gripper",15,.4,1,.65,
                dict(protocol["hold_thresholds"],minimum_hold_force_n=minimum,reference_body=reference))
            derived[str(source)]=str(dest)
        result.append(dict(row,fixture=derived[str(source)],legacy=False,policy=policy))
    (a.output/(policy+"-all.json")).write_text(json.dumps(result,indent=2)+"\n")
    (a.output/(policy+"-tuning.json")).write_text(json.dumps([r for r in result if r["split"]=="tuning"],indent=2)+"\n")
print(json.dumps(protocol,indent=2))
