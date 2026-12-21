"""Apply the predeclared rule to all retained native tuning attempts."""
import argparse
import json
from pathlib import Path
p=argparse.ArgumentParser();p.add_argument("root",type=Path);a=p.parse_args()
protocol=json.loads((a.root/"protocol.json").read_text())
scores={}
for name in protocol["policies"]:
    rows=json.loads((a.root/f"native-{name}-tuning/summary.json").read_text())
    assert len(rows)==3 and all(r["passed"] for r in rows)
    faults=sum(any(r.get(k)=="faulted" for k in ["closure_status","lift_status","retention_status"]) for r in rows)
    scores[name]=[-sum(r["retention_success"] for r in rows),faults,
                  -sum(r["closure_status"]=="completed" for r in rows),name]
selected=min(scores,key=scores.get)
selection=dict(selected=selected,scores=scores,rule=protocol["selection_rule"])
with (a.root/"selection.json").open("x") as f:json.dump(selection,f,indent=2)
with (a.root/"v3.json").open("x") as f:f.write((a.root/(selected+"-all.json")).read_text())
print(json.dumps(selection,indent=2))
