"""Check a scripted sequence of eight independent physical dock handoffs."""

import argparse
import hashlib
import json
import os
from pathlib import Path
from tempfile import TemporaryDirectory
from time import perf_counter

from instance_motion import Json
from live_checkpoint import cursor, fresh_studio, native, open_archive
from live_inventory import batch
from playwright.sync_api import Browser, Page, expect, sync_playwright
from transfer_recovery import reconcile
from verify_live_html import installed, measured_resume
from yard_visit import DOCK, SLOTS, handoff


def references(root: Path) -> list[Json]:
    """Generate distinct pinned pallet worlds and uninterrupted native controls."""
    root.mkdir(parents=True, exist_ok=True)
    results = []
    for i in range(9):
        folder = root / f"cell{i}"
        goal = handoff(folder, i % 8, i == 8)
        seed = root / f"{i}.zip"
        native("move", folder, "west", goal, 0, seed)
        spec = json.loads((folder / "configuration.json").read_bytes())["live_transfer"]
        end = root / f"end{i}.zip"
        resume_s, benchmark = measured_resume(seed, 5000, end)
        state = cursor(end)
        tick = state["tick"]
        final = root / f"final{i}.zip"
        result = batch(
            end, final, [reconcile(tick, operation="html-confirm", transfer=spec["id"])]
        )[0]
        assert result["ok"] == (i != 8), result
        inventory = cursor(final)["inventory"]
        if i == 8:
            assert (
                result["error"]["code"] == "UNCONFIRMED"
                and inventory == state["inventory"]
            )
        pos = state["integration"]
        row = {
            "lot": spec["lot"],
            "native_resume_s": resume_s,
            "native_benchmark": benchmark,
            "tick": tick,
            "status": state["moves"][-1]["status"],
            "drive_mm": pos[1] * 1000,
            "pallet_mm": (
                spec["destination_mm"][0]
                + (goal - 20 if i < 4 or i == 8 else 20 - goal)
            )
            + 1000 * pos[3],
            "inventory": inventory,
        }
        results.append(row)
        print(i, tick, row["status"], flush=True)
    (root / "reference.json").write_text(json.dumps(results))
    return results


def export(root: Path, kit: Path, html: Path) -> Json:
    """Compare two clean installs and invalidate evidence for a changed tail."""
    # The obstruction is the alternative to the first leg. All eight nominal
    # legs, including the last outbound pallet, must be bound to the reference.
    seeds = [root / f"{i}.zip" for i in (0, 8, *range(1, 8))]
    data, manifest = installed(root / "a", kit, seeds)
    assert manifest["sequence"] and len(manifest["worlds"]) == 9
    assert (data, manifest) == installed(root / "b", kit, seeds, prior=manifest)

    altered = root / "changed"
    goal = handoff(altered, 7, drive_kp=320000)
    seed = root / "changed.zip"
    native("move", altered, "west", goal, 0, seed)
    other, changed = installed(root / "c", kit, [*seeds[:-1], seed], prior=manifest)
    assert data != other
    assert changed["worlds"][:-1] == manifest["worlds"][:-1]
    final = changed["worlds"][-1]
    assert final["files"]["model.xml"] != manifest["worlds"][-1]["files"]["model.xml"]
    assert final["source_sha256"] != manifest["worlds"][-1]["source_sha256"]
    html.write_bytes(data)
    html.with_suffix(".manifest.json").write_text(
        json.dumps(manifest, indent=2) + "\n", encoding="utf-8"
    )
    return {
        "bytes": len(data),
        "sha256": hashlib.sha256(data).hexdigest(),
        "identical_installed_builds": True,
        "changed_last_drive_sha256": hashlib.sha256(other).hexdigest(),
        "stale_manifest_rejected": True,
        "modes": manifest["modes"],
    }


def inspect(page: Page) -> Json:
    """Read the user-visible evidence without a privileged viewer API."""
    page.click("#info")
    page.wait_for_selector("#details[open]")
    data = json.loads(page.locator("#data").inner_text())
    page.click("#close")
    return data


def delay_clock(page: Page) -> None:
    """Withhold the first timer wakeup for 250 ms on the actual offline worker."""
    expect(page.locator("#resume")).to_be_enabled(timeout=30000)
    assert len(page.workers) == 1
    page.workers[0].evaluate("""() => {
        const interval = self.setInterval.bind(self);
        self.setInterval = (tick, period) => {
            self.setInterval = interval;
            const due = performance.now() + 250;
            return interval(() => { if (performance.now() >= due) tick(); }, period);
        };
    }""")


def clock_results(page: Page) -> Json:
    """Require one accepted owner and an unchanged reservation per competing batch."""
    batches = page.evaluate("batches")
    # Eight nominal, one obstructed and one cancelled run.
    assert len(batches) == 10
    for attempt in batches:
        assert attempt["manualDisabled"] and attempt["tick"] == 10, attempt
        assert attempt["manualRejected"] and attempt["unchanged"], attempt
        assert attempt["reservations"] == 1
        conflicts = attempt["errors"]
        assert len(conflicts) == 6 and all("Agent owns" in c for c in conflicts[:4])
        assert "Stop the agent" in conflicts[4] and "Stale clock tick" in conflicts[5]
    first = page.evaluate("firstOverrun")
    assert first["owner"] == "timer" and first["limitedMs"] >= 149, first
    assert first["tick"] == 50 and abs(first["seconds"] - 0.1) < 1e-9, first
    return {"first_overrun": first, "contested_batches": batches}


def check_replay(
    page: Page, root: Path, control: list[Json], runs: list[Json]
) -> float:
    """Check every handoff and one moving pallet sample per leg against native."""
    before = page.evaluate("window.sent")
    page.click("#replay")
    expect(page.locator("#status")).to_have_text("Replay")
    worst = 0.0
    seconds = 0.0
    for i, (run, ref) in enumerate(zip(runs, control[:8], strict=True)):
        page.select_option("#handoff", str(run["start"]))
        expect(page.locator("#tick")).to_have_text("0")
        for index in (run["start"] + 50, run["end"]):
            page.locator("#seek").evaluate(
                "(e,v)=>{e.value=v;e.dispatchEvent(new Event('input'))}", index
            )
            evidence = inspect(page)
            sample = evidence["sample"]
            assert sample["run"] == i
            assert abs(sample["time"] - seconds - 0.002 * sample["tick"]) < 1e-8
            assert sample["contacts"], sample
            x = next(
                b["position_mm"][0]
                for b in sample["frame"]["bodies"]
                if b["index"] == 4
            )
            if index == run["end"]:
                drive, pallet = ref["drive_mm"], ref["pallet_mm"]
                expect(page.locator("#outcome")).to_have_text(str(i + 1))
            else:
                assert sample["tick"] == 500
                path = root / f"sample{i}.zip"
                native("resume", root / f"{i}.zip", 500, path)
                pos = cursor(path)["integration"]
                start = SLOTS[i] if i < 4 else DOCK
                drive, pallet = 1000 * pos[1], 1000 * (start + pos[3])
            worst = max(worst, abs(x - pallet), abs(sample["axis"] - drive))
            assert worst <= 2, (i, index, x, pallet, sample["axis"], drive)
        seconds += 0.002 * ref["tick"]
    page.select_option("#handoff", "0")
    page.click("#play")
    page.wait_for_function("Number(document.getElementById('seek').value)>0")
    page.click("#play")
    page.click("#replay")
    assert page.evaluate("window.sent") == before
    assert inspect(page)["trials"] == runs
    return worst


def exercise(browser: Browser, html: Path, root: Path, control: list[Json]) -> Json:
    """Run the deterministic agent, reject obstruction credit and cancel in flight."""
    errors = []
    page = browser.new_page(offline=True)
    page.on("pageerror", lambda e: errors.append(str(e)))
    page.on(
        "request",
        lambda r: (
            errors.append(r.url) if r.url.startswith(("http:", "https:")) else None
        ),
    )
    page.add_init_script(path=Path(__file__).with_name("clock-probe.js"))
    page.on("websocket", lambda ws: errors.append(ws.url))
    started = perf_counter()
    page.goto(html.as_uri())
    expect(page.locator("#agent")).to_be_enabled(timeout=30000)
    startup_s = perf_counter() - started
    started = perf_counter()
    page.click("#agent")
    expect(page.locator("#cancel")).to_be_hidden(timeout=180000)
    visit_s = perf_counter() - started
    evidence = inspect(page)
    runs = evidence["trials"]
    assert len(runs) == 8, page.locator("#notice").inner_text()
    assert [r["label"] for r in runs] == [
        "in1",
        "in2",
        "in3",
        "in4",
        "out4",
        "out3",
        "out2",
        "out1",
    ]
    for run, ref in zip(runs, control[:8], strict=True):
        assert [step["stage"] for step in run["steps"]] == [
            "load",
            "motion",
            "reconcile",
        ]
        assert run["dispatched"] and run["status"] == ref["status"] == "completed"
        assert run["tick"] == ref["tick"] and run["inventory"] == ref["inventory"]
    worst = check_replay(page, root, control, runs)
    page.select_option("#trial", "1")
    page.click("#agent")
    expect(page.locator("#cancel")).to_be_hidden(timeout=90000)
    (blocked,) = inspect(page)["trials"]
    assert blocked["error"] == "UNCONFIRMED" and not blocked["dispatched"]
    assert blocked["tick"] < control[8]["tick"] and blocked["stop"] == "cancelled", (
        blocked
    )
    assert blocked["status"] == "obstructed" and blocked["obstruction"]["contacts"]
    for field in ("reservations", "receipts", "lots", "history", "revision"):
        assert blocked["inventory"][field] == control[8]["inventory"][field]
    page.click("#reset")
    delay_clock(page)
    page.click("#resume")
    expect(page.locator("#clock")).to_contain_text("Overload", timeout=30000)
    expect(page.locator("#status")).to_have_text("Stopped", timeout=60000)
    page.click("#resolve")
    expect(page.locator("#notice")).to_contain_text("UNCONFIRMED")
    manual = inspect(page)
    assert manual["clock"]["overruns"] >= 1 and manual["clock"]["limitedMs"] >= 149
    assert (
        manual["tick"] == control[8]["tick"]
        and manual["inventory"] == control[8]["inventory"]
    )
    page.select_option("#trial", "0")
    page.click("#reset")
    expect(page.locator("#clock")).to_have_text("Paused", timeout=30000)
    page.click("#agent")
    page.wait_for_function(
        "document.querySelector('#status').textContent==='Agent' && Number(document.querySelector('#tick').textContent)>0"
    )
    page.click("#cancel")
    expect(page.locator("#cancel")).to_be_hidden()
    (stopped,) = inspect(page)["trials"]
    assert stopped["stop"] == "cancelled" and stopped["tick"] < runs[0]["tick"]
    expect(page.locator("#outcome")).to_have_text("0")
    clocks = clock_results(page)
    page.close()
    assert not errors, errors
    return {
        "startup_s": startup_s,
        "native_resume_s": [row["native_resume_s"] for row in control],
        "native_benchmarks": [row["native_benchmark"] for row in control],
        "browser_visit_s": visit_s,
        "trials": runs,
        "blocked": blocked,
        "cancelled": stopped,
        "clock": clocks,
        "max_error_mm": worst,
        "external_requests": errors,
        "staging": "scripted",
        "simulated_seconds": sum(r["tick"] for r in runs) * 0.002,
    }


def studio_export(browser: Browser, studio: Path, root: Path, out: Path) -> None:
    """Prove the Studio button produces a portable, paused file at the exact tick."""
    errors = []
    page = fresh_studio(browser, studio.as_uri(), errors)
    open_archive(page, root / "0.zip")
    page.click("#liveStep")
    page.wait_for_function("snapshot.tick===1")
    with page.expect_download() as event:
        page.click("#liveHtml")
    html = out / "studio-export.html"
    event.value.save_as(html)
    assert page.evaluate("snapshot.frozen && snapshot.tick===1")
    page.close()
    page = browser.new_page(offline=True)
    page.on("pageerror", lambda e: errors.append(str(e)))
    page.goto(html.as_uri())
    expect(page.locator("#tick")).to_have_text("1", timeout=30000)
    expect(page.locator("#status")).to_have_text("Paused")
    expect(page.locator("#agent")).to_be_disabled()
    modes = page.evaluate(
        "JSON.parse(atob(document.getElementById('manifest').textContent)).capabilities.modes"
    )
    assert modes == {"live": 1, "agent": 0, "recorded_replay": 0}
    page.click("#step")
    expect(page.locator("#tick")).to_have_text("2")
    with page.expect_download() as event:
        page.click("#save")
    event.value.save_as(root / "returned.zip")
    native("resume", root / "0.zip", 2, root / "two.zip")
    assert cursor(root / "returned.zip") == cursor(root / "two.zip")
    page.close()
    assert not errors, errors


def main() -> None:
    """Write the offline visit, exported current trial and measured report."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("kit", type=Path)
    parser.add_argument("studio", type=Path)
    parser.add_argument("out", type=Path)
    args = parser.parse_args()
    out = args.out.resolve()
    out.mkdir(exist_ok=True, parents=True)
    with TemporaryDirectory() as tmp, sync_playwright() as pw:
        root = Path(tmp)
        control = references(root)
        html = out / "dock.html"
        build = export(root, args.kit, html)
        browser = pw.chromium.launch(
            executable_path=os.getenv("CHROME_PATH"),
            args=["--enable-unsafe-swiftshader", "--use-angle=swiftshader"],
        )
        result = exercise(browser, html, root, control)
        result["build"] = build
        studio_export(browser, args.studio.resolve(), root, out)
        browser.close()
        result["studio_return_tick"] = 2
        (out / "visit.json").write_text(json.dumps(result, indent=2) + "\n")


if __name__ == "__main__":
    main()
