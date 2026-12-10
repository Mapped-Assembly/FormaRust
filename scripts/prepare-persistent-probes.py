"""Separate gantry release/regrasp, preview-isolation and empty-space probes."""
import argparse,json
from pathlib import Path
p=argparse.ArgumentParser();p.add_argument("experiments",type=Path);p.add_argument("inputs",type=Path);a=p.parse_args()
rows=json.loads((a.experiments/"v3.json").read_text())
gantry=next(r for r in rows if r["id"]=="gantry-reference")
probes=[dict(gantry,id="gantry-release-regrasp",release_cycle=True,split="probe"),
        dict(gantry,id="gantry-matched",matched=True,skip_preview=False,split="probe")]
for negative in json.loads((a.inputs/"negative-cases.json").read_text()):
    probes.append(dict(negative,fixture=gantry["fixture"],generation="v3",split="probe",record_samples=True,
        skip_preview=not negative.get("matched",False)))
with (a.experiments/"probes.json").open("x") as f:json.dump(probes,f,indent=2)
