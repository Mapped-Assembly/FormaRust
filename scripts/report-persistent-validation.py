"""Measured V1/V2/V3 outcomes, relative-pose slip, charts and recorded-state GIFs."""
import argparse
from collections import Counter
import hashlib
import json
from pathlib import Path
import subprocess
import sys
import numpy as np
import matplotlib
matplotlib.use("Agg")
import matplotlib.pyplot as plt
from PIL import Image, ImageDraw, ImageSequence

p=argparse.ArgumentParser();p.add_argument("root",type=Path);p.add_argument("output",type=Path)
p.add_argument("--sha",required=True);a=p.parse_args()
a.output.mkdir(parents=True,exist_ok=True)
media=a.output/"media";media.mkdir(exist_ok=True)
repo=Path(__file__).resolve().parents[1]
groups={f"{h}-{v}":json.loads((a.root/f"{h}-{v}/summary.json").read_text())
    for h in ["native","wasm"] for v in ["v1","v2","v3"]}
for key,rows in groups.items():
    assert len(rows)==21 and all(r["passed"] for r in rows),(key,[r["id"] for r in rows if not r["passed"]])
protocol=json.loads((a.root/"protocol.json").read_text())
selection=json.loads((a.root/"selection.json").read_text())

def quat(q):
    x,y,z,w=q
    return np.array([[1-2*(y*y+z*z),2*(x*y-z*w),2*(x*z+y*w)],
        [2*(x*y+z*w),1-2*(x*x+z*z),2*(y*z-x*w)],
        [2*(x*z-y*w),2*(y*z+x*w),1-2*(x*x+y*y)]])
def pose(o,object_id):
    obj=o["objects"][object_id]
    r=quat(o["tcp_rotation_scene_xyzw"])
    return (r.T@(np.array(obj["body_origin_scene_m"])-np.array(o["tcp_scene_m"]))*1000,
            r.T@quat(obj["rotation_scene_xyzw"]))
def raw_pose(sample,request,object_id):
    o=sample["observations"];body=request["scope"]["bodies"][object_id];site=request["scope"]["tcp_site"]
    pos=lambda prefix:np.array([o[f"{prefix}:{k}_mm"] for k in "xyz"])
    rot=lambda prefix:np.array([o[f"{prefix}:rotation_{i}"] for i in range(9)]).reshape(3,3)
    r=rot("site:"+site)
    return r.T@(pos("body:"+body)-pos("site:"+site)),r.T@rot("body:"+body)
def differences(base,current):
    return float(np.linalg.norm(current[0]-base[0])),float(np.degrees(np.arccos(
        np.clip((np.trace(base[1].T@current[1])-1)/2,-1,1))))
def observations(value):
    if isinstance(value,dict):
        if "objects" in value and "tcp_scene_m" in value:yield value
        else:
            for v in value.values():yield from observations(v)
    elif isinstance(value,list):
        for v in value:yield from observations(v)
def reports(value):
    if isinstance(value,dict):
        if isinstance(value.get("grasp_hold"),dict):yield value["grasp_hold"]
        for key,v in value.items():
            if key!="grasp_hold":yield from reports(v)
    elif isinstance(value,list):
        for v in value:yield from reports(v)
def diagnostic_codes(value):
    if isinstance(value,dict):
        d=value.get("fault_diagnostic")
        if isinstance(d,dict) and d.get("code"):yield d["code"]
        for v in value.values():yield from diagnostic_codes(v)
    elif isinstance(value,list):
        for v in value:yield from diagnostic_codes(v)
def times(value):
    if isinstance(value,dict):
        if isinstance(value.get("time_s"),(float,int)):yield value["time_s"]
        for v in value.values():yield from times(v)
    elif isinstance(value,list):
        for v in value:yield from times(v)

measurements={}
for group,rows in groups.items():
    measures=[]
    for row in rows:
        native=row["host"]=="native"
        full=json.loads((a.root/group/(row["id"]+"/result.json" if native else row["id"]+".json")).read_text())
        obs=list(observations(full))
        holds=list(reports(full))
        end=max(list(times(full))+[row["closure_start"]["time_s"]])
        measure={k:row.get(k) for k in ["id","split","closure_status","lift_status","retention_status",
            "lift_success","retention_success","closure_duration_s"]}
        measure["duration_s"]=end-row["closure_start"]["time_s"]
        measure["terminal_fault"]=any(row.get(k)=="faulted" for k in ["closure_status","lift_status","retention_status"])
        measure["fault_codes"]=sorted(set(diagnostic_codes(full)))
        measure["terminal_physical_fault"]=measure["terminal_fault"] and bool(measure["fault_codes"])
        measure["terminal_controller_fault"]=measure["terminal_fault"] and not measure["terminal_physical_fault"]
        measure["closure_peaks"]=row["measurements"]
        measure["loss_latched"]=any(h.get("loss_latched",False) for h in holds)
        measure["hold_statuses"]=dict(Counter(h["status"] for h in holds))
        measure["responses"]={key:max([h.get("response_counts",{}).get(key,0) for h in holds]+[0])
                              for key in ["hold","tighten","unload","freeze"]}
        for key in ["peak_translation_mm","peak_rotation_deg","peak_jaw_force_n","peak_penetration_mm"]:
            measure["controller_"+key]=max([h[key] for h in holds if h.get(key) is not None],default=None)
        if row["closure_status"]=="completed":
            base=pose(row["postclosure"],row["object_id"])
            start=row["postclosure"]["time_s"]
            if native:
                slips=[differences(base,pose(o,row["object_id"])) for o in obs if o["time_s"]>=start]
            else:
                request=json.loads((Path(row["fixture"])/"observation.json").read_text())
                raw=json.loads((a.root/group/(row["id"]+"-samples.json")).read_text())
                slips=[differences(base,raw_pose(s,request,row["object_id"])) for s in raw if s["time_s"]>=start]
                end=max(end,max(s["time_s"] for s in raw))
                measure["duration_s"]=end-row["closure_start"]["time_s"]
            measure["tcp_relative_translation_mm"]=max((s[0] for s in slips),default=0)
            measure["tcp_relative_rotation_deg"]=max((s[1] for s in slips),default=0)
        else:
            measure["tcp_relative_translation_mm"]=None
            measure["tcp_relative_rotation_deg"]=None
        measures.append(measure)
    measurements[group]=measures

def counts(rows):
    return dict(n=len(rows),closure=dict(Counter(r["closure_status"] for r in rows)),
        terminal_faults=sum(r["terminal_fault"] for r in rows),
        terminal_physical_faults=sum(r["terminal_physical_fault"] for r in rows),
        terminal_controller_faults=sum(r["terminal_controller_fault"] for r in rows),lifts=sum(r["lift_success"] for r in rows),
        retained=sum(r["retention_success"] for r in rows),loss_detected=sum(r["loss_latched"] for r in rows),
        lift_status=dict(Counter(r["lift_status"] for r in rows)),
        retention_status=dict(Counter(r["retention_status"] for r in rows)))
metrics={name:{subset:counts([r for r in rows if pred(r)]) for subset,pred in [
    ("all",lambda r:True),("original_failures",lambda r:r["id"].startswith("failure-")),
    ("references",lambda r:r["id"].startswith("reference-")),("gantry",lambda r:r["id"].startswith("gantry")),
    ("held_out",lambda r:r["split"]=="held_out")]} for name,rows in measurements.items()}
integrity=[]
v1={r["id"]:r for r in groups["native-v1"]}
for name in ["hold-2n-all","hold-5n-all"]:
    for row in json.loads((a.root/(name+".json")).read_text()):
        source=Path(v1[row["id"]]["fixture"]);dest=Path(row["fixture"])
        before=json.loads((source/"configuration.json").read_text())
        after=json.loads((dest/"configuration.json").read_text());after.pop("contact_control")
        assert before==after
        old=json.loads((source/"machine-package.json").read_text())
        new=json.loads((dest/"machine-package.json").read_text())
        new["adapter"]["configuration_sha256"]=old["adapter"]["configuration_sha256"]
        for action in new["actions"]:action["completion"].pop("contact_control",None)
        assert old==new
        files={}
        for f in source.rglob("*"):
            if not f.is_file() or f.name in ["configuration.json","machine-package.json","observation.json"]:continue
            rel=f.relative_to(source);assert f.read_bytes()==(dest/rel).read_bytes()
            files[str(rel)]=hashlib.sha256(f.read_bytes()).hexdigest()
        integrity.append(dict(id=row["id"],policy=name,physical_sha256=files))
probes={h:json.loads((a.root/f"{h}-probes/summary.json").read_text()) for h in ["native","wasm"]}
for h,rows in probes.items():
    assert len(rows)==4 and all(r["passed"] for r in rows),(h,[(r["id"],r.get("error")) for r in rows])
    assert rows[0]["release_regrasp_verified"] and rows[1]["matched_prediction_verified"]
    assert all(r["closure_status"]=="timed_out" for r in rows[2:])
summary=dict(tested_sha=a.sha,metrics=metrics,selection=selection,protocol=protocol,
    engine_versions={"native":"3.3.7","wasm":"4.1.0"},provider_calls=0)
for name,value in [("summary",summary),("measurements",measurements),("integrity",integrity)]:
    (a.output/(name+".json")).write_text(json.dumps(value,indent=2)+"\n")
colors=["#c45b55","#278b8b","#7754ad"]
fig,axes=plt.subplots(1,2,figsize=(14,5),layout="constrained")
for ax,host in zip(axes,["native","wasm"]):
    for i,v in enumerate(["v1","v2","v3"]):
        m=metrics[f"{host}-{v}"]["all"]
        values=[m["closure"].get("completed",0),m["terminal_faults"],m["closure"].get("timed_out",0),m["lifts"],m["retained"]]
        ax.bar(np.arange(5)+(i-1)*.25,values,.25,label=v.upper(),color=colors[i])
    ax.set_xticks(range(5),["Closures","Terminal faults\n(any phase)","Timeouts","Lifts","Retained"])
    ax.set_title(host+" — 21 configurations (includes 3 tuning)");ax.legend();ax.set_ylim(0,22)
fig.savefig(media/"outcomes.png",dpi=150);plt.close(fig)
for host in ["native","wasm"]:
    fig,axes=plt.subplots(2,2,figsize=(16,10),layout="constrained")
    keys=[("peak_sampled_jaw_force_n","Closure peak jaw force (N)"),("peak_sampled_penetration_mm","Closure peak penetration (mm)"),
          ("tcp_relative_translation_mm","Postclosure TCP-relative translation (mm)"),("tcp_relative_rotation_deg","Postclosure TCP-relative rotation (degrees)")]
    for ax,(key,title) in zip(axes.flat,keys):
        for i,v in enumerate(["v1","v2","v3"]):
            rows=measurements[f"{host}-{v}"]
            values=[r["closure_peaks"].get(key) if key.startswith("peak_sampled") else r[key] for r in rows]
            ax.bar(np.arange(21)+(i-1)*.25,[np.nan if x is None else x for x in values],.25,label=v.upper(),color=colors[i])
        ax.set_xticks(range(21),[r["id"].replace("failure-","F").replace("reference-","R").replace("gantry-reference","G") for r in rows],rotation=75)
        ax.set_title(title);ax.legend();ax.grid(axis="y",alpha=.2)
    fig.suptitle(host+": measured values; absent slip bars mean closure did not complete")
    fig.savefig(media/(host+"-measurements.png"),dpi=150);plt.close(fig)

for case in ["failure-5101","failure-5108","reference-5105","gantry-reference"]:
    clips=[]
    for v in ["v1","v2","v3"]:
        row=next(r for r in groups["native-"+v] if r["id"]==case)
        dest=media/f"{case}-{v}.gif"
        run=subprocess.run([sys.executable,str(repo/"scripts/render-manipulation-evidence.py"),row["fixture"],
            str(a.root/f"native-{v}"/case/"render.json"),str(dest)],capture_output=True,text=True)
        (media/f"{case}-{v}.log").write_text(run.stdout+run.stderr);assert run.returncode==0,run.stderr
        with Image.open(dest) as im:clips.append([f.convert("RGB") for f in ImageSequence.Iterator(im)])
    frames=[]
    for i in range(max(map(len,clips))):
        canvas=Image.new("RGB",(960,270),"#18232b");draw=ImageDraw.Draw(canvas)
        for j,clip in enumerate(clips):
            canvas.paste(clip[min(i,len(clip)-1)],(320*j,30))
            draw.text((320*j+5,8),f"V{j+1}"+(" [ended]" if i>=len(clip) else ""),fill="white")
        frames.append(canvas)
    frames[0].save(media/(case+"-comparison.gif"),save_all=True,append_images=frames[1:],duration=80,loop=0)

lines=["# P5.3 V3 — persistent grasp validation",f"\nTested implementation: `{a.sha}`. No paid inference or provider calls.",
    "\n## Outcomes", "\nClosure, physical lift, retained lift, controller loss and terminal faults are distinct outcomes.",
    "\n| Host / generation / subset | N | Closure status | Terminal physical / controller faults | Lifts | Retained | Loss latched |",
    "|---|---:|---|---|---:|---:|---:|"]
for name,subsets in metrics.items():
    for subset,m in subsets.items():
        lines.append(f"| {name} / {subset} | {m['n']} | {m['closure']} | {m['terminal_physical_faults']} / {m['terminal_controller_faults']} | {m['lifts']} | {m['retained']} | {m['loss_detected']} |")
lines+=["\n## Selection and interpretation",f"\nSelected `{selection['selected']}` using the predeclared rule: {selection['rule']}",
    f"\nTuning scores (negative retained lifts, terminal faults, negative closures, name): `{selection['scores']}`.",
    "\nTuning cases are failure-5101, failure-5107 and reference-5102. All other 18 configurations are held out for this selection. "
    "These benchmarks have historical results; held out does not mean previously unseen. Both tuning policies and all unsuccessful outcomes are retained.",
    "\nV1 has fixed-target closure; V2 uses the prior 15 N contact-aware closure with no persistent hold; "
    "V3 uses the same closure maximum/rates plus the selected hold minimum. Slip warning/loss: 2/8 mm and 10/30 degrees; loss dwell 0.1 s. "
    "The reference is the first body of the package's first jaw group. This is fixture policy, not robot-specific runtime logic.",
    "\nThe protocol commands TCP +50 mm in scene Y, requires payload rise ≥30 mm, waits 1 s and requires retained rise ≥30 mm with height change ≤10 mm. "
    "A completed arm action alone is not a successful lift.",
    "\n## Persistent state and regression checks",
    "\nNative and WASM observations expose `grasp_hold`; Goose observe passes it through and get_contacts includes it explicitly. "
    "It reports measured relative translation/rotation, jaw forces, latched loss, cumulative peaks and actual control-response counts. "
    "`stable_grasp_verified` remains false: controller holding does not certify the task.",
    "\nDedicated controller tests cover force tightening during movement, overload unloading during waiting, translational and rotational warnings/loss, "
    "common rigid rotation, missing telemetry, malformed rotations, interrupted-contact recovery, explicit release, regrasp and terminal-fault stop. "
    "Goose has a regression for preserving latched loss and unknown evidence without a motion call.",
    "\nBoth-host real gantry probes verify explicit release/regrasp, matched preview isolation, and direct/matched empty-space timeout unloading. "
    "Synthetic telemetry tests are controller tests, not claimed as physical perturbation experiments.",
    "\n## Measurement semantics",
    "\nClosure force/penetration peaks are recorded every physics step, including rejected terminal samples. "
    "Independent postclosure slip uses payload pose relative to measured TCP, baseline at closure completion: native accepted observations at 20 ms, WASM diagnostic steps at 2 ms "
    "(including the final rejected sample). Rotation is the SO(3) geodesic angle, translation the relative-vector norm. "
    "Missing slip values mean no completed closure, not zero slip. V3 additionally reports every-accepted-step controller-reference peaks; its jaw-body reference differs from the TCP metric.",
    "\nForce thresholds are feedback thresholds, not instantaneous force caps. V3 regulation continues through arm movement and idle waits. "
    "Missing telemetry unloads and eventually latches loss; latched loss prevents renewed tightening. Explicit gripper commands clear the old grasp and regrasp establishes a new baseline. "
    "Terminal faults stop simulation; retained last controls are not a hardware de-energization guarantee.",
    "\nPhysical files, masses, force limits, solver settings and constraints were verified unchanged against the restored content-addressed V2 evidence inputs. "
    "Native MuJoCo 3.3.7 and WASM 4.1.0 are different engines; no cross-host numerical equivalence is claimed.",
    "\n## Per-case measurements", "\n| Group | Case | Closure | Lift / retention | Any terminal fault | Closure peak N / mm | TCP slip mm / deg | Duration s | Loss | Responses |",
    "|---|---|---|---|---|---|---|---:|---|---|"]
for name,rows in measurements.items():
    for r in rows:
        fmt=lambda x:"n/a" if x is None else f"{x:.3f}"
        peak=r["closure_peaks"]
        lines.append(f"| {name} | {r['id']} | {r['closure_status']} | {r['lift_success']} / {r['retention_success']} | {r['terminal_fault']} | "
            f"{peak['peak_sampled_jaw_force_n']:.3f} / {peak['peak_sampled_penetration_mm']:.3f} | "
            f"{fmt(r['tcp_relative_translation_mm'])} / {fmt(r['tcp_relative_rotation_deg'])} | {r['duration_s']:.3f} | {r['loss_latched']} | {r['responses']} |")
lines+=["\n## Measured charts and recorded-state GIFs",
    "\nGIFs render recorded native MuJoCo poses without simulation stepping or interpolation. Ended clips hold the last recorded valid pose. "
    "They compare equal frame indices, not synchronized simulation time; numerical durations are above."]
for name in ["outcomes","native-measurements","wasm-measurements"]:lines.append(f"\n![{name}](media/{name}.png)")
for name in ["failure-5101","failure-5108","reference-5105","gantry-reference"]:lines.append(f"\n![{name}](media/{name}-comparison.gif)")
lines+=["\n## Reproduction",
    "\nRestore the existing `evidence/embodied-p5.3` input blobs with `scripts/reproduce-contact-fixtures.py`; "
    "run `prepare-persistent-validation.py`, both tuning manifests, `select-persistent-policy.py`, then `validate-contact-closure.py` / `.mjs` with v1/v2/v3 manifests. "
    "Use fresh output directories; outputs are never overwritten. `prepare-persistent-probes.py` creates the four additional probes.",
    "\nKeep PR #65 draft pending review. No autonomous success improvement is claimed from closure completion alone."]
(a.output/"report.md").write_text("\n".join(lines)+"\n")
print(json.dumps(summary,indent=2))
