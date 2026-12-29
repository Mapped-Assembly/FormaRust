"""Compare the canonical guarded scheduler on native and disconnected Chromium."""
from __future__ import annotations

import gzip
import json
import math
import os
import subprocess
import sys
from collections.abc import Callable, Iterator
from contextlib import ExitStack, contextmanager
from copy import deepcopy
from pathlib import Path
from tempfile import TemporaryDirectory
from typing import Any

from playwright.sync_api import Browser, sync_playwright

from guarded_inputs import MESH, build_cases
from instance_motion import SERVICE, Json, digest, encode, prepare_browser

POLICY = json.loads((MESH / "replay-policy.json").read_bytes())
OBSERVER = Path(__file__).with_name("guarded_observer.js").read_text()
Command = Callable[[Json], Json]


def permute(source: Json, *, mask: bool = False) -> Json:
    """Reverse unordered tables, optionally masking a driven frame without changing collision pins."""
    guard = deepcopy(source)
    scene = guard["scene"]
    for item in scene["instances"]:
        if mask and item["id"] == guard["bindings"][0]["frame_id"]:
            item["visible"] = False
    for table in ("instances", "assets", "regions"):
        scene.get(table, []).reverse()
    for table in ("surfaces", "rules", "phases"):
        scene["non_penetration"].get(table, []).reverse()
    guard["bindings"].reverse()
    return guard


@contextmanager
def host(browser: Browser | None, files: dict[str, str], guard: Json,
         view: str, displays: list[Json]) -> Iterator[Command]:
    """Start an isolated process or page, and destroy it before opening a successor."""
    if browser is not None:
        page = browser.new_page()
        try:
            prepare_browser(page)
            page.evaluate("(" + OBSERVER + "\n)", dict(files=files, guard=guard, view=view))

            def web(command: Json) -> Json:
                """Only invoke public binding operations after disconnect."""
                return json.loads(page.evaluate("async cmd => JSON.stringify(await window.guarded(cmd))", command))

            yield web
            stats = web(dict(op="close"))
            displays.append(stats)
            if view != "none":
                assert stats["frames"] and stats["triangles"], stats
                assert bool(stats["masked"]) == (view == "svg"), stats
        finally:
            page.close()
        return

    with TemporaryDirectory() as directory:
        root = Path(directory)
        for name, data in files.items():
            (root / name).write_bytes(data.encode())
        (root / "guard.json").write_text(encode(guard))
        args = [SERVICE, "guarded", root / "machine-package.json", root / "task.json", root / "guard.json"]
        with subprocess.Popen(args, stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True) as process:
            def native(command: Json) -> Json:
                """Pass checkpoint text through JSON lines without decoding its contents."""
                assert process.stdin and process.stdout
                print(encode(command), file=process.stdin, flush=True)
                line = process.stdout.readline()
                if not line:
                    raise RuntimeError(f"Native host exited with {process.poll()}")
                result = json.loads(line)
                if "error" in result:
                    raise RuntimeError(result["error"])
                return result

            yield native
        assert process.returncode == 0


def observed(state: Json) -> Json:
    """Keep measured pose, clock and scheduler progress independent of rendering."""
    run = state["execution"]
    feedback = run["feedback"]
    tick = state["accepted_tick"]
    assert abs(tick * POLICY["timestep_s"] - feedback["time_s"]) <= POLICY["absolute"]["seconds"]
    assert not feedback["fault"] and not run["error"]
    return dict(tick=tick, revision=state["scene"]["revision"], status=run["status"],
                action=run["action_index"], receipts=len(run["receipts"]),
                positions=feedback["positions"], time_s=feedback["time_s"],
                poses={i["id"]: i["transform"] for i in state["scene"]["instances"]})


def compare(expected: Any, actual: Any, maxima: Json, path: str = "trace", unit: str = "") -> None:
    """Report the first differing field. Identifiers, work, order and ticks are exact."""
    if isinstance(expected, dict):
        assert isinstance(actual, dict), (path, "expected object", actual)
        assert expected.keys() == actual.keys(), (path, expected.keys(), actual.keys())
        for key, value in expected.items():
            metric = unit
            if key in ("bracket", "accepted_fraction", "safe_fraction"):
                metric = "fraction"
            elif key.endswith("_s"):
                metric = "seconds"
            elif key.endswith("_mm") or key == "translation_m":
                metric = "mm"
            elif key in ("positions", "rotation_xyz_deg"):
                metric = "axis_mm_or_degree"
            compare(value, actual[key], maxima, f"{path}.{key}", metric)
    elif isinstance(expected, list):
        assert isinstance(actual, list), (path, "expected list", actual)
        assert len(expected) == len(actual), (path, len(expected), len(actual))
        for index, value in enumerate(expected):
            compare(value, actual[index], maxima, f"{path}[{index}]", unit)
    elif unit and expected is not None:
        assert type(actual) in (float, int), (path, expected, actual)
        delta = abs(expected - actual) * (1000 if ".translation_m[" in path else 1)
        assert math.isfinite(delta), (path, expected, actual)
        maxima[unit] = max(maxima[unit], delta)
        assert delta <= POLICY["absolute"][unit], (path, expected, actual, delta, unit)
    else:
        assert type(expected) is type(actual) and expected == actual, (path, expected, actual)


def trial(browser: Browser | None, case: Json, variant: str, incoming: str | None,
          trace: list[Json], report: Json) -> str:
    """Replay a commanded sweep, a held retry, and any verified withdrawal."""
    shuffled = variant == "permuted"
    saved = ""
    stop = None
    with ExitStack() as stack:
        guard = permute(case["guard"], mask=True) if shuffled else case["guard"]
        rpc = stack.enter_context(host(browser, case["files"], guard, "svg" if shuffled else "none",
                                       report["displays"]))
        state = rpc(dict(op="snapshot"))
        trace.append(dict(initial=observed(state)))
        for _ in range(POLICY["max_attempts"]):
            before = state
            tick = before["accepted_tick"]
            result = rpc(dict(op="tick"))
            state = rpc(dict(op="snapshot"))
            trace.append(dict(tick=result, after=observed(state)))
            sweep = result["sweep"]
            assert result["start_tick"] == tick
            assert result["committed"] == result["accepted"] == sweep["path_verified"]
            assert result["resulting_tick"] == state["accepted_tick"] == tick + int(result["committed"])
            assert result["resulting_revision"] == state["scene"]["revision"]
            if not result["committed"]:
                assert stop is None and state == before
                assert sweep["decision"] == case["expected"] != "verified"
                stop = tick
                report.update(stop_tick=stop, pair=sweep["surface_ids"], rule=sweep["rule_id"])
                retry = rpc(dict(op="tick"))
                trace.append(dict(retry=retry))
                assert retry == result and rpc(dict(op="snapshot")) == before
                assert not state["execution"]["receipts"]
                if case["expected"] == "unresolved":
                    break
                assert len(sweep["surface_ids"]) == 2
                request = dict(interpolation="linear_xyz", frames=case["withdrawal"],
                               scene_revision=state["scene"]["revision"])
                move = rpc(dict(op="move_obstacle", request=request))
                state = rpc(dict(op="snapshot"))
                trace.append(dict(withdrawal=move, after=observed(state)))
                assert move["accepted_fraction"] == 1 and move["sweep"]["decision"] == "verified"
                assert state["execution"] == before["execution"] and state["accepted_tick"] == tick
                continue

            assert sweep["decision"] == "verified"
            if state["accepted_tick"] == case["checkpoint_tick"]:
                saved = rpc(dict(op="checkpoint"))["checkpoint"]
                assert saved and state["execution"]["status"] == "running"
                if variant in ("local-restart", "cross-restart"):
                    transfer = incoming if variant == "cross-restart" else saved
                    assert transfer
                    report.update(restored_tick=state["accepted_tick"], source_sha256=digest(transfer))
                    stack.close()
                    rpc = stack.enter_context(host(browser, case["files"], permute(case["guard"]),
                                                   "canvas", report["displays"]))
                    assert rpc(dict(op="snapshot"))["accepted_tick"] == 0
                    assert rpc(dict(op="restore", checkpoint=transfer)) == {"restored": True}
                    restored = rpc(dict(op="snapshot"))
                    compare(observed(state), observed(restored), report["max_absolute"], "restored")
                    state = restored
            if state["execution"]["status"] == "completed":
                assert len(state["execution"]["receipts"]) == 1
                break
        else:
            raise AssertionError("Attempt limit reached")
    assert saved
    assert (stop is None) == (case["expected"] == "verified")
    assert (state["execution"]["status"] == "completed") == (case["expected"] != "unresolved")
    report.update(end_tick=state["accepted_tick"], events=len(trace))
    return saved


def verify(inputs: Path, output: Path) -> None:
    """Persist raw observations and numerical differences, including a failing trial."""
    output.mkdir(parents=True, exist_ok=True)
    summary: Json = dict(policy=POLICY, passed=False, runs=[])
    try:
        with sync_playwright() as playwright:
            browser = playwright.chromium.launch(executable_path=os.getenv("CHROME_PATH"))
            for name, case in build_cases(inputs).items():
                folder = output / name
                folder.mkdir(exist_ok=True)
                (folder / "case.json").write_text(encode(case))
                reference = None
                checkpoints: dict[str, str] = {}
                for variant in POLICY["variants"]:
                    for platform, runner, other in (("native", None, "wasm"), ("wasm", browser, "native")):
                        label = f"{platform}-{variant}"
                        report = dict(case=name, run=label, displays=[],
                                      max_absolute=dict.fromkeys(POLICY["absolute"], 0.))
                        summary["runs"].append(report)
                        trace: list[Json] = []
                        try:
                            saved = trial(runner, case, variant, checkpoints.get(other), trace, report)
                            if variant == "plain-1":
                                checkpoints[platform] = saved
                                (folder / f"{platform}.checkpoint.json").write_text(saved)
                            if reference is None:
                                reference = trace
                            compare(reference, trace, report["max_absolute"])
                            expected = POLICY["expected"][name]
                            compare(expected, {k: report.get(k) for k in expected}, report["max_absolute"], name)
                            print(name, label, report["end_tick"], report["max_absolute"], flush=True)
                        finally:
                            (folder / f"{label}.json.gz").write_bytes(gzip.compress(encode(trace).encode(), mtime=0))
            browser.close()
        summary["passed"] = True
    except Exception as error:
        summary["failure"] = repr(error)
        raise
    finally:
        (output / "report.json").write_text(json.dumps(summary, indent=2) + "\n")


if __name__ == "__main__":
    verify(Path(sys.argv[1]), Path(sys.argv[2]))
