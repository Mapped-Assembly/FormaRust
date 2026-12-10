"""Require unchanged WASM receipts and physical state versus the P5 binding."""
import argparse
import json
from pathlib import Path

parser=argparse.ArgumentParser()
parser.add_argument("baseline",type=Path)
parser.add_argument("current",type=Path)
parser.add_argument("output",type=Path)
args=parser.parse_args()
def strip(value):
    if isinstance(value,dict):return {k:strip(v) for k,v in value.items() if k!="fault_diagnostic"}
    if isinstance(value,list):return [strip(v) for v in value]
    return value
rows=[]
for old in json.loads((args.baseline/"summary.json").read_text()):
    new=json.loads((args.current/f"{old['seed']}.json").read_text())
    assert old["passed"] and new["passed"]
    assert old["engine_version"]==new["engine_version"]
    assert strip(old["receipts"])==strip(new["receipts"]),old["seed"]
    assert old["final_frame"]==new["final_frame"],old["seed"]
    rows.append({"seed":old["seed"],"receipts_exact_match":True,"final_frame_exact_match":True,
                 "fault_time_s":old["final_frame"]["time_s"]})
args.output.write_text(json.dumps(rows,indent=2)+"\n")
print(json.dumps({"passed":len(rows),"comparison":"exact WASM P5 versus P5.1"}))
