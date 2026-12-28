"""Compare trusted P11 cycle boundaries across native, offline Studio and native."""

from __future__ import annotations

import argparse
import gzip
import json
import os
import runpy
import subprocess
from math import dist
from pathlib import Path
from typing import Callable

from playwright.sync_api import sync_playwright
from embodied_p8 import HERE, Json, digest, save

C = runpy.run_path(str(HERE / "compare-locator.py"))
compare = C["REPLAY"]["compare"]


def capture(binary: Path, root: Path, arm: str, out: Path) -> None:
    """Independently verify the fixture, run A, save and terminate its owner."""
    out.mkdir(parents=True, exist_ok=False)
    cert, session = C["P"]["REG"]["certify"](root)
    folder = root / "assembled"
    job = json.loads((folder / "order.json").read_text())
    events: list[Json] = []

    def first(call: Callable[[Json], Json]) -> None:
        """Capture the fully released gantry, preserving physical contact."""
        C["trial"](call, arm, job, cert, session["assembly"], events, first_only=True)
        reply = call({"op": "locator_boundary"})
        if not reply["ok"]:
            raise ValueError(reply["error"])
        save(out / "native.json", reply["result"])
        with gzip.open(out / "first.json.gz", "wt") as f:
            json.dump(events, f, allow_nan=False)

    replay = C["REPLAY"]["replay"](binary, folder / "fixture", session, after_replay=first)
    if not replay["passed"]:
        raise ValueError(replay)


def second(studio: Path, folder: Path, saved: Json, commands: list[Json]) -> Json:
    """Launch a fresh offline file and run only B in its embedded physics worker."""
    files = {p.name: p.read_text() for p in (folder / "fixture").iterdir() if p.is_file()}
    with sync_playwright() as pw:
        browser = pw.chromium.launch(executable_path=os.getenv("CHROME_PATH"))
        page = browser.new_page(offline=True, service_workers="block")
        page.goto(studio.resolve().as_uri())
        result = page.evaluate("""async ({files,saved,commands}) => {
          if (navigator.onLine) throw Error('Expected offline Studio');
          const bytes = id => Uint8Array.fromBase64(document.getElementById(id).textContent);
          const url = URL.createObjectURL(new Blob([bytes('physics-worker')],{type:'text/javascript'}));
          const worker = new Worker(url);
          try {
            return await new Promise((resolve,reject) => {
              const timer = setTimeout(()=>reject(Error('Gantry timeout')),180000);
              worker.onerror = e=>reject(Error(e.message));
              worker.onmessage = ({data})=>{
                clearTimeout(timer);
                if (data.error) reject(Error(data.error)); else resolve(data);
              };
              worker.postMessage({command:'locator',saved,commands,forma:bytes('forma-wasm'),
                mujoco:bytes('mujoco-wasm'),files:new Map(Object.entries(files)
                  .map(([k,v])=>[k,new TextEncoder().encode(v)]))});
            });
          } finally {worker.terminate(); URL.revokeObjectURL(url);}
        }""", dict(files=files, saved=saved, commands=commands))
        result["chromium"] = browser.version
        browser.close()
        return result


def resume(studio: Path, root: Path, arm: str, out: Path) -> None:
    """Derive the remaining commands from the job, independently of the control."""
    cert, _ = C["P"]["REG"]["certify"](root)
    folder = root / "assembled"
    job = json.loads((folder / "order.json").read_text())
    saved = json.loads((out / "native.json").read_text())
    with gzip.open(out / "first.json.gz") as f:
        first = json.load(f)
    epoch = first[-1]["result"]["observation"]["identity"]["epoch"]

    def move(point: list[float], offset: int) -> Json:
        """Issue a Cartesian request using the canonical experiment IDs."""
        return dict(op="move_end_effector", position_scene_m=point, tool_z_scene=None,
                    record_observations=True, action=dict(epoch=epoch, action_id="arm_joints",
                    request_id=f"experiment-{len(first)+offset}", parameters={}))

    stock = job["batch"]["stock"]
    objects = first[-1]["result"]["observation"]["objects"]
    saved["batch"] = dict(arm=arm, verification_sha256=cert["verification_sha256"],
                          stock={k: objects[k]["source_digest"] for k in stock},
                          consumed={sorted(stock)[0]: first[-3]["result"]["receipt"]["request_id"]})
    save(out / "handoff.json", saved)
    commands = [move(stock[sorted(stock)[1]]["pull_tcp_scene_m"], 0),
                dict(op="wait", epoch=epoch, seconds=job["load"]["dwell_s"], record_observations=True),
                move(cert["parked_tcp_scene_m"], 2)]
    result = second(studio, folder, json.loads((out / "handoff.json").read_text()), commands)
    save(out / "studio.json", result.pop("saved"))
    with gzip.open(out / "second.json.gz", "wt") as f:
        json.dump(result, f, allow_nan=False)


def back(binary: Path, folder: Path, path: Path, end: Json) -> None:
    """Check the complete solver vector and observations on a new native owner."""
    fixture = folder / "fixture"
    launch = [str(binary), "interactive", str(fixture / "machine-package.json"),
              str(fixture / "observation.json"), "--trusted-locator", str(path)]
    identity = end["identity"]
    commands = [dict(op="observe"), dict(op="locator_boundary"),
                dict(op="wait", epoch=identity["epoch"], expected_revision=identity["runtime_revision"],
                     seconds=0.002)]
    result = subprocess.run(launch, text=True, capture_output=True, timeout=60,
                            input="".join(json.dumps(c) + "\n" for c in commands))
    if result.returncode:
        raise ValueError(result.stderr)
    ready, read, capture, step = map(json.loads, result.stdout.splitlines())
    if ready["engine_version"] != "4.1.0" or not all(r["ok"] for r in [read, capture, step]):
        raise ValueError("Return to native failed")
    compare(end, read["result"]["observation"])
    saved = json.loads(path.read_text())
    if saved["state"] != capture["result"]["state"]:
        raise ValueError("Solver changed on return")
    compare(json.loads(saved["boundary"]), json.loads(capture["result"]["boundary"]))
    advanced = step["result"]["observation"]
    compare(advanced["identity"]["runtime_revision"], identity["runtime_revision"] + 1)
    compare(advanced["time_s"], end["time_s"] + 0.002)
    save(path.with_name("returned.json"), dict(restored=read["result"]["observation"], next=advanced))


def audit(binary: Path, root: Path, controls: Path, arm: str, out: Path) -> Json:
    """Rescore both cycles and require the control trace and material identities."""
    folder = root / "assembled"
    job = json.loads((folder / "order.json").read_text())
    cert, session = C["P"]["REG"]["certify"](root)
    with gzip.open(out / "first.json.gz") as f:
        first = json.load(f)
    with gzip.open(out / "second.json.gz") as f:
        web = json.load(f)
    compare(first[-1]["result"]["observation"], web["start"], "restore")
    events = first + web["events"]
    end = events[-1]["result"]["observation"]
    back(binary, folder, out / "studio.json", end)
    with gzip.open(controls / arm / "trace.json.gz") as f:
        raw = f.read()
    control = json.loads((controls / arm / "run.json").read_text())
    if control["trace_sha256"] != digest(raw):
        raise ValueError("Changed control trace")
    ref = json.loads(raw)
    del raw
    if first != ref[:-3]:
        raise ValueError("Native prefixes diverged")

    if len(web["events"]) != 3:
        raise ValueError("Expected pull, measured dwell and release")
    for actual, expected in zip(web["events"], ref[-3:], strict=True):
        if actual["command"] != expected["command"] or actual["result"].get("receipt") != expected["result"].get("receipt"):
            raise ValueError("Command or receipt mismatch")
        if actual["command"]["op"] == "move_end_effector":
            if dist(actual["command"]["position_scene_m"], actual["result"]["observation"]["tcp_scene_m"]) > 0.0005:
                raise ValueError("Incomplete Cartesian motion")
        for key, value in actual["result"].items():
            compare(value, expected["result"][key], key)
    report = C["score"](events, arm, job, cert, session["assembly"])
    compare(report["products"], control["products"], "published control")
    compare(report, C["score"](ref, arm, job, cert, session["assembly"]), "physical score")
    incoming = json.loads((out / "handoff.json").read_text())
    returned = json.loads((out / "studio.json").read_text())
    requests = json.loads(returned["boundary"])["requests"]
    before = json.loads(incoming["boundary"])["requests"]
    for key, entry in before.items():
        compare(requests[key], entry)
    stock = sorted(job["batch"]["stock"])
    ids = [events[i]["command"]["action"]["request_id"] for i in (-6, -4, -3, -1)]
    if len(set(ids)) != 4 or set(requests) - set(before) != set(ids[2:]):
        raise ValueError("Missing or duplicate pull/release")
    for i, key in zip((-6, -4, -3, -1), ids, strict=True):
        compare(requests[key][1], events[i]["result"]["receipt"])
    batch = returned["batch"]
    compare(batch, dict(arm=arm, verification_sha256=cert["verification_sha256"],
                        stock={k: end["objects"][k]["source_digest"] for k in stock},
                        consumed=dict(zip(stock, ids[::2], strict=True))))
    save(out / "score.json", report)
    return dict(chromium=web["chromium"], batch=batch, requests=ids,
                verified_return=True, hold_samples=len(web["events"][1]["result"]["recorded_observations"]),
                states_sha256={name: digest((out / name).read_bytes())
                               for name in ("handoff.json", "studio.json")},
                native_conforming=control["conforming"], control_trace_sha256=control["trace_sha256"],
                handoff_conforming=report["conforming"], ticks=[round(s["time_s"] / .002)
                for s in (web["start"], end)], products={k: dict(outcome=v["outcome"],
                final_x_error_m=v["releases"][-1]["x_error_m"],
                native_final_x_error_m=control["products"][k]["releases"][-1]["x_error_m"],
                hold_x_error_range_m=v["hold"]["ranges"]["x_error_m"],
                violations=v["product_violations"])
                for k, v in report["products"].items()})


def report(binary: Path, root: Path, controls: Path, output: Path) -> Json:
    """Require matched, independently replayed controls and publish measured outcomes."""
    baseline = C["summarize"](root, controls)
    if baseline["outcome"] == "inconclusive":
        raise ValueError("Native controls inconclusive")
    arms = {arm: audit(binary, root, controls, arm, output / arm) for arm in C["ARMS"]}
    if any(v["native_conforming"] != v["handoff_conforming"] for v in arms.values()):
        raise ValueError("Disagreement with native control")
    fixture = root / "assembled" / "fixture"
    return dict(simulation_only=True, engine="MuJoCo 4.1.0", timestep_s=0.002,
                host_order=["native", "offline Studio worker", "fresh native"],
                comparison="Exact IDs, receipts, ticks and return vector. Measurements abs 1e-8 / rel 1e-9.",
                inputs={p.name: digest(p.read_bytes()) for p in sorted(fixture.iterdir()) if p.is_file()},
                max_x_error_m=baseline["limits"]["max_x_error_m"], outcome=baseline["outcome"],
                arms=arms)


def main() -> None:
    """Run independent native prefixes and cross-host continuations for all arms."""
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("binary", "studio", "verification", "controls", "output"):
        parser.add_argument(name, type=Path)
    args = parser.parse_args()
    args.output.mkdir(parents=True, exist_ok=False)
    for arm in C["ARMS"]:
        capture(args.binary, args.verification, arm, args.output / arm)
        resume(args.studio, args.verification, arm, args.output / arm)
    summary = report(args.binary, args.verification, args.controls, args.output)
    save(args.output / "comparison.json", summary)
    print(summary["outcome"])


if __name__ == "__main__":
    main()
