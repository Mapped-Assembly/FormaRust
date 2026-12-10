"""Summarize retained experiments without discarding unknowns or failed attempts."""
import argparse
import gzip
import hashlib
import json
import math
from pathlib import Path
import shutil
import statistics

p=argparse.ArgumentParser()
p.add_argument("raw",type=Path)
p.add_argument("output",type=Path)
p.add_argument("--sha",required=True)
p.add_argument("--frozen-suite",type=Path,required=True)
a=p.parse_args()
a.output.mkdir(parents=True,exist_ok=True)
groups={}
for host in ["native","wasm"]:
    for group in ["original","matched","approach","gantry"]:
        directory=f"{host}-{group}"
        if directory=="wasm-gantry":directory="wasm-gantry-corrected"
        rows=json.loads((a.raw/directory/"summary.json").read_text())
        assert all(r["passed"] for r in rows),(directory,[r["id"] for r in rows if not r["passed"]])
        groups[f"{host}-{group}"]=rows

def actual(row):
    result=row.get("actual",{})
    return (result.get("result") or {}).get("receipt",{}).get("status",result.get("status","not_executed"))
def prediction(row):
    return row.get("prediction",{}).get("dynamic",{}).get("status",row.get("prediction",{}).get("status","unknown"))
def confusion(rows,mode="dynamic",labels="actual"):
    c=dict(tp=0,tn=0,fp=0,fn=0,unknown=0,total=len(rows))
    for r in rows:
        truth=(r["expected"]=="physical_fault") if labels=="frozen" else (
            True if actual(r)=="faulted" else False if actual(r)=="completed" else None)
        status=prediction(r) if mode=="dynamic" else r["prediction"]["status"]
        if mode=="dynamic":
            guessed=True if status=="predicted_physical_fault" else False if status=="completed_candidate_closure" else None
        else:
            guessed=True if status=="geometric_interference" else False if status in (
                "bilateral_geometry_candidate","no_bilateral_contact_found") else None
        if truth is None or guessed is None:c["unknown"]+=1
        else:c[("t" if guessed==truth else "f")+("p" if guessed else "n")]+=1
    scored=c["total"]-c["unknown"]
    c.update(accuracy=(c["tp"]+c["tn"])/scored if scored else None,coverage=scored/c["total"])
    return c

summary={"tested_sha":a.sha,"provider_requests":0,"engine_versions":{"native":"3.3.7","wasm":"4.1.0"},
         "metrics":{},"latency":{},"deterministic_fresh_runtime_replays":{}}
for host in ["native","wasm"]:
    original=groups[host+"-original"]
    assert len(original)==20
    assert len(groups[host+"-approach"])==20
    matched={r["id"].removeprefix("matched-"):r for r in groups[host+"-matched"]}
    for row in original:
        assert row["prediction"]==matched[row["id"]]["prediction"],(host,row["id"])
        assert row["repeat_identical"]
        assert row.get("read_only_full_state",row.get("read_only_observation"))
        if row["id"].startswith("failure-"):
            d=row["prediction"]["dynamic"]["stages"][-1]["fault_diagnostic"]
            assert row["prediction"]["dynamic"]["status"]=="predicted_physical_fault"
            assert d["code"]=="penetration_limit" and d["penetration"]["limit_mm"]==3
            assert any("table" in pair["geometry_pair"] for pair in d["penetration"]["violating_pairs"])
    summary["deterministic_fresh_runtime_replays"][host]=20
    summary["metrics"][host]={
        "dynamic_vs_frozen_labels":confusion(original,labels="frozen"),
        "dynamic_vs_same_host_continuation":confusion(original),
        "geometry_warning_vs_frozen_labels":confusion(original,mode="geometry",labels="frozen"),
        "dynamic_vs_matched_proposal":confusion(groups[host+"-matched"]),
        "dynamic_before_approach_vs_matched":confusion(groups[host+"-approach"]),
        "gantry":confusion(groups[host+"-gantry"])
    }
    for group in ["original","matched","approach","gantry"]:
        rows=groups[host+"-"+group]
        times=sorted(r["latency_s"] for r in rows)
        summary["latency"][host+"-"+group]={"min_s":min(times),"median_s":statistics.median(times),
            "p95_s":times[math.ceil(.95*len(times))-1],"max_s":max(times)}

integrity=[]
freeze=json.loads(a.frozen_suite.read_text())
case_by_seed={int(c["id"].split("-")[-1]):c for c in json.loads((a.raw/"cases.json").read_text())}
for frozen in freeze["fixtures"]:
    seed=frozen["seed"];folder=Path(case_by_seed[seed]["fixture"])
    observed={f.relative_to(folder).as_posix():hashlib.sha256(f.read_bytes()).hexdigest()
              for f in folder.rglob("*") if f.is_file()}
    assert observed==frozen["fixture_sha256"],seed
    integrity.append({"seed":seed,"fixture_sha256":observed,"matches_frozen_p5":True})
summary["frozen_fixtures_verified"]=len(integrity)
for file in a.raw.rglob("*"):
    if not file.is_file():continue
    dest=a.output/file.relative_to(a.raw)
    dest.parent.mkdir(parents=True,exist_ok=True)
    data=file.read_bytes()
    if len(data)>250000:
        dest=dest.with_suffix(dest.suffix+".gz");data=gzip.compress(data,mtime=0)
    dest.write_bytes(data)
(a.output/"summary.json").write_text(json.dumps(summary,indent=2)+"\n")
(a.output/"fixture-integrity.json").write_text(json.dumps(integrity,indent=2)+"\n")
lines=["# P5.2 — grasp feasibility validation",f"\nTested implementation: `{a.sha}`. **No LLM calls or API spending.**",
 "\n## Acceptance finding",
 "\n**Dynamic preview meaningfully predicts the eight historical payload/table guard faults on both hosts before live closure. Geometry alone is not a reliable feasibility gate.** All eight faults and all twelve reference cases remain in the denominator. The exact opening/reaching/closing proposal is evaluated separately from immediate recorded closure.",
 "\nThe matched-proposal experiment dispatches the exact initially solved targets through the live canonical scheduler after the query. Fault diagnostics must match exactly, excluding only the caller's request ID. An additional experiment queries before the final recorded approach rather than after positioning.",
 "\n## Accuracy",
 "\nPositive class = physical guard fault. Dynamic `predicted_physical_fault` is positive; `completed_candidate_closure` is negative. All other forecasts or unexecuted/timeout actuals remain unknown for this binary metric. Accuracy is among scored cases; coverage and unknowns are explicit.",
 "\n| Host / comparison | TP | TN | FP | FN | Unknown | Accuracy | Coverage |",
 "|---|---:|---:|---:|---:|---:|---:|---:|"]
for host,metrics in summary["metrics"].items():
    for name,m in metrics.items():
        lines.append(f"| {host} / {name} | {m['tp']} | {m['tn']} | {m['fp']} | {m['fn']} | {m['unknown']} | "
                     f"{m['accuracy'] if m['accuracy'] is not None else 'n/a'} | {m['coverage']:.3f} |")
lines+=["\n`geometry_warning_vs_frozen_labels` evaluates interference as a warning proxy, not as a physical-fault certificate. `no_bilateral_contact_found` is not a safety guarantee. Counting every non-candidate geometry result as a warning flags all 20 SO-101 cases, including all 12 successful native references.",
 "\n## Original configurations, per case",
 "\n| Case | Native geometry | Native dynamic / actual | WASM geometry | WASM dynamic / actual | Native/WASM latency s |",
 "|---|---|---|---|---|---:|"]
wasm={r["id"]:r for r in groups["wasm-original"]}
for n in groups["native-original"]:
    w=wasm[n["id"]]
    lines.append(f"| {n['id']} | {n['prediction']['status']} | {prediction(n)} / {actual(n)} | "
                 f"{w['prediction']['status']} | {prediction(w)} / {actual(w)} | {n['latency_s']:.4f} / {w['latency_s']:.4f} |")
lines+=["\nThe original native reference 5112 completes with immediate closure but is rejected by the preview's added opening/reaching/closure sequence. This is retained as a false positive against the original recording; matched-proposal execution tests the separate forecast condition. WASM 4.1.0 also faults on that original reference continuation, so native-success labels and same-host truth are both reported.",
 "\n## All eight predicted payload/table faults",
 "\n| Seed | Host | Pair | Depth mm | Aggregate force N | Predicted sample s |",
 "|---|---|---|---:|---:|---:|"]
for host in ["native","wasm"]:
    for r in groups[host+"-original"]:
        if not r["id"].startswith("failure-"):continue
        d=r["prediction"]["dynamic"]["stages"][-1]["fault_diagnostic"]
        for pair in d["penetration"]["violating_pairs"]:
            lines.append(f"| {r['id']} | {host} | {' / '.join(pair['geometry_pair'])} | "
                         f"{pair['penetration_mm']:.9f} | {pair['normal_force_n']:.9f} | {d['sample_time_s']:.9f} |")
lines+=["\n## Before-approach forecast",
 "\n| Case | Native prediction / actual | WASM prediction / actual |",
 "|---|---|---|"]
for n,w in zip(groups["native-approach"],groups["wasm-approach"],strict=True):
    assert n["id"]==w["id"]
    lines.append(f"| {n['id']} | {prediction(n)} / {actual(n)} | {prediction(w)} / {actual(w)} |")
lines+=["\n## Mechanically distinct XYZ gantry",
 "\nThe existing XYZ-prismatic, two-sliding-jaw fixture matches its previously recorded hashes. Cases include a successful recorded grasp, exact matched closure, empty-space proposal, low-clearance proposal and unreachable pose. None changes frozen P5 fixtures or runtime robot logic.",
 "\n| Case | Host | Geometry | Dynamic | Actual | Latency s |",
 "|---|---|---|---|---|---:|"]
for host in ["native","wasm"]:
    for r in groups[host+"-gantry"]:
        lines.append(f"| {r['id']} | {host} | {r['prediction']['status']} | {prediction(r)} | {actual(r)} | {r['latency_s']:.4f} |")
lines+=["\n## Latency",
 "\nWall-clock query latency includes geometric screening, dynamics and JSON transport. These are local samples, not service-level guarantees; some experiment processes ran concurrently.",
 "\n```json\n"+json.dumps(summary["latency"],indent=2)+"\n```",
 "\n## Implementation, isolation and regressions",
 "\n- Shared Rust `prepare`/`screen`/`dynamic_preview`; scratch dynamics uses `Execution::fork_preview`, ordinary authorization/dispatch/advance, and the same native/browser physics step function as live execution.",
 "- Native copies complete `mjData`; WASM uses engine-declared `mjSTATE_INTEGRATION`, because its pinned ABI lacks `mj_copyData`. Full-vector tests include nonzero velocities, activation, controls, warm start, applied forces, mocap and userdata. Plugin/history/plastic fields are included by the engine mask; custom nonzero plugin instances were not exercised.",
 "- Geometry/FK copies now preserve integration state, including mocap and equality flags. Full pinned WASM request equality prevents altered axes/frame scope. Missing dynamic callback is explicitly unavailable, not safe.",
 "- Repeated queries preserve native full integration state/scheduler in the real-engine unit test and browser full integration vector/snapshot/frame/observation in every case. Native recorded prefixes also preserve exact live observations/revisions and original closure receipt times/revisions.",
 "- 20 fresh-runtime prediction pairs per host match exactly; every case repeats its forecast. Matched physical-fault diagnostics match exactly except caller request ID.",
 "- Fixed Goose's missing `Default` implementation; tested the tool schema, host-owned epoch/revision, mandatory prior observation and read-only budget accounting.",
 "- Added a hard 10,000-physics-step cap alongside 15 simulated seconds/750 batches; tiny-timestep tests return budget-unknown without fabricating a physical fault. No live limits changed.",
 "\nRegression logs are under `checks/`; initial compile failures, test-client failures, conservative geometry outcomes, unknowns and cross-host differences are retained alongside final results.",
 "\n## Limitations",
 "\n- Frozen-world geometry flags all successful SO-101 references: object motion under closure is essential. Do not gate live execution solely on this heuristic.",
 "- A completed simulated closure does not establish lift, retention, placement, real-world success or a collision-free general trajectory.",
 "- Forecasts apply to their defined opening/reaching/closing sequence and current state; immediate closure can have a different result.",
 "- Native 3.3.7 and WASM 4.1.0 are different pinned MuJoCo engines. Exact cross-host numerical parity is not claimed. Per-case JSON retains both measurements and host-specific outcomes.",
 "- Local IK failures, unavailable host state-copy support, preview budget exhaustion and incomplete actions remain unknown rather than safe. No additional model inference was used to resolve them.",
 "\n[Full evidence](https://github.com/Mapped-Assembly/FormaRust/tree/feat/embodied-grasp-feasibility/evidence/embodied-p5.2) · [Reproduction and semantics](https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-grasp-feasibility/docs/embodied-p5.2-grasp-feasibility.md)",
 "\n## Example actual prediction JSON\n\n```json\n"+
 json.dumps(groups["native-original"][0]["prediction"],indent=2)+"\n```"]
(a.output/"report.md").write_text("\n".join(lines)+"\n")
(a.output/".gitattributes").write_text("* -text\n")
hashes={f.relative_to(a.output).as_posix():hashlib.sha256(f.read_bytes()).hexdigest()
        for f in a.output.rglob("*") if f.is_file() and f.name!="sha256.json"}
(a.output/"sha256.json").write_text(json.dumps(hashes,indent=2)+"\n")
print(json.dumps(summary,indent=2))
