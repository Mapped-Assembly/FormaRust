import importlib.util
import json
from pathlib import Path
repo=Path("/mnt/c/Users/isaya/code_projects/mapped-assembly/runtime-integration/FormaRust")
root=Path("/tmp/forma65-evidence")
spec=importlib.util.spec_from_file_location("prepare",repo/"scripts/prepare-regulated-closure.py")
mod=importlib.util.module_from_spec(spec);spec.loader.exec_module(mod)
cases=json.loads(Path("/tmp/forma63-evidence/cases.json").read_text())
gantry=dict(id="gantry-reference",fixture=str(repo/"fixtures/grasp-gantry"),
    session=str(repo/"evidence/embodied-manipulation/traces/final--gantry-final-native.json.gz"),
    object_id="cube",expected="completed")
cases.append(gantry)
(root/"legacy-cases.json").write_text(json.dumps([dict(c,legacy=True) for c in cases],indent=2))
# Predeclared tuning subset: two difficult cases and one successful reference.
# All other cases are held out until a single policy is selected.
tuning={"failure-5101","failure-5107","reference-5102"}
policies=[
    ("policy-a",5.0,.2,1.0,.5),
    ("policy-b",15.0,.4,1.0,.65),
]
for name,force,approach,unload,depth in policies:
    derived={}
    selected=[]
    for c in cases:
        source=Path(c["fixture"])
        if str(source) not in derived:
            target=root/"fixtures"/name/source.parent.name if "live" in source.parts else root/"fixtures"/name/"gantry"
            target.parent.mkdir(parents=True,exist_ok=True)
            if not target.exists():
                mod.prepare(source,target,"close_gripper","open_gripper",force,approach,unload,depth)
            derived[str(source)]=str(target)
        selected.append(dict(c,fixture=derived[str(source)],policy=name,split="tuning" if c["id"] in tuning else "held_out"))
    (root/f"{name}-tuning.json").write_text(json.dumps([c for c in selected if c["split"]=="tuning"],indent=2))
    (root/f"{name}-all.json").write_text(json.dumps(selected,indent=2))
(root/"protocol.json").write_text(json.dumps(dict(
    tuning_cases=sorted(tuning),policies=policies,
    selection="Prefer fewer terminal closure faults, then more completed closures; tie chooses lower force policy A.",
    lift="Scene Y +50mm; pass if payload rises >=30mm; retain for 1s with <=10mm height loss.",
    constraints="Only policy and configuration pins change. Models, masses, geometry, limits and solver unchanged.",
    sampled_metrics="Canonical every-physics-step peaks, including rejected fault sample; object/nonjaw force is a support-force proxy including all nonjaw contacts.",
),indent=2))
