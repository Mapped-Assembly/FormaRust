"""Build data-derived charts, integrity evidence and the P5.3 validation report."""
import argparse
from collections import Counter
import gzip
import hashlib
import json
from pathlib import Path
import statistics
import subprocess
import sys

p=argparse.ArgumentParser()
p.add_argument("raw",type=Path)
p.add_argument("output",type=Path)
p.add_argument("--sha",required=True)
a=p.parse_args()
repo=Path(__file__).resolve().parents[1]
a.output.mkdir(parents=True,exist_ok=True)
groups={f"{host}-{kind}":json.loads((a.raw/f"final-{host}-{kind}"/"summary.json").read_text())
        for host in ["native","wasm"] for kind in ["legacy","selected","matched"]}
for name,rows in groups.items():
    assert len(rows)==21 and all(r["passed"] for r in rows),(name,[r["id"] for r in rows if not r["passed"]])
    for r in rows:
        if "retention_status" not in r:
            retention=r.get("retention")
            r["retention_status"]="not_attempted" if retention is None else (
                "faulted" if retention.get("ok") is False or retention.get("status")=="faulted" else "completed")
selection=json.loads((a.raw/"selection.json").read_text())
protocol=json.loads((a.raw/"protocol.json").read_text())
for rows in groups.values():
    for r in rows:
        r.setdefault("split","tuning" if r["id"].removeprefix("matched-") in protocol["tuning_cases"] else "held_out")
        completion=(r["closure"].get("completion") if r["host"]=="native" else r.get("closure_completion")) or {}
        request=json.loads((Path(r["fixture"])/"observation.json").read_text())
        r["sustained_dwell_s"]=completion.get("dwell_s",0)
        r["target_contact_completed"]=completion.get("contact_object")==request["scope"]["bodies"][r["object_id"]]
integrity=[]
for case in json.loads((a.raw/"selected-cases.json").read_text()):
    legacy=next(c for c in json.loads((a.raw/"legacy-cases.json").read_text()) if c["id"]==case["id"])
    old,new=Path(legacy["fixture"]),Path(case["fixture"])
    before=json.loads((old/"configuration.json").read_text())
    after=json.loads((new/"configuration.json").read_text());after.pop("contact_control")
    assert before==after
    old_package=json.loads((old/"machine-package.json").read_text())
    new_package=json.loads((new/"machine-package.json").read_text())
    new_package["adapter"]["configuration_sha256"]=old_package["adapter"]["configuration_sha256"]
    for action in new_package["actions"]:
        action["completion"].pop("contact_control",None)
    assert old_package==new_package
    old_observation=json.loads((old/"observation.json").read_text())
    new_observation=json.loads((new/"observation.json").read_text())
    new_observation["identity"]["configuration_sha256"]=old_observation["identity"]["configuration_sha256"]
    assert old_observation==new_observation
    unchanged={}
    for file in old.rglob("*"):
        if not file.is_file():continue
        relative=file.relative_to(old)
        if str(relative) in ["configuration.json","machine-package.json","observation.json"]:continue
        assert file.read_bytes()==(new/relative).read_bytes()
        unchanged[str(relative)]=hashlib.sha256(file.read_bytes()).hexdigest()
    integrity.append(dict(id=case["id"],unchanged_physical_files=unchanged,configuration_except_policy_unchanged=True))
frozen=json.loads(Path("/tmp/forma60-evidence/frozen-suite.json").read_text())
for fixture in frozen["fixtures"]:
    path=Path(f"/tmp/forma60-evidence/live/{fixture['seed']}/fixture")
    assert {f.relative_to(path).as_posix():hashlib.sha256(f.read_bytes()).hexdigest() for f in path.rglob("*") if f.is_file()}==fixture["fixture_sha256"]

def counts(rows):
    return dict(n=len(rows),closures=dict(Counter(r["closure_status"] for r in rows)),
        lifts=sum(r["lift_success"] for r in rows),retentions=sum(r["retention_success"] for r in rows),
        lift_status=dict(Counter(r["lift_status"] for r in rows)),
        retention_status=dict(Counter(r["retention_status"] for r in rows)))
metrics={}
for name,rows in groups.items():
    metrics[name]={subset:counts([r for r in rows if condition(r)]) for subset,condition in [
        ("all",lambda r:True),("original_failures",lambda r:"failure-" in r["id"]),
        ("references",lambda r:"reference-" in r["id"]),
        ("gantry",lambda r:"gantry" in r["id"]),
        ("held_out",lambda r:r.get("split")=="held_out")]}
    if name.endswith("matched"):assert all(r.get("matched_prediction_verified") for r in rows)
summary=dict(tested_sha=a.sha,metrics=metrics,selection=selection,provider_calls=0,
    engine_versions={"native":"3.3.7","wasm":"4.1.0"},frozen_fixtures_verified=12)
negative={host:json.loads((a.raw/f"{host}-negative/summary.json").read_text()) for host in ["native","wasm"]}
for host,rows in negative.items():
    for r in rows:
        r.setdefault("retention_status","not_attempted")
        assert r["passed"] and r["closure_status"]=="timed_out"
        receipt=r["closure"]["receipt"] if host=="native" else r["closure"]
        assert receipt["contact_control"]["opening_controls_applied"]
summary["negative_timeout_regressions"]={host:counts(rows) for host,rows in negative.items()}

# Static-support pair force is independently measured from scoped observation pairs.
# This is at recorded batch cadence (20 ms), not the every-step nonjaw proxy.
import mujoco
for row in groups["native-selected"]+groups["native-legacy"]:
    fixture=Path(row["fixture"])
    model=mujoco.MjModel.from_xml_path(str(fixture/"model.xml"))
    request=json.loads((fixture/"observation.json").read_text())
    body=model.body(request["scope"]["bodies"][row["object_id"]]).id
    payload={model.geom(i).name for i in range(model.ngeom) if model.geom_bodyid[i]==body}
    def static(b):
        while b:
            if model.body_jntnum[b] or model.body_mocapid[b]>=0:return False
            b=model.body_parentid[b]
        return True
    support={model.geom(i).name for i in range(model.ngeom) if static(model.geom_bodyid[i])}
    obs=row["closure"].get("recorded_observations",[])
    forces=[]
    for o in obs:
        values=o.get("contact_pair_force_n",[])
        forces.append(sum(force for pair,force in zip(o.get("contact_pairs",[]),values)
            if force is not None and any(g in payload for g in pair) and any(g in support for g in pair)))
    row["recorded_peak_payload_static_support_n"]=max(forces,default=None)
    row["sustained_dwell_s"]=(row["closure"].get("completion") or {}).get("dwell_s",0)

import matplotlib
matplotlib.use("Agg")
import matplotlib.pyplot as plt
import numpy as np
plt.rcParams.update({"font.size":9})
media=a.output/"media";media.mkdir(exist_ok=True)
legacy={r["id"]:r for r in groups["native-legacy"]}
regulated={r["id"]:r for r in groups["native-selected"]}
ids=list(legacy)
fig,axes=plt.subplots(2,2,figsize=(16,10),layout="constrained")
for ax,(key,title,unit) in zip(axes.flat,[
    ("peak_sampled_jaw_force_n","Peak jaw-side force","N"),
    ("peak_sampled_object_nonjaw_force_n","Peak payload/nonjaw force (support proxy)","N"),
    ("peak_sampled_penetration_mm","Peak penetration (hard limit unchanged)","mm"),
    ("closure_duration_s","Closure duration","s")]):
    x=np.arange(len(ids))
    def values(rows):return [rows[i][key] if key=="closure_duration_s" else rows[i]["measurements"][key] for i in ids]
    ax.bar(x-.18,values(legacy),.36,label="Legacy",color="#c45b55")
    ax.bar(x+.18,values(regulated),.36,label="Regulated B",color="#278b8b")
    ax.set_xticks(x,[i.replace("failure-","F").replace("reference-","R").replace("gantry-","G-") for i in ids],rotation=75)
    ax.set_title(title);ax.set_ylabel(unit);ax.grid(axis="y",alpha=.2);ax.legend()
    if key=="peak_sampled_penetration_mm":ax.axhline(3,color="black",linestyle="--")
fig.suptitle("P5.3 native measured closure — all configurations; fault samples retained")
fig.savefig(media/"closure-comparison.png",dpi=150);plt.close(fig)
fig,axes=plt.subplots(1,2,figsize=(12,5),layout="constrained")
for ax,host in zip(axes,["native","wasm"]):
    labels=["Closure completed","Terminal closure fault","Timeout","Lift success","Retained 1 s"]
    for offset,kind,color in [(-.18,"legacy","#c45b55"),(.18,"selected","#278b8b")]:
        rows=groups[f"{host}-{kind}"]
        values=[sum(r["closure_status"]==s for r in rows) for s in ["completed","faulted","timed_out"]]+[
            sum(r["lift_success"] for r in rows),sum(r["retention_success"] for r in rows)]
        ax.bar(np.arange(5)+offset,values,.36,label=kind,color=color)
    ax.set_xticks(range(5),labels,rotation=25,ha="right");ax.set_ylim(0,22)
    ax.set_title(f"{host}: 21 cases, including tuning subset");ax.legend();ax.grid(axis="y",alpha=.2)
fig.savefig(media/"outcomes.png",dpi=150);plt.close(fig)

# Render physical recorded states only, then combine without motion interpolation.
from PIL import Image,ImageDraw,ImageSequence
for case_id in ["failure-5101","failure-5108","reference-5102","gantry-reference"]:
    clips=[]
    for kind in ["legacy","selected"]:
        row=next(r for r in groups["native-"+kind] if r["id"]==case_id)
        source=a.raw/f"final-native-{kind}"/case_id
        destination=media/f"{case_id}-{kind}.gif"
        run=subprocess.run([sys.executable,str(repo/"scripts/render-manipulation-evidence.py"),
            row["fixture"],str(source/"render.json"),str(destination)],capture_output=True,text=True)
        (media/f"{case_id}-{kind}.log").write_text(run.stdout+run.stderr)
        assert run.returncode==0,run.stderr
        with Image.open(destination) as image:
            clips.append([frame.convert("RGB") for frame in ImageSequence.Iterator(image)])
    frames=[]
    for i in range(max(map(len,clips))):
        canvas=Image.new("RGB",(640,270),"#18232b");draw=ImageDraw.Draw(canvas)
        for side,(clip,label) in enumerate(zip(clips,["Legacy","Regulated policy B"])):
            canvas.paste(clip[min(i,len(clip)-1)],(side*320,30))
            draw.text((side*320+6,8),label+(" [ended]" if i>=len(clip) else ""),fill="white")
        frames.append(canvas)
    frames[0].save(media/f"{case_id}-comparison.gif",save_all=True,append_images=frames[1:],duration=100,loop=0)

(a.output/"summary.json").write_text(json.dumps(summary,indent=2)+"\n")
(a.output/"fixture-integrity.json").write_text(json.dumps(integrity,indent=2)+"\n")
(a.output/"measurement-summary.json").write_text(json.dumps({name:[{k:r.get(k) for k in [
    "id","split","closure_status","closure_duration_s","measurements","sustained_dwell_s","target_contact_completed","recorded_peak_payload_static_support_n",
    "lift_status","lift_rise_m","lift_success","retention_status","retained_rise_m","retention_success"]} for r in rows] for name,rows in groups.items()},indent=2)+"\n")
lines=["# P5.3 — Contact-aware closure validation",f"\nTested source: `{a.sha}`. No LLM inference or paid APIs.",
    "\n## Finding",
    "\nContact-aware closure reduces the original closure guard failures, but does **not** establish reliable grasp success. The selected policy has lift/retention regressions and force-threshold overshoot. Keep it experimental and keep this PR draft.",
    "\n| Host | Original failures: regulated closure outcomes | Original failures: retained lifts | References: regulated lifts / retained |",
    "|---|---|---:|---|"]
for host in ["native","wasm"]:
    failures=metrics[host+"-selected"]["original_failures"]
    refs=metrics[host+"-selected"]["references"]
    lines.append(f"| {host} | {failures['closures']} | {failures['retentions']}/8 | {refs['lifts']}/12 / {refs['retentions']}/12 |")
for host in ["native","wasm"]:
    old={r["id"]:r for r in groups[host+"-legacy"]}
    regressions=[r["id"] for r in groups[host+"-selected"] if old[r["id"]]["retention_success"] and not r["retention_success"]]
    lines.append(f"\n{host} same-host retention regressions: **{', '.join(regressions) or 'none'}**.")
lines += [
    "\n## Experimental policy and holdout",
    "\nTwo policies were declared before evaluation: A = 5 N, approach 0.2, unload 1.0, penetration warning 0.50; B = 15 N, approach 0.4, unload 1.0, warning 0.65. Rates are fractions of package-declared actuator rates. Opening coordinates come from the existing authorized opening action.",
    "\nTuning only: failure-5101, failure-5107, reference-5102. A had two terminal release-deadline faults and one completed/retained reference. B completed all three closures, but neither original failed configuration lifted successfully. The predeclared rule selected B for fewer terminal faults and more closures. All remaining 18 configurations were held out. All tuning outcomes are retained; reruns of tuning cases are not held-out evidence.",
    "\n## Outcomes — closure, lift and retention are separate",
    "\nLift experiment: command the current TCP 50 mm upward in scene Y, require payload rise >=30 mm, then idle for 1 s and require >=30 mm retained rise with <=10 mm change. This is an external measurement protocol, not runtime robot logic or the full P5 autonomous task.",
    "\n| Host / mode / subset | N | Closure statuses | Successful lifts | Retained | Lift action statuses | Retention action statuses |",
    "|---|---:|---|---:|---:|---|---|"]
for name,subsets in metrics.items():
    for subset,m in subsets.items():
        if name.endswith("matched") and subset!="all":continue
        lines.append(f"| {name} / {subset} | {m['n']} | {m['closures']} | {m['lifts']} | {m['retentions']} | {m['lift_status']} | {m['retention_status']} |")
lines+=["\n## Every configuration",
    "\nEvery-step peak values below include diagnostic-only rejected terminal samples. Nonjaw force is the peak per eligible payload against all nonjaw bodies, not just a named table. Separate native static-support pair measurements at 20 ms cadence and actual sustained dwell values are in `measurement-summary.json`. A fault receipt's timestamp is last-valid time; its rejected diagnostic sample is one timestep later.",
    "\n| Host / mode | Case | Split | Closure | Peak jaw N | Peak nonjaw N | Peak depth mm | Duration s | Contact dwell s | Lift / retention |",
    "|---|---|---|---|---:|---:|---:|---:|---:|---|"]
for name in ["native-legacy","native-selected","wasm-legacy","wasm-selected"]:
    for r in groups[name]:
        m=r["measurements"]
        lines.append(f"| {name} | {r['id']} | {r.get('split','baseline')} | {r['closure_status']} | "
            f"{m['peak_sampled_jaw_force_n']:.4f} | {m['peak_sampled_object_nonjaw_force_n']:.4f} | "
            f"{m['peak_sampled_penetration_mm']:.6f} | {r['closure_duration_s']:.3f} | {r['sustained_dwell_s']:.3f} | {r['lift_success']} / {r['retention_success']} |")
lines+=["\n## Canonical controller and matched P5.2 previews",
    "\nNative and WASM share `Execution::tick`, `regulated_controls`, completion dwell and the original hard guards. P5.2 forks this same Execution and uses the same host physics-step function with complete integration state. All 21 exact opening/initially-solved-reaching/regulated-closing sequences were tested on each host. Preview queries were repeated identically and did not change live observations; WASM also checks the entire integration vector and scheduler snapshot. Exact matched terminal physical diagnostics ignore only the caller request ID. Budget-limited predictions remain unknown and are not counted as matched successes.",
    "\n| Host | Matched case | Prediction | Actual closure |",
    "|---|---|---|---|"]
for host in ["native","wasm"]:
    for r in groups[host+"-matched"]:
        lines.append(f"| {host} | {r['id']} | {r['prediction']['dynamic']['status']} | {r['closure_status']} |")
lines+=["\n## Residual commands and defects corrected",
    "\n- Formatted the new implementation and fixed the test lint failure.",
    "- Malformed/negative contact-pair telemetry is unknown rather than permission to tighten or complete.",
    "- Original regulated timeouts left residual closing commands. Timeout now initiates rate-bounded unloading and returns recoverably only after opening commands have been applied through a validated step. A two-second release deadline is terminal; tuning policy A exposed this limitation and those faults remain in the evidence.",
    "- Terminal faults/cancellation do not step or attempt recovery from invalid state. The stopped simulator retains the last controls. This is not a hardware de-energization guarantee.",
    "- Legacy fixed-target closure behavior and original fault times are checked; diagnostic measurements add no actuation.",
    "- Integer-valued policy coordinates (XYZ gantry) initially failed raw JSON equality after float serialization. Validation now compares deserialized policy values while retaining the exact configuration hash pin; the failed startup attempts remain in the evidence.",
    "- P5.2 now distinguishes controller-only terminal failure from a rejected physical sample and includes the closure controller/measurement summary. Matched successful closures compare these summaries exactly, not merely status strings.",
    "\nReal empty-space gantry negative regressions: both original and matched proposals timed out on both hosts after 12.832 s of closure/release. Both applied declared opening controls, remained valid for a subsequent 0.2 s idle wait, and reported zero jaw force; no closure, lift or retention success was claimed. These two cases per host are separate from the 21-case evaluation.",
    "\n## Constraints and limitations",
    "\nAll twelve frozen fixture hashes were verified. Derived configurations differ only by policy, and machine/observation pins are repinned by `prepare-regulated-closure.py`; physical files are byte-identical. Physical limits, actuator force limits, masses, geometry, solver settings and timestep were unchanged. No robot/object-specific runtime coordinates or logic were introduced.",
    "\nNative MuJoCo 3.3.7 and WASM 4.1.0 remain different engine versions. Outcomes and numerical differences are retained per host. Force thresholds are feedback thresholds, not hard force caps; peaks can overshoot. Regulation stops after closure completion. Subsequent transport can lose contact or trigger a physical guard. Successful closure alone must not be reported as a successful lift or autonomous improvement.",
    "\n## Comparison charts and actual-state GIFs",
    "\nCharts are calculated directly from measured JSON. GIFs render recorded joint/body poses through MuJoCo without stepping or interpolating new trajectories; ended clips hold their final valid frame and do not fabricate a fault state.",
    "\n![Measured closure comparison](media/closure-comparison.png)",
    "\n![Outcomes](media/outcomes.png)"]
for case_id in ["failure-5101","failure-5108","reference-5102","gantry-reference"]:
    lines.append(f"\n### {case_id}\n![{case_id} actual closure comparison](media/{case_id}-comparison.gif)")
(a.output/"report.md").write_text("\n".join(lines)+"\n")
print(json.dumps(summary,indent=2))
