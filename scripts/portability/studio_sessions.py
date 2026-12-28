"""Exercise the Studio panel and its real worker with the #105 two-copy workcells."""
from __future__ import annotations

import argparse
import json
import os
from pathlib import Path
from tempfile import TemporaryDirectory
from typing import Any

from playwright.sync_api import Page, sync_playwright

from instance_motion import ROOT, digest, encode, files, fixture


def mill_cell() -> dict[str, Any]:
    """Bind two serial textile jobs to measured XY moves alongside timed work."""
    cell = fixture("xy", ("west", "east"), 1)
    project = json.loads((ROOT / "fixtures/factory/mill.json").read_text(encoding="utf-8"))
    jobs = {job["id"]: job for job in project["jobs"]}
    project["resources"]["west"] = 1
    for name in ("cut", "wrap"):
        jobs[name].update(resource="west", duration=0)
    jobs["fold"]["duration"] = 171
    config = cell["configuration.json"]
    config["live_factory"] = dict(project=project, gates={
        "cut": {"axis-west": 150, "y-west": 60}, "wrap": {"axis-west": 5, "y-west": 100}},
        inputs=[dict(id="outage", tick=100, expected_revision=0, change=dict(op="hold", resource="Forklift")),
                dict(id="recover", tick=1000, expected_revision=1, change=dict(op="resume", resource="Forklift"))])
    sha = digest(encode(config))
    cell["machine-package.json"]["adapter"]["configuration_sha256"] = sha
    cell["observation.json"]["identity"]["configuration_sha256"] = sha
    cell["observation.json"]["scope"]["agent_instances"] = ["west", "east"]
    return cell


def write_cells(root: Path) -> None:
    """Write trusted examples without changing existing folders."""
    mill = root / "mill"
    mill.mkdir(parents=True, exist_ok=False)
    for name, data in files(mill_cell()).items():
        (mill / name).write_text(data, encoding="utf-8")
    for kind, names in [("xy", ("west", "east")), ("slide", ("west", "east")), ("hinge", ("lid-17", "lid-42"))]:
        case = fixture(kind, names, 1)
        case["observation.json"]["scope"]["agent_instances"] = list(names)
        folder = root / kind
        folder.mkdir(parents=True, exist_ok=False)
        for name, data in files(case).items():
            (folder / name).write_text(data, encoding="utf-8")


def inspect_worker(page: Page) -> None:
    """Capture real worker replies without replacing the simulator or its policy."""
    page.add_init_script("""window.loads = 0;
        window.Worker = class extends Worker {
            postMessage(message, ...args) {
                if (message?.command === 'load' && (message.files instanceof Map || message.files instanceof Uint8Array)) {
                    window.loads++;
                    window.owner = this;
                    this.addEventListener('message', ({data}) => {
                        if (data.snapshot) window.snapshot = data.snapshot;
                    });
                }
                super.postMessage(message, ...args);
            }
        };
        window.policy = request => new Promise(resolve => {
            const id = crypto.randomUUID();
            function receive({data}) {
                if (data.reply !== id) return;
                owner.removeEventListener('message', receive);
                resolve(data);
            }
            owner.addEventListener('message', receive);
            owner.postMessage({id, command:'agent', request});
        });""")


def cancel_on_dispatch(page: Page, trigger: str) -> None:
    """Click the enabled cancel control on its first running frame, before a fast move ends."""
    page.evaluate("""() => {
        const stop = document.getElementById('agentStop');
        const observer = new MutationObserver(() => {
            if (stop.disabled || stop.textContent !== 'Cancel run') return;
            observer.disconnect();
            stop.click();
        });
        observer.observe(stop, {attributes:true, childList:true, subtree:true});
    }""")
    page.click(trigger)


def trial(page: Page, url: str, folder: Path, model: Path | None) -> dict[str, Any]:
    """Switch highlighting, rebind at rest, reject stale writes and cancel live motion."""
    linear = folder.name == "slide"
    a, b = ("west", "east") if linear else ("lid-17", "lid-42")
    first, second = (80, 40) if linear else (45, 25)
    page.goto(url)
    page.click("#agentPanel summary")
    assert page.evaluate("window.loads") == 0
    page.set_input_files("#cellFiles", folder)
    page.click(f'[data-instance="{a}"]')
    assert page.evaluate("snapshot.feedback.time_s") == 0
    page.click("#agentAttach")
    page.wait_for_selector("#agentBound")
    bound = page.evaluate("async () => (await policy({op:'discover'})).result.active")
    assert bound["instance_id"] == a
    sid = bound["session_id"]
    for command in [
        dict(op="attach", nonce="other", instance_id=b, revision=0),
        dict(op="goal", session_id=sid, revision=10, position=first),
        dict(op="goal", session_id=sid, revision=0, position=999),
        dict(op="goal", session_id=sid, revision=0, position=first, instance_id=b),
    ]:
        assert page.evaluate("cmd => policy(cmd)", command)["rejected"]
    assert page.evaluate("snapshot.feedback.time_s") == 0
    if model and linear:
        page.click("#agentModel summary")
        page.set_input_files("#agentFile", model)
        page.fill("#agentPrompt", "Move to exactly 80 mm.")
        page.click("#agentAsk")
    else:
        page.fill("#agentGoal", str(first))
        page.click("#agentSend")
    page.click(f'[data-instance="{b}"]')
    page.wait_for_selector("#agentHistory small", timeout=180000 if model else 30000)
    one = page.evaluate("snapshot")
    assert one["requests"][0]["target"]["session_id"] == sid
    assert one["requests"][0]["status"] == "completed"
    assert abs(one["feedback"]["positions"]["axis-" + a] - first) < 0.1
    assert one["feedback"]["positions"]["axis-" + b] == 0
    retry = page.evaluate("cmd => policy(cmd)", dict(op="goal", session_id=sid, revision=0, position=first))
    assert retry["result"]["status"] == "completed"
    assert page.evaluate("snapshot.feedback.time_s") == one["feedback"]["time_s"]
    page.click("#agentStop")
    page.click("#agentAttach")
    page.locator("#agentBound").filter(has_text=b).wait_for()
    two = page.evaluate("async () => (await policy({op:'discover'})).result.active")
    assert two["instance_id"] == b and two["session_id"] != sid
    for op in ("observe", "stop", "goal"):
        request = dict(op=op, session_id=sid)
        if op == "goal":
            request.update(revision=one["runtime_revision"], position=0)
        assert page.evaluate("cmd => policy(cmd)", request)["rejected"]
    page.fill("#agentGoal", str(second))
    page.click("#agentSend")
    page.locator("#agentHistory small").nth(1).wait_for()
    after = page.evaluate("snapshot")
    assert after["feedback"]["time_s"] > one["feedback"]["time_s"]
    assert len(after["requests"]) == 2
    assert abs(after["feedback"]["positions"]["axis-" + a] - first) < 0.1
    assert abs(after["feedback"]["positions"]["axis-" + b] - second) < 0.1
    page.fill("#agentGoal", "200" if linear else "90")
    cancel_on_dispatch(page, "#agentSend")
    page.locator("#state").filter(has_text="cancelled").wait_for()
    assert page.evaluate("window.loads") == 1
    assert page.evaluate("snapshot.requests.some(r => r.status === 'cancelled')")
    return dict(cell=folder.name, first=one["feedback"]["positions"], second=after["feedback"]["positions"],
                times=[one["feedback"]["time_s"], after["feedback"]["time_s"]], workers=1, cancelled=True)


def programs(page: Page, url: str, folder: Path) -> dict[str, Any]:
    """Exercise a nested XY pair through save, reload, replay and cancellation."""
    def open_cell(name: str) -> str:
        """Reload at time zero with an explicit, fresh attachment."""
        page.goto(url)
        page.click("#agentPanel summary")
        page.set_input_files("#cellFiles", folder)
        page.click(f'[data-instance="{name}"]')
        assert page.evaluate("snapshot.feedback.time_s") == 0
        assert not page.evaluate("async () => (await policy({op:'discover'})).result.active")
        page.click("#agentAttach")
        page.wait_for_selector("#agentGoal1")
        page.click("#programs summary")
        return page.evaluate("async () => (await policy({op:'discover'})).result.active.session_id")

    sid = open_cell("west")
    first = {"axis-west": 70, "y-west": 30}
    second = {"axis-west": 20, "y-west": 65}
    reading = page.evaluate("session_id => policy({op:'observe',session_id})", sid)["result"]
    assert reading["position"] == {"axis-west": 0, "y-west": 0}
    for bad in [80, {"axis-west": 40}, {**first, "y-east": 20}, {**first, "y-west": 130}]:
        for op, payload in [("goal", dict(position=bad)), ("validate_program", dict(steps=[first, bad]))]:
            command = dict(op=op, session_id=sid, revision=0, **payload)
            assert page.evaluate("cmd => policy(cmd)", command)["rejected"]
    assert page.evaluate("snapshot.feedback.time_s") == 0
    for goal in [first, second]:
        page.fill("#agentGoal", str(goal["axis-west"]))
        page.fill("#agentGoal1", str(goal["y-west"]))
        page.click("#addStep")
    page.fill("#programName", "Traverse")
    page.click("#saveProgram")
    assert page.locator("#programList option").count() == 2
    page.evaluate("""() => {
        const key = Object.keys(localStorage).find(k => k.startsWith('forma.agent.v1.program.'));
        const bad = JSON.parse(localStorage[key]);
        bad.steps[1]['y-west'] = 121;
        localStorage[key + '-broken'] = JSON.stringify(bad);
    }""")
    assert open_cell("east") != sid
    assert page.locator("#programList option").count() == 1
    fresh = open_cell("west")
    assert fresh != sid
    assert page.locator("#programList option").count() == 2
    page.select_option("#programList", label="Traverse")
    assert page.locator("#steps li").count() == 2
    page.click("#runProgram")
    page.click('[data-instance="east"]')
    page.locator("#agentHistory small").nth(1).wait_for()
    receipts = sorted(page.evaluate("snapshot.requests"), key=lambda r: r["time_s"])
    assert len(receipts) == 2
    for receipt, goal in zip(receipts, [first, second]):
        assert receipt["status"] == "completed" and receipt["target"]["session_id"] == fresh
        measured = receipt["feedback"]["positions"]
        assert all(abs(measured[k] - value) < .1 for k, value in goal.items())
        assert measured["axis-east"] == measured["y-east"] == 0
    open_cell("west")
    page.click("#historyPanel summary")
    assert page.locator("#agentArchive small").filter(has_text="completed").count() == 2
    assert page.locator("#agentHistory small").count() == 0
    history = page.evaluate("""() => Object.keys(localStorage)
        .filter(k => k.startsWith('forma.agent.v1.history.') && k.includes('xy-cell'))
        .map(k => JSON.parse(localStorage[k]))""")
    assert len(history) == 2
    for row in history:
        assert row["action"] == "drive-west" and set(row["positions"]) == set(first)
        assert "session_id" not in row and row["status"] == "completed"
    page.select_option("#programList", label="Traverse")
    cancel_on_dispatch(page, "#runProgram")
    page.locator("#agentHistory small").filter(has_text="cancelled").wait_for()
    assert len(page.evaluate("snapshot.requests")) == 1
    open_cell("west")
    page.click("#historyPanel summary")
    assert page.locator("#agentArchive small").filter(has_text="cancelled").count() == 1
    page.select_option("#programList", label="Traverse")
    page.click("#deleteProgram")
    assert page.locator("#programList option").count() == 1
    return dict(cell="xy", measured=[r["feedback"]["positions"] for r in receipts], cancelled=True)


def limited_scope(page: Page, url: str, root: Path) -> None:
    """Missing input must not load an example, and visible peers cannot grant control."""
    page.goto(url)
    page.click("#agentPanel summary")
    missing = root / "missing"
    missing.mkdir()
    (missing / "configuration.json").write_text("{}", encoding="utf-8")
    page.set_input_files("#cellFiles", missing)
    page.locator("#agentStatus").filter(has_text="Missing workcell file").wait_for()
    assert page.evaluate("window.loads") == 0
    restricted = root / "restricted"
    restricted.mkdir()
    case = fixture("slide", ("west", "east"), 1)
    for name, data in files(case).items():
        (restricted / name).write_text(data, encoding="utf-8")
    page.set_input_files("#cellFiles", restricted)
    page.wait_for_selector('[data-instance="east"]')
    assert page.locator("[data-instance]").count() == 1
    result = page.evaluate("policy({op:'attach',instance_id:'west',nonce:'other',revision:0})")
    assert "not authorized" in result["rejected"]
    assert page.evaluate("snapshot.feedback.time_s") == 0


def main() -> None:
    """Generate sample packages or run the browser acceptance test."""
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--examples", type=Path)
    mode.add_argument("--studio")
    parser.add_argument("--gguf", type=Path)
    args = parser.parse_args()
    if args.examples:
        write_cells(args.examples)
        return
    offline = not args.studio.startswith("http://127.0.0.1:")
    url = Path(args.studio).resolve().as_uri() if offline else args.studio
    with TemporaryDirectory() as tmp, sync_playwright() as pw:
        root = Path(tmp)
        write_cells(root)
        browser = pw.chromium.launch(executable_path=os.getenv("CHROME_PATH"),
                                     args=["--enable-unsafe-swiftshader", "--use-angle=swiftshader"])
        page = browser.new_page(offline=offline)
        errors: list[str] = []
        page.on("pageerror", lambda e: errors.append(str(e)))
        page.on("request", lambda r: errors.append(r.url) if offline and r.url.startswith("http") else None)
        inspect_worker(page)
        results = [trial(page, url, root / name, args.gguf) for name in ("slide", "hinge")]
        results.append(programs(page, url, root / "xy"))
        limited_scope(page, url, root)
        assert not errors, errors
        print(json.dumps(dict(chromium=browser.version, offline=offline, results=results)))
        browser.close()


if __name__ == "__main__":
    main()
