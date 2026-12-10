"""Narrow only the host authorization; preserve the baseline fixture and commands."""
import argparse
import json
from pathlib import Path
import subprocess

p=argparse.ArgumentParser()
p.add_argument("binary")
p.add_argument("baseline",type=Path)
p.add_argument("output",type=Path)
a=p.parse_args()
a.output.mkdir(parents=True,exist_ok=False)
fixture=a.baseline/"5101/fixture"
scope=json.loads((fixture/"observation.json").read_text())
scope["scope"]["geoms"].remove("table")
request=a.output/"narrowed-host-scope.json"
request.write_text(json.dumps(scope))
session=json.loads((a.baseline/"5101/session.stdout").read_text())
process=subprocess.Popen([a.binary,"interactive",str(fixture/"machine-package.json"),str(request)],
                         stdin=subprocess.PIPE,stdout=subprocess.PIPE,text=True)
replies=[]
try:
    assert json.loads(process.stdout.readline())["ready"]
    for entry in session["trace"]["timeline"]:
        command=entry.get("command")
        if not command:continue
        process.stdin.write(json.dumps(command)+"\n");process.stdin.flush()
        reply=json.loads(process.stdout.readline())
        replies.append(reply)
    fault=replies[-1]["result"]["receipt"]["fault_diagnostic"]
    assert fault["penetration"]["violating_pairs"]==[]
    assert fault["penetration"]["withheld_pair_count"]==1
    assert fault["sample_time_s"]==5.037999999999667
    assert replies[-1]["result"]["observation"] is None
    result={"passed":True,"fixture_unchanged":True,"diagnostic":fault}
    (a.output/"result.json").write_text(json.dumps(result,indent=2)+"\n")
    print(json.dumps(result))
finally:
    process.kill();process.wait()
