"""Verify the live .forma.zip profile on native MuJoCo and offline Studio."""
from __future__ import annotations

import argparse
import json
import os
import subprocess
from pathlib import Path
from typing import Any
from zipfile import ZIP_DEFLATED, ZipFile

from playwright.sync_api import Page, sync_playwright

from instance_motion import SERVICE, digest, encode
from studio_sessions import inspect_worker, write_cells


def native(*args: object, reject: bool = False) -> dict[str, Any]:
    """Invoke the real CLI without a running service or model."""
    reply = subprocess.run([str(SERVICE), "live", *map(str, args)], capture_output=True,
                           text=True, timeout=45)
    assert (reply.returncode != 0) == reject, (args, reply.stderr)
    return {} if reject else json.loads(reply.stdout)


def cursor(path: Path) -> dict[str, Any]:
    """Read the full unrounded scheduler and integration state for equality checks."""
    with ZipFile(path) as bundle:
        raw = bundle.read("run.json")
        assert b"session_id" not in raw and b"agent-" not in raw
        return json.loads(raw)


def save(page: Page, dest: Path) -> dict[str, Any]:
    """Download the worker's own tick-boundary capture."""
    with page.expect_download() as event:
        page.click("#liveSave")
    event.value.save_as(dest)
    result = cursor(dest)
    assert page.evaluate("snapshot.frozen && snapshot.tick") == result["tick"]
    return result


def open_archive(page: Page, path: Path) -> None:
    """Require a fresh, immobile runtime with no agent session."""
    page.set_input_files("#liveFile", path)
    page.wait_for_selector("#liveResume")
    assert page.evaluate("snapshot.frozen && snapshot.tick") == cursor(path)["tick"]
    assert not page.evaluate("async () => (await policy({op:'discover'})).result.active")
    denied = page.evaluate("policy({op:'attach',instance_id:'west',nonce:'old',revision:snapshot.runtime_revision})")
    assert "Resume" in denied["rejected"]
    assert page.evaluate("snapshot.tick") == cursor(path)["tick"]


def invalid_cases(page: Page, source: Path) -> list[str]:
    """Rehash semantic corruptions to require more than ZIP integrity checking."""
    names = ["unsafe", "duplicate", "oversize", "hash", "engine", "tick", "state", "world", "pin", "revision", "steps"]
    names += ["lot", "inventory", "balance", "reservation", "order", "gate", "factory_tick", "missing_factory"]
    for kind in names:
        with ZipFile(source) as bundle:
            files = {k: bundle.read(k) for k in bundle.namelist()}
        manifest = json.loads(files["package.json"])
        record = json.loads(files["run.json"])
        if kind == "engine":
            record["engine"] = "other"
        elif kind == "tick":
            record["tick"] += 1
        elif kind == "state":
            record["integration"][2] += .01
        elif kind == "world":
            record["target"]["world_id"] = "other"
        elif kind == "pin":
            del record["target"]["source_digest"]
        elif kind == "revision":
            record["moves"][0]["request"]["expected_revision"] += 1
        elif kind == "steps":
            record["remaining"] = [{"axis-east": 30, "y-east": 20}]
        elif kind == "lot":
            record["factory"]["ledger"]["history"]["initial"][0]["source"] = "wrong"
        elif kind == "inventory":
            del record["factory"]["ledger"]["active"]["yarn"]
        elif kind == "balance":
            record["factory"]["balances"][0]["quantity"] = "100000"
        elif kind == "reservation":
            record["factory"]["running"]["cut"]["locks"] = []
        elif kind == "order":
            record["factory"]["pending"].remove("wrap")
        elif kind == "gate":
            record["factory"]["gate_ticks"]["cut"] = 100
        elif kind == "factory_tick":
            record["factory"]["tick"] += 1
        elif kind == "missing_factory":
            del record["factory"]
            record["profile"] = "interactive-position/1"
        body = encode(record)
        files["run.json"] = body.encode()
        manifest["files"]["run.json"] = dict(bytes=len(body), sha256=digest(body))
        files["package.json"] = encode(manifest).encode()
        bad = source.parent / (kind + ".zip")
        if kind == "hash":
            files["model.xml"] += b" "
        with ZipFile(bad, "w", ZIP_DEFLATED) as bundle:
            for name, data in files.items():
                bundle.writestr(name, data)
            if kind == "oversize":
                bundle.writestr("extra", bytes(32 * 1024 * 1024 + 1))
            if kind in ("unsafe", "duplicate"):
                bundle.writestr("../run.json" if kind == "unsafe" else "RUN.JSON", b"{}")
        native("inspect", bad, reject=True)
        page.set_input_files("#liveFile", bad)
        page.locator("#liveFile:enabled").wait_for()
        assert page.locator("#agentLoad").is_hidden()
        bad.unlink()
    return names


def verify(page: Page, root: Path, url: str) -> dict[str, Any]:
    """Compare native, offline close/reopen and next-turn continuation."""
    write_cells(root)
    goal = encode({"axis-west": 150, "y-west": 60})
    start, control, single = [root / (n + ".forma.zip") for n in ("start", "control", "single")]
    native("move", root / "mill", "west", goal, 173, start)
    native("move", root / "mill", "west", goal, 174, single)
    expected = native("move", root / "mill", "west", goal, 2000, control)
    plain = root / "plain.forma.zip"
    native("move", root / "xy", "west", goal, 173, plain)
    assert "factory" not in cursor(plain) and native("inspect", plain)["factory"] is None
    before = cursor(start)["factory"]
    assert before["tick"] == 173 and before["held"] == ["Forklift"]
    assert before["in_flight"] == "cut" and before["completed"] == ["receipt"]
    assert before["ledger"]["history"]["initial"][0]["source"] == "lot-08"
    assert before["inventory"]["yarn"] == [dict(material="cotton", unit="mg", quantity="5000000")]
    assert before["running"]["cut"]["locks"] == ["entity/cloth", "entity/trim", "entity/yarn"]
    assert before["running"]["fold"]["until"] == 174 and "wrap" in before["pending"]
    after = cursor(single)["factory"]
    assert after["completed"] == ["fold", "receipt"] and "blank" not in after["inventory"]
    assert after["running"]["cut"] == before["running"]["cut"] and "box" in after["inventory"]
    assert after["balances"] == before["balances"]
    for machine, x in [("east", 150), ("west", 149)]:
        other = encode({"axis-" + machine: x, "y-" + machine: 60})
        check = native("move", root / "mill", machine, other, 2000, root / f"other-{machine}.forma.zip")
        assert check["factory"]["gate_ticks"]["cut"] is None
        assert "yarn" in check["factory"]["inventory"]
    original = start.read_bytes()
    native("resume", start, 1, start, reject=True)
    assert start.read_bytes() == original
    page.goto(url)
    page.click("#agentPanel summary")
    rejected = invalid_cases(page, start)
    open_archive(page, start)
    reopened = root / "reopened.forma.zip"
    assert page.evaluate("snapshot.factory") == before
    page.click("#factoryPanel summary")
    page.locator("#factoryDetails").filter(has_text="lot-08").wait_for()
    assert save(page, reopened) == cursor(start)
    page.reload()
    page.click("#agentPanel summary")
    open_archive(page, reopened)
    page.click("#liveStep")
    page.locator("#liveTick").filter(has_text="174").wait_for()
    step = root / "step.forma.zip"
    assert page.evaluate("snapshot.factory") == after
    assert save(page, step) == cursor(single)
    assert native("inspect", step) == native("inspect", single)
    page.click("#liveResume")
    page.locator("#state").filter(has_text="Ready").wait_for()
    final = root / "final.forma.zip"
    assert save(page, final) == cursor(control)
    assert native("inspect", final) == expected
    assert len(expected["receipts"]) == 1
    assert expected["factory"]["gate_ticks"] == {"cut": expected["tick"], "wrap": None}
    assert "wrap" in expected["factory"]["running"]
    assert "yarn" not in expected["factory"]["inventory"]
    for a, b in [(start, reopened), (single, step), (control, final)]:
        assert a.read_bytes() == b.read_bytes()
    dwell = root / "dwell.forma.zip"
    native("move", root / "mill", "west", goal, 915, dwell)
    assert cursor(dwell)["satisfied"] is not None
    assert native("resume", dwell, 22, root / "after-dwell.forma.zip") == expected

    # Capture a real browser-authored program in flight after one historical receipt.
    page.click("#liveResume")
    page.click('[data-instance="west"]')
    page.click("#agentAttach")
    page.click("#programs summary")
    for x, y in [(5, 100), (65, 30)]:
        page.fill("#agentGoal", str(x))
        page.fill("#agentGoal1", str(y))
        page.click("#addStep")
    page.click("#runProgram")
    page.locator("#state").filter(has_text="running").wait_for()
    mid = root / "program.forma.zip"
    program = save(page, mid)
    assert program["moves"][-1]["status"] == "accepted"
    assert program["factory"]["in_flight"] == "wrap"
    assert program["factory"]["tick"] == program["tick"]
    assert program["remaining"] == [{"axis-west": 65, "y-west": 30}]
    page.reload()
    page.click("#agentPanel summary")
    open_archive(page, mid)
    page.click("#liveResume")
    page.locator("#state").filter(has_text="Ready").wait_for()
    assert len(page.evaluate("snapshot.requests")) == 2
    page.click('[data-instance="west"]')
    page.click("#agentAttach")
    page.locator("#steps li").first.wait_for()
    assert page.locator("#steps li").count() == 1
    page.click("#runProgram")
    page.locator("#agentHistory small").wait_for()
    finished = root / "finished.forma.zip"
    save(page, finished)
    idle = root / "idle.forma.zip"
    native("resume", mid, 2000, idle)
    result = native("next", idle, 2000, root / "native-final.forma.zip")
    assert native("inspect", finished) == result
    assert finished.read_bytes() == (root / "native-final.forma.zip").read_bytes()
    assert len(result["receipts"]) == 3 and result["remaining"] == []
    factory = result["factory"]
    assert factory["status"] == "complete" and factory["tick"] == result["tick"]
    assert not any(factory[key] for key in ("running", "held", "pending"))
    assert factory["balances"] == [dict(material="polymer", unit="mm", quantity="4000")]
    assert factory["ledger"]["active"] == {"remainder": {"at": "mill"}}
    operations = [event["operation"] for event in factory["ledger"]["history"]["events"]]
    assert len(set(operations)) == len(operations) == len(factory["completed"]) == 9
    assert result["positions"]["y-east"] == result["positions"]["axis-east"] == 0
    return dict(reopened=173, next_tick=174, dwell_tick=915, byte_identical=True, completed=expected["tick"], program_tick=program["tick"],
                final_tick=result["tick"], receipts=len(result["receipts"]), operations=operations, balances=factory["balances"], rejected=rejected)


def main() -> None:
    """Produce example archives and comparison evidence in a fresh output folder."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("studio", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    root = args.output.resolve()
    root.mkdir(parents=True)
    with sync_playwright() as pw:
        browser = pw.chromium.launch(executable_path=os.getenv("CHROME_PATH"),
                                     args=["--enable-unsafe-swiftshader", "--use-angle=swiftshader"])
        page = browser.new_page(offline=True)
        errors: list[str] = []
        page.on("pageerror", lambda error: errors.append(str(error)))
        inspect_worker(page)
        report = verify(page, root, args.studio.resolve().as_uri())
        assert not errors, errors
        report.update(chromium=browser.version, mujoco="4.1.0")
        print(encode(report))
        (root / "report.json").write_text(encode(report), encoding="utf-8")
        browser.close()


if __name__ == "__main__":
    main()
