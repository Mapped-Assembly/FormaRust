"""Summarize every retained physical attempt; archive raw traces without running physics."""
import argparse
import gzip
import hashlib
import json
from pathlib import Path

parser=argparse.ArgumentParser()
parser.add_argument("raw",type=Path)
parser.add_argument("output",type=Path)
parser.add_argument("--sha",required=True)
args=parser.parse_args()
out=args.output
out.mkdir(parents=True,exist_ok=True)
rows=[]
for path in sorted(args.raw.rglob("*.json")):
    try:
        value=json.loads(path.read_text())
    except (ValueError,UnicodeError):
        continue
    if not isinstance(value,dict) or "passed" not in value or "trace" not in value:
        continue
    name=path.relative_to(args.raw).as_posix()
    observations=[]
    if value.get("initial"):
        observations.append(value["initial"])
    ik=[]
    receipts=[]
    for entry in value["trace"]:
        reply=entry.get("reply",{}).get("result",{})
        if entry.get("observation"):
            observations.append(entry["observation"])
        if reply.get("observation"):
            observations.append(reply["observation"])
        observations.extend(reply.get("recorded_observations",[]))
        command=entry.get("command",entry)
        if command.get("op") in ("check_reachability","move_end_effector"):
            result=reply or entry.get("solved",{})
            ik.append(dict(operation=command["op"],target=command.get("position_scene_m",entry.get("goal",{}).get("position_scene_m")),
                           reachable=result.get("reachable"),residual_m=result.get("position_error_m"),
                           measured_error_m=result.get("cartesian_error_m"),
                           measured_direction_error=result.get("cartesian_direction_error"),
                           targets=result.get("targets"),
                           rejected=entry.get("reply",{}).get("ok") is False))
        if reply.get("receipt") or entry.get("receipt"):
            receipt=reply.get("receipt",entry.get("receipt"))
            receipts.append(dict(action=command.get("action"),receipt=receipt,completion=reply.get("completion")))
    observations=sorted(observations,key=lambda o:o["time_s"])
    initial=value.get("initial") or (observations[0] if observations else None)
    final=value.get("final")
    last=final or (observations[-1] if observations else None)
    forces=[o.get("gripper_contact_force_n",{}).get("cube") for o in observations]
    forces=[f for f in forces if f is not None]
    errors=[i["measured_error_m"] for i in ik if i["measured_error_m"] is not None]
    faults=[r["receipt"].get("error") for r in receipts if r["receipt"].get("status")=="faulted"]
    archive=name.replace("/","--")+".gz"
    (out/"traces").mkdir(exist_ok=True)
    raw=path.read_bytes()
    (out/"traces"/archive).write_bytes(gzip.compress(raw,mtime=0))
    source=(initial or {}).get("objects",{}).get("cube",{}).get("body_origin_scene_m")
    end=(last or {}).get("objects",{}).get("cube",{}).get("body_origin_scene_m")
    target=(initial or {}).get("objects",{}).get("target",{}).get("body_origin_scene_m")
    maximum_lift=max((o["objects"]["cube"]["body_origin_scene_m"][1]-source[1]
                      for o in observations),default=None) if source else None
    final_xy_error=((end[0]-target[0])**2+(end[2]-target[2])**2)**.5 if end and target else None
    final_object=(final or {}).get("objects",{}).get("cube",{})
    final_forces=(final or {}).get("gripper_contact_force_n",{}).get("cube")
    independent = dict(
        lifted=maximum_lift is not None and maximum_lift>.035,
        positioned=final_xy_error is not None and final_xy_error<.025,
        resting_height=bool(final and abs(end[1]-.015)<.008),
        released=final_forces is not None and max(final_forces)<.01,
        linear_speed=final_object.get("linear_speed_m_s") is not None and final_object["linear_speed_m_s"]<.01,
        angular_speed=final_object.get("angular_speed_rad_s") is not None and final_object["angular_speed_rad_s"]<.1,
        settling_dwell=value.get("settled_s",0)>=.5,
    )
    row=dict(attempt=name,passed=value["passed"],full_manipulation_verified=bool(value["passed"] and all(independent.values())),
             independent_final_checks=independent,
             host=value.get("host","native"),initial_object_scene_m=source,
             final_object_scene_m=end if final else None,last_valid_object_scene_m=end,
             target_scene_m=target,target_horizontal_error_m=final_xy_error,
             maximum_observed_lift_m=maximum_lift,retention_s=value.get("retention_s"),
             settling_dwell_s=value.get("settled_s"),final_object=(final or {}).get("objects",{}).get("cube"),
             ik=ik,max_measured_cartesian_error_m=max(errors,default=None),
             contact_force_ranges_n=[[min(f[i] for f in forces),max(f[i] for f in forces)] for i in range(2)] if forces else None,
             receipts=receipts,physical_guard_faults=faults,error=str(value.get("error",""))[:1600],
             recorded_observation_count=len(observations),simulation_time_s=(last or {}).get("time_s"),
             archive=f"traces/{archive}",raw_sha256=hashlib.sha256(raw).hexdigest(),
             notes=value.get("limitations",[]))
    rows.append(row)
summary=dict(tested_sha=args.sha,pr="https://github.com/Mapped-Assembly/FormaRust/pull/57",
             branch="feat/embodied-p3-manipulation",draft=True,live_llm_inference=False,
             attempts=rows,aggregate=dict(total=len(rows),reference_passes=sum(r["passed"] for r in rows),
             full_manipulation_passes=sum(r["full_manipulation_verified"] for r in rows),
             failures=sum(not r["passed"] for r in rows),physical_guard_faults=sum(len(r["physical_guard_faults"]) for r in rows)))
(out/"summary.json").write_text(json.dumps(summary,indent=2)+"\n",encoding="utf-8")
lines=["# PR #57 — physical manipulation validation",f"\nTested final source: `{args.sha}`. Epic #52. **PR remains draft; no LLM inference.**",
       "\n## Architecture and implemented corrections",
       "\nPreserved implicit MuJoCo asset identities during verified VFS rewriting. "
       "Generic gripper position actions now discover contacting objects through two disjoint jaw groups; "
       "the same candidate must satisfy positive side forces throughout the canonical dwell. "
       "Bounded revision-checked waiting holds actuator commands and uses the shared validated physics step. "
       "Native and WASM use the same scoped IK, scheduler, contact completion and measured velocity projection. "
       "The runtime contains no pick-and-place sequence.",
       "\n## All physical attempts",
       "\n| Attempt | Host | Reference | Full settle validation | Max Cartesian error mm | Guard faults |",
       "|---|---|---|---|---:|---:|"]
for r in rows:
    error=r["max_measured_cartesian_error_m"]
    lines.append(f"| {r['attempt']} | {r['host']} | {'PASS' if r['passed'] else 'FAIL'} | "
                 f"{'PASS' if r['full_manipulation_verified'] else 'not established'} | "
                 f"{error*1000 if error is not None else 'unknown'} | {len(r['physical_guard_faults'])} |")
for r in rows:
    lines += [f"\n### {r['attempt']}",
              f"\nInitial object: `{r['initial_object_scene_m']}` m; final: `{r['final_object_scene_m']}` m. "
              f"Last validated state (not asserted current after a fault): `{r['last_valid_object_scene_m']}` m.",
              f"\nTarget: `{r['target_scene_m']}` m; horizontal error: `{r['target_horizontal_error_m']}` m. "
              f"Maximum observed lift: `{r['maximum_observed_lift_m']}` m; retention dwell: `{r['retention_s']}` s; "
              f"settling dwell: `{r['settling_dwell_s']}` s.",
              f"\nSide-force ranges: `{r['contact_force_ranges_n']}` N (includes released zero). "
              f"Recorded observations: {r['recorded_observation_count']}; simulation time: {r['simulation_time_s']} s.",
              "\nIK queries and measured Cartesian verification:\n```json\n"+
              json.dumps(r["ik"],separators=(",",":"))+"\n```",
              "\nGripper commands/completion:\n```json\n"+json.dumps([
                  receipt for receipt in r["receipts"]
                  if (receipt.get("action") or {}).get("action_id") in ("open_gripper","close_gripper","close_on_cube")],
                  separators=(",",":"))+"\n```",
              f"\nGuard faults: `{r['physical_guard_faults']}`. Failure: {r['error'] or 'none'}.",
              f"\nIndependent final checks: `{r['independent_final_checks']}`.",
              f"\nFull raw commands, receipts and measured samples: [{r['archive']}](https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-p3-manipulation/evidence/embodied-manipulation/{r['archive']})."]
lines += [
    "\n## Failure analysis and limitations",
    "\nAll attempts are included. The unmodified branch failed asset loading before motion. "
    "The first gantry orientation was incompatible with its fixed tool direction and was rejected by IK. "
    "The initial 20 N gantry finger force caused penetration guard faults during transport; reducing the "
    "fixture's actuator force limit to 5 N addresses over-compression without changing the 3 mm guard, "
    "contact/friction models, or payload. The failed 80/40 mm/s attempts are retained.",
    "\nThe initial browser implementation reserialized pinned JSON and changed integral floats, "
    "invalidating hashes. Passing the original pinned bytes fixes this without relaxing pin verification.",
    "\nSO-101 fixture joint names, neutral posture, jaw envelopes and tabletop task coordinates remain "
    "fixture declarations. The IK solver has no SO-101 names, lengths or task coordinates; its fixed "
    "numeric tolerances and orientation residual weighting are generic solver tuning. The second "
    "manipulator uses three prismatic axes rather than a five-revolute-joint arm. It is a synthetic "
    "gantry, not a second hardware calibration.",
    "\nPaths are joint-interpolated, not certified collision-free or Cartesian straight-line paths. "
    "The solver constrains tool-Z direction, not full six-DOF orientation. Local failure is not a proof "
    "of unreachable geometry. Jaw asset envelopes remain provisional and are not used for IK or collision "
    "detection: compiled MuJoCo geometry supplies the actual contacts. Grasp retention is verified for "
    "these trials, not guaranteed for arbitrary objects.",
    "\nThe browser exposes shared solver + package dispatch rather than the native convenience "
    "`move_end_effector` envelope/cache. Both execute through the same Rust core. "
    "No welds, attachments, teleports or live pose mutation were used. "
    "The scripted reference sequence lives only in test clients.",
    "\n## Reproduction",
    "\nSee `docs/embodied-manipulation.md` for pinned asset acquisition and commands. "
    "Native: MuJoCo 3.3.7; WASM: MuJoCo 4.1.0; Rust 1.95.0. "
    "Prepare assets, build `forma-service --features mujoco`, run the Python reference client. "
    "Build browser bindings and run `scripts/test-manipulation-wasm.mjs` against the same fixtures. "
    "Use the variant placement arguments documented there. No API credentials are needed.",
    "\nLarge uncompressed traces and downloaded mesh assets remain outside the repository. "
    "Published gzip traces are lossless; their uncompressed SHA-256 hashes are in `summary.json`."
]
(out/"report.md").write_text("\n".join(lines)+"\n",encoding="utf-8")
print(json.dumps(summary["aggregate"],indent=2))
