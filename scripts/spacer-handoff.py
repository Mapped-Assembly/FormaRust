"""Compare standard P11 live archives across native, offline Studio and native."""

from __future__ import annotations

import argparse
import gzip
import json
import os
import runpy
import subprocess
from collections.abc import Callable
from hashlib import sha256
from math import dist
from pathlib import Path
from zipfile import ZIP_DEFLATED, ZipFile

from embodied_p8 import HERE, Json, digest, save
from playwright.sync_api import Page, sync_playwright

C = runpy.run_path(str(HERE / "compare-locator.py"))
compare = C["REPLAY"]["compare"]


def capture(binary: Path, root: Path, arm: str, out: Path) -> None:
    """Independently verify the fixture, run A, save and terminate its owner."""
    out.mkdir(parents=True, exist_ok=False)
    cert, session = C["P"]["REG"]["certify"](binary, root)
    folder = root / "assembled"
    job = json.loads((folder / "order.json").read_text())
    events: list[Json] = []

    def first(call: Callable[[Json], Json]) -> None:
        """Capture the fully released gantry, preserving physical contact."""
        C["trial"](call, arm, job, cert, session["assembly"], events, first_only=True)
        reply = call({"op": "save_live"})
        if not reply["ok"]:
            raise ValueError(reply["error"])
        with gzip.open(out / "first.json.gz", "wt") as f:
            json.dump(events, f, allow_nan=False)

    replay = C["REPLAY"]["replay"](
        binary,
        folder / "fixture",
        session,
        checkpoint=out / "native.forma.zip",
        after_replay=first,
    )
    if not replay["passed"]:
        raise ValueError(replay)


def reject_spent(page: Page, original: Json, blank: str, point: list[float]) -> Json:
    """Issue a new move against a retired blank at the current revision."""
    page.locator("#toolPanel:enabled").wait_for(state="visible")
    fresh = "repull-" + blank
    before = page.evaluate("snapshot")
    ledger = before["stock"]
    events = ledger["history"]["events"]
    if (
        ledger != original["stock"]
        or blank in ledger["active"]
        or len(events) != 1
        or events[0]["action"]["inputs"] != [blank]
        or events[0]["operation"] != original["moves"][-2]["request"]["request_id"]
        or any(r["request_id"] == fresh for r in before["requests"])
    ):
        raise ValueError("Missing committed A pull or reused request ID")
    for axis, value in zip("XYZ", point, strict=True):
        page.fill("#tool" + axis, str(value))
    page.fill("#toolId", fresh)
    page.click("#toolMove")
    page.wait_for_function("!document.getElementById('toolPanel').disabled")
    error = page.inner_text("#agentStatus")
    if f"LOCATION at {blank}: Expected an active root at this station" not in error:
        raise ValueError(f"Expected ledger rejection, got {error}")
    after = page.evaluate("snapshot")
    if before != after:
        raise ValueError("Rejected pull changed inventory, receipts or execution state")
    return {
        "request_id": fresh,
        "blank": blank,
        "code": "LOCATION",
        "tick": before["tick"],
        "revision": before["runtime_revision"],
        "active": sorted(ledger["active"]),
        "request_count": len(before["requests"]),
        "snapshot_unchanged": True,
        "inventory_sha256": digest(json.dumps(ledger, sort_keys=True).encode()),
        "receipts_sha256": digest(
            json.dumps([before["requests"], before["receipts"]], sort_keys=True).encode()
        ),
    }


def second(studio: Path, out: Path, commands: list[Json], stock: Json) -> Json:
    """Operate the shipped file picker and tool panel with networking disabled."""
    import sys

    sys.path.insert(0, str(HERE / "portability"))
    from live_checkpoint import fresh_studio
    from live_checkpoint import save as download

    with sync_playwright() as pw:
        browser = pw.chromium.launch(
            executable_path=os.getenv("CHROME_PATH"),
            args=["--enable-unsafe-swiftshader", "--use-angle=swiftshader"],
        )
        errors: list[str] = []
        page = fresh_studio(browser, studio.resolve().as_uri(), errors)
        page.set_default_timeout(300_000)
        path = out / "native.forma.zip"
        page.set_input_files("#liveFile", path)
        page.wait_for_function("!document.getElementById('liveFile').disabled")
        if not page.is_visible("#liveResume"):
            raise ValueError(page.inner_text("#agentStatus"))
        if page.evaluate("snapshot.frozen && snapshot.tick") != cursor(path)["tick"]:
            raise ValueError("Checkpoint did not open paused")
        assert not page.evaluate("navigator.onLine")
        start = page.evaluate("""() => new Promise(resolve => {
            const id = crypto.randomUUID();
            owner.addEventListener('message', ({data}) => {
              if (data.reply === id) resolve(data.result);
              if (data.result?.observation) window.reading = data.result;
            });
            owner.postMessage({id, command:'cartesian', request:{op:'observe'}});
        })""")
        # A fresh save before resuming must preserve every solver and scheduler field.
        if download(page, out / "paused.forma.zip") != cursor(path):
            raise ValueError("Paused capture changed")
        bad = out / "invalid.forma.zip"
        if bad.exists():
            page.set_input_files("#replaceFile", bad)
            page.locator("#replaceFile:enabled").wait_for(state="attached")
            if "World kept at tick" not in page.inner_text("#agentStatus"):
                raise ValueError("Failed to reject modified solver state")
            if download(page, out / "retained.forma.zip") != cursor(path):
                raise ValueError("Failed replacement changed the original checkpoint")
        page.click("#liveResume")
        blank = min(stock)
        rejected = reject_spent(page, cursor(path), blank, stock[blank]["pull_tcp_scene_m"])
        if download(page, out / "after-rejection.forma.zip") != cursor(path):
            raise ValueError("Rejected pull changed the saved world")
        page.click("#liveResume")
        events = []
        for command in commands:
            revision = page.evaluate("snapshot.runtime_revision")
            page.evaluate("window.reading=null")
            if command["op"] == "wait":
                command["expected_revision"] = revision
                page.fill("#toolSamples", str(round(command["seconds"] / 0.02)))
                page.click("#toolHold")
            else:
                command["action"]["expected_revision"] = revision
                for axis, value in zip("XYZ", command["position_scene_m"], strict=True):
                    page.fill("#tool" + axis, str(value))
                page.fill("#toolId", command["action"]["request_id"])
                page.click("#toolMove")
            page.wait_for_function(
                "window.reading !== null || !document.getElementById('toolPanel').disabled"
            )
            result = page.evaluate("window.reading")
            if not result:
                raise ValueError(page.inner_text("#agentStatus"))
            events.append({"command": command, "result": result})
        tick = page.evaluate("snapshot.tick")
        page.fill("#toolId", cursor(path)["moves"][-2]["request"]["request_id"])
        page.click("#toolMove")
        page.locator("#agentStatus").filter(has_text="Request ID reused").wait_for()
        if page.evaluate("snapshot.tick") != tick:
            raise ValueError("Conflicting retry advanced the world")
        download(page, out / "studio.forma.zip")
        if errors:
            raise ValueError(errors)
        browser.close()
        return {"rejected": rejected, "start": start, "events": events, "chromium": browser.version}


def cursor(path: Path) -> Json:
    """Read the archived ledger for independent comparisons."""
    with ZipFile(path) as archive:
        return json.loads(archive.read("run.json"))


def resume(binary: Path, studio: Path, root: Path, arm: str, out: Path) -> None:
    """Derive the remaining commands from the job, independently of the control."""
    cert, _ = C["P"]["REG"]["certify"](binary, root)
    folder = root / "assembled"
    job = json.loads((folder / "order.json").read_text())
    with gzip.open(out / "first.json.gz") as f:
        first = json.load(f)
    epoch = first[-1]["result"]["observation"]["identity"]["epoch"]

    def move(point: list[float], offset: int) -> Json:
        """Issue a Cartesian request using the canonical experiment IDs."""
        return {
            "op": "move_end_effector",
            "position_scene_m": point,
            "tool_z_scene": None,
            "record_observations": True,
            "action": {
                "epoch": epoch,
                "action_id": "arm_joints",
                "request_id": f"experiment-{len(first) + offset}",
                "parameters": {},
            },
        }

    stock = job["batch"]["stock"]
    commands = [
        move(stock[sorted(stock)[1]]["pull_tcp_scene_m"], 0),
        {
            "op": "wait",
            "epoch": epoch,
            "seconds": job["load"]["dwell_s"],
            "record_observations": True,
        },
        move(cert["parked_tcp_scene_m"], 2),
    ]
    result = second(studio, out, commands, stock)
    with gzip.open(out / "second.json.gz", "wt") as f:
        json.dump(result, f, allow_nan=False)


def back(binary: Path, path: Path, end: Json) -> None:
    """Validate the entire returned vector before advancing one more tick."""

    def live(*args: object) -> Json:
        """Run a new standalone native process for every load."""
        reply = subprocess.run(
            [str(binary), "live", *map(str, args)],
            check=False,
            text=True,
            capture_output=True,
            timeout=300,
        )
        if reply.returncode:
            raise ValueError(reply.stderr)
        return json.loads(reply.stdout)

    restored = live("observe", path)
    compare(end, restored)
    dest = path.with_name("next.forma.zip")
    advanced = live("hold", path, 1, dest)
    compare(advanced["revision"], end["identity"]["runtime_revision"] + 1)
    compare(cursor(dest)["integration"][0], end["time_s"] + 0.002)
    save(path.with_name("returned.json"), {"restored": restored, "next": advanced})


def audit(binary: Path, root: Path, controls: Path, arm: str, out: Path) -> Json:
    """Rescore both cycles and require the control trace and material identities."""
    folder = root / "assembled"
    job = json.loads((folder / "order.json").read_text())
    cert, session = C["P"]["REG"]["certify"](binary, root)
    with gzip.open(out / "first.json.gz") as f:
        first = json.load(f)
    with gzip.open(out / "second.json.gz") as f:
        web = json.load(f)
    compare(first[-1]["result"]["observation"], web["start"], "restore")
    events = first + web["events"]
    end = events[-1]["result"]["observation"]
    boundaries = (web["start"], end)
    for state in boundaries:
        if not state["contact_pairs"] or not any(force > 0 for force in state["contact_pair_force_n"]):
            raise ValueError("Expected loaded contacts at both boundaries")
    back(binary, out / "studio.forma.zip", end)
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
        if actual["command"] != expected["command"] or actual["result"].get("receipt") != expected[
            "result"
        ].get("receipt"):
            raise ValueError("Command or receipt mismatch")
        if actual["command"]["op"] == "move_end_effector" and (
            dist(
                actual["command"]["position_scene_m"],
                actual["result"]["observation"]["tcp_scene_m"],
            )
            > 0.0005
        ):
            raise ValueError("Incomplete Cartesian motion")
        for key, value in actual["result"].items():
            compare(value, expected["result"][key], key)
    report = C["score"](events, arm, job, cert, session["assembly"])
    compare(report["products"], control["products"], "published control")
    compare(report, C["score"](ref, arm, job, cert, session["assembly"]), "physical score")
    incoming = cursor(out / "native.forma.zip")
    returned = cursor(out / "studio.forma.zip")
    if incoming["world_sha256"] != returned["world_sha256"] or not returned["world_sha256"]:
        raise ValueError("World changed")
    if returned["moves"][:-2] != incoming["moves"]:
        raise ValueError("Changed history")
    requests = {m["request"]["request_id"]: m for m in returned["moves"]}
    before = {m["request"]["request_id"] for m in incoming["moves"]}
    stock = sorted(job["batch"]["stock"])
    ids = [events[i]["command"]["action"]["request_id"] for i in (-6, -4, -3, -1)]
    if len(set(ids)) != 4 or set(requests) - set(before) != set(ids[2:]):
        raise ValueError("Missing or duplicate pull/release")
    for i, key in zip((-6, -4, -3, -1), ids, strict=True):
        row = requests[key]
        receipt = events[i]["result"]["receipt"]
        for field in ("status", "time_s"):
            compare(row[field], receipt[field])
        compare(row["request"]["action_id"], receipt["action_id"])
    digests = {k: end["objects"][k]["source_digest"] for k in stock}
    if len(set(digests.values())) != 2 or any(
        web["start"]["objects"][k]["source_digest"] != v for k, v in digests.items()
    ):
        raise ValueError("Stock replaced or duplicated")
    history = returned["stock"]["history"]
    pulls = history["events"]
    # The uninterrupted native control measures each boundary independently
    # of the stock ledger. All arms use a 2 ms engine step.
    timings = [
        {
            "operation": ref[i]["command"]["action"]["request_id"],
            "request_tick": round(ref[i - 1]["result"]["observation"]["time_s"] / 0.002),
            "completion_tick": round(ref[i]["result"]["receipt"]["time_s"] / 0.002),
        }
        for i in (-6, -3)
    ]
    if (
        any(t["request_tick"] >= t["completion_tick"] for t in timings)
        or incoming["stock"]["timings"] != timings[:1]
        or returned["stock"]["timings"] != timings
        or [event["tick"] for event in pulls] != [t["request_tick"] for t in timings]
    ):
        raise ValueError("Stock timing differs from the native pull boundaries")
    if (
        len(pulls) != 2
        or pulls[:1] != incoming["stock"]["history"]["events"]
        or [event["action"]["inputs"] for event in pulls] != [[name] for name in stock]
        or [event["operation"] for event in pulls] != ids[::2]
        or {row["entity"]["id"]: row["source"] for row in history["initial"]} != digests
        or set(returned["stock"]["active"]) != {"pulled-" + key for key in ids[::2]}
        or web["rejected"]["request_id"] in requests
        or cursor(out / "next.forma.zip")["stock"] != returned["stock"]
    ):
        raise ValueError("Pull ledger disagrees with receipts, stock or native continuation")
    batch = {
        "arm": arm,
        "verification_sha256": cert["verification_sha256"],
        "stock": digests,
        "consumed": {e["action"]["inputs"][0]: e["operation"] for e in pulls},
        "rejected_repull": web["rejected"],
    }
    save(out / "score.json", report)
    return {
        "chromium": web["chromium"],
        "batch": batch,
        "requests": ids,
        "verified_return": True,
        "contact_pair_counts": [len(state["contact_pairs"]) for state in boundaries],
        "paused_roundtrip": True,
        "prior_request_conflict_rejected": True,
        "hold_samples": len(web["events"][1]["result"]["recorded_observations"]),
        "states_sha256": {
            name: digest((out / name).read_bytes()) for name in ("native.forma.zip", "studio.forma.zip")
        },
        "native_conforming": control["conforming"],
        "control_trace_sha256": control["trace_sha256"],
        "handoff_conforming": report["conforming"],
        "ticks": [round(s["time_s"] / 0.002) for s in (web["start"], end)],
        "products": {
            k: {
                "outcome": v["outcome"],
                "final_x_error_m": v["releases"][-1]["x_error_m"],
                "native_final_x_error_m": control["products"][k]["releases"][-1]["x_error_m"],
                "hold_x_error_range_m": v["hold"]["ranges"]["x_error_m"],
                "violations": v["product_violations"],
            }
            for k, v in report["products"].items()
        },
    }


def report(binary: Path, root: Path, controls: Path, output: Path) -> Json:
    """Require matched, independently replayed controls and publish measured outcomes."""
    baseline = C["summarize"](root, controls)
    if baseline["outcome"] == "inconclusive":
        raise ValueError("Native controls inconclusive")
    arms = {arm: audit(binary, root, controls, arm, output / arm) for arm in C["ARMS"]}
    if any(v["native_conforming"] != v["handoff_conforming"] for v in arms.values()):
        raise ValueError("Disagreement with native control")
    fixture = root / "assembled" / "fixture"
    return {
        "profile": "interactive-cartesian/1",
        "simulation_only": True,
        "engine": "MuJoCo 4.1.0",
        "timestep_s": 0.002,
        "host_order": ["native", "offline Studio file picker", "fresh native"],
        "comparison": "Exact IDs, receipts, ticks and return vector. Measurements abs 1e-8 / rel 1e-9.",
        "inputs": {p.name: digest(p.read_bytes()) for p in sorted(fixture.iterdir()) if p.is_file()},
        "max_x_error_m": baseline["limits"]["max_x_error_m"],
        "outcome": baseline["outcome"],
        "arms": arms,
    }


def reject_mutation(binary: Path, out: Path, *, stock: bool = False) -> None:
    """Rehash a changed ledger or solver word and require independent reconstruction."""
    with ZipFile(out / "native.forma.zip") as archive:
        files = {name: archive.read(name) for name in archive.namelist()}
    record = json.loads(files["run.json"])
    if stock:
        record["stock"]["history"]["events"].clear()
    else:
        record["integration"][2] += 0.01
    raw = files["run.json"] = json.dumps(record).encode()
    manifest = json.loads(files["package.json"])
    manifest["files"]["run.json"] = {
        "bytes": len(raw),
        "sha256": sha256(raw).hexdigest(),
    }
    files["package.json"] = json.dumps(manifest).encode()
    path = out / ("invalid-stock.forma.zip" if stock else "invalid.forma.zip")
    with ZipFile(path, "w", ZIP_DEFLATED) as archive:
        for name, data in files.items():
            archive.writestr(name, data)
    failed = subprocess.run(
        [str(binary), "live", "inspect", str(path)],
        check=False,
        text=True,
        capture_output=True,
        timeout=300,
    )
    expected = "Stock differs" if stock else "Solver state differs"
    if not failed.returncode or expected not in failed.stderr:
        raise ValueError(f"Expected {expected}, got {failed.stderr}")


def main() -> None:
    """Run independent native prefixes and cross-host continuations for all arms."""
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("binary", "studio", "verification", "controls", "output"):
        parser.add_argument(name, type=Path)
    args = parser.parse_args()
    args.output.mkdir(parents=True, exist_ok=False)
    for arm in C["ARMS"]:
        capture(args.binary, args.verification, arm, args.output / arm)
        if arm == "present":
            reject_mutation(args.binary, args.output / arm)
            reject_mutation(args.binary, args.output / arm, stock=True)
        resume(args.binary, args.studio, args.verification, arm, args.output / arm)
    summary = report(args.binary, args.verification, args.controls, args.output)
    save(args.output / "comparison.json", summary)
    print(summary["outcome"])


if __name__ == "__main__":
    main()
