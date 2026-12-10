"""Publish measured P5.4 trials, raw attempts and recorded-state GIFs."""
import argparse
import gzip
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys

os.environ.setdefault("MPLBACKEND","Agg")
import matplotlib.pyplot as plt
from PIL import Image, ImageDraw

p=argparse.ArgumentParser()
p.add_argument("root",type=Path);p.add_argument("attempt");p.add_argument("output",type=Path);p.add_argument("--sha",required=True)
a=p.parse_args();repo=Path(__file__).resolve().parents[1]
a.output.mkdir(parents=True,exist_ok=False)
media=a.output/"media";media.mkdir()
build=a.root/"repo"
runtime_sources=["crates/forma-core/src/execution.rs","crates/forma-core/src/trajectory.rs",
    "crates/forma-service/src/physics.rs","crates/forma-wasm/src/lib.rs","bindings/browser/index.js"]
source_hashes={}
for name in runtime_sources:
    assert (repo/name).read_text()==(build/name).read_text(),name
    source_hashes[name]=hashlib.sha256((build/name).read_bytes()).hexdigest()
def digest(path):return hashlib.sha256(path.read_bytes()).hexdigest()
provenance=dict(tested_sha=a.sha,normalized_runtime_sources_match_build=source_hashes,
    native_binary_sha256=digest(build/"target/debug/forma-service"),
    wasm_sha256=digest(build/"bindings/browser/pkg/forma_wasm_bg.wasm"),
    provider_calls=0,selected_attempt=a.attempt,engine_versions=dict(native="3.3.7",wasm="4.1.0"))
(a.output/"provenance.json").write_text(json.dumps(provenance,indent=2)+"\n")
rows=[r for host in ["native","wasm"] for r in json.loads((a.root/a.attempt/host/"summary.json").read_text())]
metrics=[];totals={}
for host in ["native","wasm"]:
    counts=dict(matched=0,true_positive=0,true_negative=0,false_positive=0,false_negative=0,indeterminate=0,rejected=0,ik_rejected=0)
    for r in [r for r in rows if r["host"]==host]:
        pred=r.get("prediction",{}).get("result",{});status=pred.get("status","rejected")
        receipt=r.get("actual",{}).get("result",{}).get("receipt",{})
        actual=receipt.get("status","not_executed")
        unknown=status in ["preview_budget_exhausted","indeterminate_contact_telemetry","unavailable"]
        if unknown:counts["indeterminate"]+=1
        elif status=="ik_not_established":counts["ik_rejected"]+=1
        elif status=="rejected":counts["rejected"]+=1
        else:
            adverse=status in ["predicted_physical_fault","predicted_controller_fault","predicted_grasp_loss","preview_action_not_completed"]
            actual_adverse=actual!="completed" or r.get("actual_grasp_loss",False)
            counts["matched"]+=1
            counts[("true_" if adverse==actual_adverse else "false_")+("positive" if adverse else "negative")]+=1
        metrics.append(dict(host=host,id=r["id"],forecast=status,actual=actual,passed=r["passed"],
            predicted_loss=pred.get("predicted_grasp_loss"),actual_loss=r.get("actual_grasp_loss"),
            forecast_steps=pred.get("physics_steps"),actual_steps=r.get("actual_steps"),
            forecast_simulated_s=pred.get("simulated_seconds"),preview_wall_s=r.get("preview_wall_s"),
            actual_wall_s=r.get("actual_wall_s"),forecast_peak_mm=pred.get("peak_sampled_penetration_mm"),
            actual_peak_mm=r.get("actual_peak_penetration_mm"),
            evidence_pairs=[x["geometry_pair"] for x in pred.get("contact_changes",[])]))
    counts["accuracy"]=(counts["true_positive"]+counts["true_negative"])/counts["matched"] if counts["matched"] else None
    totals[host]=counts
(a.output/"metrics.json").write_text(json.dumps(dict(tested_sha=a.sha,totals=totals,cases=metrics),indent=2)+"\n")

fig,axes=plt.subplots(2,2,figsize=(14,9))
for j,host in enumerate(["native","wasm"]):
    measured=[r for r in metrics if r["host"]==host and r["forecast_steps"] is not None]
    labels=[r["id"] for r in measured]
    axes[j,0].barh(labels,[r["forecast_steps"] for r in measured],color="#4b78a4")
    axes[j,0].set_title(host+" — forecast physics steps")
    axes[j,1].barh(labels,[r["forecast_peak_mm"] for r in measured],color="#c87944")
    axes[j,1].set_title(host+" — peak sampled penetration (mm)")
fig.tight_layout();fig.savefig(media/"measurements.png",dpi=140);plt.close(fig)

clips=[]
for name in ["obstructed-intermediate","alternative-around"]:
    row=next(r for r in rows if r["host"]=="native" and r["id"]==name)
    render=a.output/(name+"-render.json")
    render.write_text(json.dumps(dict(initial=row["before"],trace=row["trace"])))
    subprocess.run([sys.executable,str(repo/"scripts/render-manipulation-evidence.py"),
        row["spec"]["fixture"],str(render),str(media/(name+".gif"))],check=True)
    clips.append(Image.open(media/(name+".gif")))
frames=[]
for i in range(max(im.n_frames for im in clips)):
    canvas=Image.new("RGB",(640,270),"#17202a")
    for j,im in enumerate(clips):
        im.seek(min(i,im.n_frames-1));canvas.paste(im.convert("RGB"),(j*320,30))
        ImageDraw.Draw(canvas).text((j*320+8,8),["Obstructed proposal","Successful three-segment detour"][j],fill="white")
    frames.append(canvas)
frames[0].save(media/"obstacle-vs-alternative.gif",save_all=True,append_images=frames[1:],duration=100,loop=0)

report=[f"# P5.4 — generic trajectory feasibility\n\nTested implementation: `{a.sha}`. No inference or provider calls.\n",
 "## Scope and interpretation\n",
 "Matched forecast and ordinary execution begin at the same integration state. Native MuJoCo is 3.3.7; WASM is 4.1.0. Cross-engine numerical equality is not claimed. "
 "An adverse outcome is a terminal fault, noncompleted action, or latched grasp loss. Contact changes alone are advisory, not a collision-intent classifier. "
 "Budget exhaustion is indeterminate; unreachable IK and authorization rejections are separate from binary prediction accuracy. These are exploratory fixtures and recorded P5 cases, not an independent held-out benchmark.\n",
 "## Prediction results\n\n|Host|Matched|TP|TN|FP|FN|Accuracy|Indeterminate|Authorization rejection|IK rejection|\n|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|\n"]
for host,c in totals.items():
    report.append(f"|{host}|{c['matched']}|{c['true_positive']}|{c['true_negative']}|{c['false_positive']}|{c['false_negative']}|{c['accuracy']:.1%}|{c['indeterminate']}|{c['rejected']}|{c['ik_rejected']}|\n")
report.append("\n## Every final case\n\nThe obstructed path hits the unchanged joint-excursion guard. The mechanism-mounted rail guard produces jaw/rail contacts and a timeout, rather than a hard penetration fault. The carried-object obstacle contacts `payload_geom` and causes latched grasp loss on both hosts. The articulated-arm failure also loses its grasp; its movement receipt still completes. Both held-object reference lifts complete without loss.\n\nAll three detour segments are individually forecast before execution. The table shows the final segment; full segment results and the complete path are retained in the raw traces and GIF.\n\n|Host / case|Forecast|Actual receipt|Loss predicted / actual|Steps predicted / actual|Peak forecast mm|Preview / execution wall seconds|\n|---|---|---|---|---|---:|---|\n")
def n(v):return "—" if v is None else f"{v:.4g}" if isinstance(v,float) else str(v)
for r in metrics:
    report.append(f"|{r['host']} / {r['id']}|{r['forecast']}|{r['actual']}|{n(r['predicted_loss'])} / {n(r['actual_loss'])}|{n(r['forecast_steps'])} / {n(r['actual_steps'])}|{n(r['forecast_peak_mm'])}|{n(r['preview_wall_s'])} / {n(r['actual_wall_s'])}|\n")
report.extend(["\n![Measured steps and penetration](media/measurements.png)\n",
 "\n## Recorded-state comparison\n\n![Obstructed and successful alternative](media/obstacle-vs-alternative.gif)\n",
 "\nGIFs render measured native scalar joints and free-body poses only, with no physics stepping or interpolation. An ended clip holds its last valid recorded pose. "
 "The detour consists of three separately forecast and executed package movements, not an automatically generated path.\n",
 "\n## Audit and verification\n\n",
 "- Native/WASM contact and penetration keys were checked against emitted feedback. Scoped evidence withholds undeclared geometry names; hard guard scope is unchanged.\n",
 "- Native full integration-copy tests include controls, velocity, activation, warmstart and auxiliary state. Repeated previews preserve the live state and scheduler; a matched actual execution reaches the identical native integration vector.\n",
 "- Browser trials compare the full integration-state vector, scheduler and observation before and after repeated previews.\n",
 "- Canonical scheduler logic is shared; persistent hold loss is sampled after every accepted physics step. Existing physical limits remain unchanged.\n",
 "- Real Goose regression verifies that a predicted physical fault does not terminate the session and a later wait still works.\n",
 "- Workspace tests/clippy, native tests/clippy, WASM build, Goose tests/clippy and browser physical/integration-state/package regressions are retained in `logs/`.\n",
 "\n## Measurement limits and retained attempts\n\n",
 "Peak forecast penetration includes every sampled step, including a rejected terminal sample. WASM actual peaks use detached raw step telemetry. "
 "Native live observation traces omit raw penetration; no native actual peak is invented. Native actual step counts use elapsed sample time divided by the model timestep, including the rejected fault sample where present. "
 "Native rendering observations are recorded at 20 ms. Wall timings are single-process measurements, not latency distributions. "
 "All `attempt-*` directories are retained, including earlier harness versions; only the selected final attempt contributes to the table. "
 "Initial verification also encountered a mock-fixture failure (missing bilateral participant telemetry; retained as `trajectory-tests-attempt-1.log`) and a WASM packaging path failure (`target/wasm32-unknown-unknown/release/forma_wasm.wasm` missing when using an external target directory). The fixture was corrected and the build target linked before successful checks. "
 "The frozen P5 benchmark is not modified. New obstacle fixtures and their pins are separate experiments; reused held-object fixtures reference the V3 evidence.\n"])
(a.output/"report.md").write_text("".join(report))

hashes={}
for folder in sorted(a.root.glob("attempt-*"))+[a.root/"logs"]:
    for f in folder.rglob("*"):
        if not f.is_file():continue
        rel=f.relative_to(a.root);dest=a.output/"raw"/rel;dest.parent.mkdir(parents=True,exist_ok=True)
        data=f.read_bytes();hashes[rel.as_posix()]=hashlib.sha256(data).hexdigest()
        if len(data)>100000:
            dest=dest.with_suffix(dest.suffix+".gz");data=gzip.compress(data,compresslevel=6,mtime=0)
        dest.write_bytes(data)
for f in repo.parent.glob("p68-*.sh"):
    dest=a.output/"orchestration"/f.name;dest.parent.mkdir(exist_ok=True);shutil.copyfile(f,dest)
(a.output/"raw-sha256.json").write_text(json.dumps(hashes,indent=2)+"\n")
(a.output/".gitattributes").write_text("* -text\n")
hashes={f.relative_to(a.output).as_posix():hashlib.sha256(f.read_bytes()).hexdigest() for f in a.output.rglob("*") if f.is_file()}
(a.output/"sha256.json").write_text(json.dumps(hashes,indent=2)+"\n")
print(json.dumps(totals,indent=2))
