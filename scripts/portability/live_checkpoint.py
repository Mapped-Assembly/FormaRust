"""Verify the live .forma.zip profile on native MuJoCo and offline Studio."""
from __future__ import annotations

import argparse
import hashlib
import json
import os
import shutil
import struct
import subprocess
from pathlib import Path
from typing import Any
from zipfile import ZIP_DEFLATED, ZipFile

from playwright.sync_api import Browser, BrowserContext, Page, sync_playwright

from instance_motion import SERVICE, digest, encode
from studio_sessions import inspect_worker, write_cells


MARKER = "synthetic-106-marker"
CREDENTIAL_ERROR = "Remove credentials"


def native(*args: object, reject: bool = False, credential: bool = False) -> dict[str, Any]:
    """Invoke the real CLI without a running service or model."""
    reply = subprocess.run([str(SERVICE), "live", *map(str, args)], capture_output=True,
                           text=True, timeout=45)
    assert (reply.returncode != 0) == reject, (args, reply.stderr)
    if credential:
        assert CREDENTIAL_ERROR in reply.stderr and MARKER not in reply.stderr + reply.stdout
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


CAD = "assets/xy/v1/design.forma.json"
MESH = "assets/xy/v1/plate.stl"
BOM = "manufacturing/parts.csv"


def add_world(folder: Path) -> dict[str, bytes]:
    """Pin a shared editable stock feature, binary mesh and production attachment."""
    config, observation, package = [json.loads((folder / name).read_bytes()) for name in
                                    ("configuration.json", "observation.json", "machine-package.json")]
    design = encode(dict(version=1, motion="inspection", nodes=[
        dict(id=1, pose={}, feature=dict(kind="rectangle", x=0, y=0, width=160, height=80)),
        dict(id=2, pose={}, feature=dict(kind="extrude", profile=1, height=40))]))
    vertices = [(x, y, z) for z in (-20, 20) for y in (-40, 40) for x in (-80, 80)]
    mesh = bytearray(struct.pack("<80sI", b"XY plate", 12))
    for a, b, c, d in [(0, 2, 3, 1), (4, 5, 7, 6), (0, 1, 5, 4),
                       (2, 6, 7, 3), (0, 4, 6, 2), (1, 3, 7, 5)]:
        for i, j, k in [(a, b, c), (a, c, d)]:
            mesh.extend(struct.pack("<12fH", 0, 0, 0, *vertices[i], *vertices[j], *vertices[k], 0))
    xml = (folder / "model.xml").read_text(encoding="utf-8").replace(
        "<worldbody>", f'<asset><mesh name="plate" file="{MESH}" scale=".001 .001 .001"/></asset><worldbody>'
    ).replace('type="box" size=".08 .04 .02"', 'type="mesh" mesh="plate"')
    payload = {"model.xml": xml.encode(), CAD: design.encode(), MESH: bytes(mesh), BOM: b"part,count\r\nplate,2\r\n"}
    config["artifacts"] = [dict(path=name, sha256=hashlib.sha256(data).hexdigest()) for name, data in payload.items()]
    config["artifacts"][1]["editable_for"] = dict(asset_id="xy", asset_version=1)
    observation["scene"]["assets"][0]["source_digest"] = digest(design)
    for instance in config["instance_controls"]["instances"].values():
        instance["source_digest"] = digest(design)
    pin = digest(encode(config))
    observation["identity"]["configuration_sha256"] = package["adapter"]["configuration_sha256"] = pin
    payload.update({"configuration.json": encode(config).encode(), "observation.json": encode(observation).encode(),
                    "machine-package.json": encode(package).encode()})
    for name, data in payload.items():
        (folder / name).parent.mkdir(exist_ok=True, parents=True)
        (folder / name).write_bytes(data)
    return payload


def edit_copy(page: Page, root: Path, payload: dict[str, bytes]) -> None:
    """Recover binary bytes and rebuild the feature tree without changing the frozen run."""
    page.click("#worldPanel summary")
    page.select_option("#worldAsset", MESH)
    with page.expect_download() as download:
        page.click("#worldDownload")
    assert download.value.path().read_bytes() == payload[MESH]
    page.select_option("#worldAsset", CAD)
    page.click("#worldEdit")
    page.click('#wb-tree [data-id="1"]')
    width = page.locator('[data-field="/feature/width"]')
    assert width.input_value() == "160"
    width.fill("165")
    page.click("#wb-apply")
    with page.expect_download() as edited:
        page.click("#wb-save")
    copy = root / "edited.forma.json"
    edited.value.save_as(copy)
    assert json.loads(copy.read_bytes())["nodes"][0]["feature"]["width"] == 165
    page.click("#wb-back")
    assert page.evaluate("snapshot.frozen && snapshot.tick") == 173


def invalid_cases(page: Page, source: Path) -> list[str]:
    """Rehash semantic corruptions to require more than ZIP integrity checking."""
    names = ["unsafe", "duplicate", "oversize", "hash", "engine", "tick", "state", "world", "pin", "revision", "steps"]
    names += ["lot", "inventory", "balance", "reservation", "order", "gate", "factory_tick", "missing_factory"]
    names += ["cad", "mesh", "attachment", "missing_mesh", "placement", "world_digest"]
    names += ["invalid_tree", "wrong_version"]
    private = {"credentials": "machine-package.json", "token": "observation.json",
               "secret": "configuration.json", "cad_key": CAD, "run_key": "run.json"}
    names.extend(private)
    for kind in names:
        with ZipFile(source) as bundle:
            files = {k: bundle.read(k) for k in bundle.namelist()}
        manifest = json.loads(files["package.json"])
        record = json.loads(files["run.json"])
        if kind in private:
            key = private[kind]
            document = record if key == "run.json" else json.loads(files[key])
            if kind == "credentials":
                document["credentials"] = {"api_key": MARKER}
            else:
                document["metadata"] = [{"Refresh-Token" if kind == "token" else "client_secret": MARKER}]
            data = files[key] = encode(document).encode()
            manifest["files"][key] = dict(bytes=len(data), sha256=hashlib.sha256(data).hexdigest())
            if key == CAD:
                config = json.loads(files["configuration.json"])
                config["artifacts"][1]["sha256"] = manifest["files"][CAD]["sha256"]
                data = files["configuration.json"] = encode(config).encode()
                manifest["files"]["configuration.json"] = dict(bytes=len(data), sha256=hashlib.sha256(data).hexdigest())
        elif kind == "engine":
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
        elif kind in ("cad", "mesh", "attachment", "placement"):
            key = dict(cad=CAD, mesh=MESH, attachment=BOM, placement="observation.json")[kind]
            if kind == "placement":
                scene = json.loads(files[key])
                scene["scene"]["instances"][0]["transform"]["translation_m"][0] = -2
                files[key] = encode(scene).encode()
            else:
                files[key] += b" "
            manifest["files"][key] = dict(bytes=len(files[key]), sha256=hashlib.sha256(files[key]).hexdigest())
        elif kind in ("invalid_tree", "wrong_version"):
            config = json.loads(files["configuration.json"])
            source_pin = config["artifacts"][1]
            if kind == "invalid_tree":
                tree = json.loads(files[CAD])
                tree["nodes"][1]["feature"]["profile"] = 999
                files[CAD] = encode(tree).encode()
                new_pin = digest(encode(tree))
                info = json.loads(files["observation.json"])
                info["scene"]["assets"][0]["source_digest"] = source_pin["sha256"] = new_pin
                files["observation.json"] = encode(info).encode()
            else:
                source_pin["editable_for"]["asset_version"] = 2
            files["configuration.json"] = encode(config).encode()
            for key in (CAD, "configuration.json", "observation.json"):
                manifest["files"][key] = dict(bytes=len(files[key]), sha256=hashlib.sha256(files[key]).hexdigest())
        elif kind == "missing_mesh":
            del files[MESH], manifest["files"][MESH]
        elif kind == "world_digest":
            del record["world_sha256"]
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
        native("inspect", bad, reject=True, credential=kind in private)
        page.set_input_files("#liveFile", bad)
        page.locator("#liveFile:enabled").wait_for()
        assert page.locator("#agentLoad").is_hidden()
        if kind in private:
            message = page.inner_text("#agentStatus")
            assert CREDENTIAL_ERROR in message and MARKER not in message, message
        if kind != "credentials":
            bad.unlink()
    return names


def fresh_studio(browser: Browser | BrowserContext, url: str, errors: list[str]) -> Page:
    """Open an offline tab without a surviving worker, optionally retaining browser storage."""
    page = browser.new_page(offline=True) if isinstance(browser, Browser) else browser.new_page()
    page.on("pageerror", lambda error: errors.append(str(error)))
    inspect_worker(page)
    page.goto(url)
    page.click("#agentPanel summary")
    return page


def native_imports(root: Path) -> None:
    """Fail a real partial native write, retry and recover the previous generation."""
    slot = root / "live-slot"
    start, other = root / "start.forma.zip", root / "plain.forma.zip"
    before = native("import", start, slot)
    assert before["tick"] == 173
    native("import", root / "invalid.zip", slot, reject=True)
    native("import", root / "credentials.zip", slot, reject=True, credential=True)
    assert list(slot.glob("*.forma.zip"))[0].read_bytes() == start.read_bytes()
    if os.name == "posix":
        import resource

        def limit_stage() -> None:
            """Allow the temp file to start but prevent it reaching its full size."""
            resource.setrlimit(resource.RLIMIT_FSIZE, (1024, 1024))

        result = subprocess.run([str(SERVICE), "live", "import", str(other), str(slot)],
                                capture_output=True, timeout=45, preexec_fn=limit_stage, restore_signals=False)
        assert result.returncode != 0 and b"File too large" in result.stderr, result.stderr
    assert native("inspect", slot) == before
    follow = root / "slot-step.forma.zip"
    native("resume", slot, 1, follow)
    assert follow.read_bytes() == (root / "single.forma.zip").read_bytes()
    assert native("import", other, slot)["factory"] is None
    recovered = root / "slot-recovered.forma.zip"
    native("recover", slot, recovered)
    assert recovered.read_bytes() == start.read_bytes()
    assert native("inspect", slot)["factory"] is None
    # Even a damaged newest generation must leave the previous one accessible.
    newest = max(slot.glob("*.forma.zip"))
    newest.write_bytes(b"truncated")
    native("inspect", slot, reject=True)
    native("recover", slot, root / "damaged-recovery.forma.zip")
    assert (root / "damaged-recovery.forma.zip").read_bytes() == start.read_bytes()
    newest.write_bytes(other.read_bytes())


def atomic_imports(browser: Browser, root: Path, url: str, errors: list[str]) -> None:
    """Check rollback, staged viewer failure, an actual IDB abort and recovery across reload."""
    start, other = root / "start.forma.zip", root / "plain.forma.zip"
    bad = root / "invalid.zip"
    bad.write_bytes(start.read_bytes()[:100])
    native_imports(root)
    context = browser.new_context(offline=True)
    page = fresh_studio(context, url, errors)
    # Reproduce the audit finding before capture, without changing any configuration pins.
    folder = root / "mill"
    package = folder / "machine-package.json"
    original = package.read_bytes()
    try:
        package.write_text(encode(dict(json.loads(original), credentials={"api_key": MARKER})), encoding="utf-8")
        output = root / "forbidden.zip"
        native("move", folder, "west", encode({"axis-west": 150, "y-west": 60}), 173, output,
               reject=True, credential=True)
        assert not output.exists()
        page.set_input_files("#cellFiles", folder)
        page.locator("#agentStatus").filter(has_text=CREDENTIAL_ERROR).wait_for()
        assert MARKER not in page.inner_text("#agentStatus") and page.locator("#agentLoad").is_hidden()
    finally:
        package.write_bytes(original)
    open_archive(page, start)
    page.evaluate("""() => {
        window.originalView = document.getElementById('view');
        const put = IDBObjectStore.prototype.put;
        IDBObjectStore.prototype.put = function(value, key) {
            const request = put.call(this, value, key);
            if (window.failStorage && this.name === 'checkpoints' && key === 'previous') {
                request.addEventListener('success', () => {
                    window.didAbort = true;
                    this.transaction.abort();
                });
            }
            return request;
        };
        const context = HTMLCanvasElement.prototype.getContext;
        HTMLCanvasElement.prototype.getContext = function(...args) {
            if (window.failGraphics && ['webgl2', '2d'].includes(args[0])) return null;
            return context.apply(this, args);
        };
    }""")
    for fault in ("bad", "credential", "failGraphics", "failStorage"):
        page.evaluate("name => { window[name] = true; }", fault)
        replacement = {"bad": bad, "credential": root / "credentials.zip"}.get(fault, other)
        page.set_input_files("#replaceFile", replacement)
        page.locator("#replaceFile:enabled").wait_for(state="attached")
        page.locator("#agentStatus").filter(has_text="World kept at tick 173").wait_for()
        if fault == "credential":
            message = page.inner_text("#agentStatus")
            assert CREDENTIAL_ERROR in message and MARKER not in message
        if fault == "failStorage":
            assert page.evaluate("window.didAbort")
        if fault == "failGraphics":
            assert "WebGL" in page.inner_text("#agentStatus")
        page.evaluate("name => { window[name] = false; }", fault)
        assert page.evaluate("originalView === document.getElementById('view')")
        assert page.locator("#factoryPanel").is_visible()
        dest = root / (fault + ".forma.zip")
        save(page, dest)
        assert dest.read_bytes() == start.read_bytes()
    # The aborted transaction must also preserve the durable world.
    page.close()
    page = fresh_studio(context, url, errors)
    page.click("#recoverCurrent")
    page.locator("#liveTick").filter(has_text="173").wait_for()
    assert page.locator("#factoryPanel").is_visible()
    page.evaluate("window.originalView = document.getElementById('view')")
    page.click("#liveStep")
    page.locator("#liveTick").filter(has_text="174").wait_for()
    stepped = root / "rollback-step.forma.zip"
    save(page, stepped)
    assert stepped.read_bytes() == (root / "single.forma.zip").read_bytes()
    page.set_input_files("#replaceFile", other)
    page.locator("#liveTick").filter(has_text="173").wait_for()
    assert page.locator("#factoryPanel").is_hidden() and page.locator("#worldPanel").is_hidden()
    assert page.evaluate("originalView !== document.getElementById('view')")
    page.close()
    page = fresh_studio(context, url, errors)
    page.click("#recoverCurrent")
    page.locator("#liveTick").filter(has_text="173").wait_for()
    assert page.locator("#factoryPanel").is_hidden()
    page.click("#recoverPrevious")
    page.locator("#liveTick").filter(has_text="174").wait_for()
    # Replacing a live world updates the tick before the next frame renders its factory.
    page.locator("#factoryPanel").wait_for(state="visible")
    recovered = root / "recovered.forma.zip"
    save(page, recovered)
    assert recovered.read_bytes() == stepped.read_bytes()
    assert not page.evaluate("async () => (await policy({op:'discover'})).result.active")
    context.close()
    (root / "credentials.zip").unlink()
    bad.unlink()


def verify(browser: Browser, root: Path, url: str, errors: list[str]) -> dict[str, Any]:
    """Compare native, offline close/reopen and next-turn continuation."""
    write_cells(root)
    payload = add_world(root / "mill")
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
    dwell = root / "dwell.forma.zip"
    native("move", root / "mill", "west", goal, 915, dwell)
    assert cursor(dwell)["satisfied"] is not None
    assert native("resume", dwell, 22, root / "after-dwell.forma.zip") == expected

    shutil.rmtree(root / "mill")
    original = start.read_bytes()
    native("resume", start, 1, start, reject=True)
    assert start.read_bytes() == original
    page = fresh_studio(browser, url, errors)
    rejected = invalid_cases(page, start)
    open_archive(page, start)
    edit_copy(page, root, payload)
    reopened = root / "reopened.forma.zip"
    assert page.evaluate("snapshot.factory") == before
    page.click("#factoryPanel summary")
    page.locator("#factoryDetails").filter(has_text="lot-08").wait_for()
    assert save(page, reopened) == cursor(start)
    page.close()
    page = fresh_studio(browser, url, errors)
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
    # Replace during motion, before any explicit save. The first frozen frame
    # must survive the rejected worker, with the unissued waypoint still queued.
    page.evaluate("""() => {
        window.owner.addEventListener("message", ({data}) => {
            if (data.snapshot?.frozen) window.boundary ??= data.snapshot.tick;
        });
    }""")
    page.set_input_files("#replaceFile", {"name": "broken.zip", "mimeType": "application/zip", "buffer": b"broken"})
    page.locator("#agentStatus").filter(has_text="World kept at tick").wait_for()
    mid = root / "program.forma.zip"
    program = save(page, mid)
    assert program["tick"] == page.evaluate("window.boundary")
    assert program["moves"][-1]["status"] == "accepted"
    assert program["factory"]["in_flight"] == "wrap"
    assert program["factory"]["tick"] == program["tick"]
    assert program["remaining"] == [{"axis-west": 65, "y-west": 30}]
    page.close()
    page = fresh_studio(browser, url, errors)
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
    # Recover the authoring folder solely from the final cross-host archive.
    with ZipFile(finished) as bundle:
        for name, original_bytes in payload.items():
            restored = bundle.read(name)
            assert restored == original_bytes
            path = root / "mill" / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(restored)
    page.close()
    page = fresh_studio(browser, url, errors)
    page.set_input_files("#cellFiles", root / "mill")
    page.wait_for_selector('[data-instance="west"]')
    assert page.evaluate("snapshot.tick") == 0
    assert save(page, root / "fresh.forma.zip")["world_sha256"] == cursor(start)["world_sha256"]
    page.close()
    atomic_imports(browser, root, url, errors)
    return dict(rollback_tick=173, recovered_tick=174, world_files=sorted(payload), edited_width_mm=165, reopened=173, next_tick=174, dwell_tick=915, byte_identical=True, completed=expected["tick"], program_tick=program["tick"],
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
        errors: list[str] = []
        report = verify(browser, root, args.studio.resolve().as_uri(), errors)
        assert not errors, errors
        report.update(chromium=browser.version, mujoco="4.1.0")
        print(encode(report))
        (root / "report.json").write_text(encode(report), encoding="utf-8")
        browser.close()


if __name__ == "__main__":
    main()
