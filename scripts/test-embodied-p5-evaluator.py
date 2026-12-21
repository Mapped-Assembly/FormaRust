"""Adversarial scoring tests; edited evidence is test data, never physical success evidence."""
import argparse
import copy
import importlib.util
import json
import math
from pathlib import Path

parser=argparse.ArgumentParser()
parser.add_argument("session",type=Path)
parser.add_argument("goal",type=Path)
parser.add_argument("output",type=Path)
args=parser.parse_args()
spec=importlib.util.spec_from_file_location("evaluator",Path(__file__).with_name("evaluate-embodied-session.py"))
module=importlib.util.module_from_spec(spec)
spec.loader.exec_module(module)
session=json.loads(args.session.read_text())
goal=json.loads(args.goal.read_text())
assert module.evaluate(session,goal)["passed"]
final=session["final_state"]["observation"]
target=final["objects"][goal["target_id"]]["body_origin_scene_m"]
payload=goal["object_id"]
results={"real_canonical_positive":True}

def check(name,change,field):
    sample=copy.deepcopy(final)
    change(sample)
    pos=sample["objects"][payload]["body_origin_scene_m"]
    evidence=module.container_evidence(sample,goal,pos,target,1)
    assert not evidence[field],(name,evidence)
    results[name]=True

check("outside",lambda s:s["objects"][payload]["body_origin_scene_m"].__setitem__(0,target[0]+.05),"inside")
check("above_rim",lambda s:s["objects"][payload]["body_origin_scene_m"].__setitem__(1,.06),"inside")
check("intersects_floor",lambda s:s["objects"][payload]["body_origin_scene_m"].__setitem__(1,.005),"inside")
check("missing_support",lambda s:s.update(contact_pairs=[],contact_pair_force_n=[]),"supported")
check("unknown_support",lambda s:s.update(contact_pairs=None,contact_pair_force_n=None),"supported")
check("tool_not_clear",lambda s:s.update(tcp_scene_m=s["objects"][payload]["body_origin_scene_m"][:]),"clear")
def tilted(sample):
    sample["objects"][payload]["rotation_scene_xyzw"]=[0,math.sin(math.pi/8),0,math.cos(math.pi/8)]
    sample["objects"][payload]["body_origin_scene_m"][0]=target[0]+.025
check("tilted_corner_intersects_wall",tilted,"inside")
disturbed=copy.deepcopy(session)
other=goal["untouched_objects"][0]
disturbed["final_state"]["observation"]["objects"][other]["body_origin_scene_m"][0]+=.01
assert not module.evaluate(disturbed,goal)["passed"]
results["disturbed_distractor"]=True
sparse=copy.deepcopy(session)
for entry in sparse["trace"]["timeline"]:
    if isinstance(entry.get("result"),dict):
        entry["result"].pop("recorded_observations",None)
assert not module.evaluate(sparse,goal)["passed"]
results["missing_dense_samples"]=True
args.output.write_text(json.dumps({"passed":True,"checks":results},indent=2)+"\n")
print(json.dumps(results))
