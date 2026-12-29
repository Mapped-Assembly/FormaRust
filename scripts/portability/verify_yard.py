"""Check a scripted sequence of eight independent physical dock handoffs."""

import argparse
import json
import os
from pathlib import Path
from tempfile import TemporaryDirectory

from instance_motion import Json
from live_checkpoint import cursor, fresh_studio, native, open_archive
from live_inventory import batch
from playwright.sync_api import Browser, Page, expect, sync_playwright
from transfer_recovery import reconcile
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
        native("resume", seed, 5000, end)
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


def export(root: Path, kit: Path, html: Path) -> None:
    """Compile the ordered handoffs with the blocked first trial as a variant."""
    native(
        "html",
        root / "0.zip",
        kit,
        html,
        root / "8.zip",
        "--sequence",
        *(root / f"{i}.zip" for i in range(1, 8)),
    )


def inspect(page: Page) -> Json:
    """Read the user-visible evidence without a privileged viewer API."""
    page.click("#info")
    page.wait_for_selector("#details[open]")
    data = json.loads(page.locator("#data").inner_text())
    page.click("#close")
    return data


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
    page.add_init_script("""window.sent=0;
    const send=Worker.prototype.postMessage;
    Worker.prototype.postMessage=function(...args){window.sent++;return send.apply(this,args)};""")
    page.goto(html.as_uri())
    page.click("#agent")
    expect(page.locator("#cancel")).to_be_hidden(timeout=180000)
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
    page.click("#resume")
    expect(page.locator("#status")).to_have_text("Stopped", timeout=60000)
    page.click("#resolve")
    expect(page.locator("#notice")).to_contain_text("UNCONFIRMED")
    manual = inspect(page)
    assert (
        manual["tick"] == control[8]["tick"]
        and manual["inventory"] == control[8]["inventory"]
    )
    page.select_option("#trial", "0")
    page.click("#reset")
    page.click("#agent")
    page.wait_for_function(
        "document.querySelector('#status').textContent==='Agent' && Number(document.querySelector('#tick').textContent)>0"
    )
    page.click("#cancel")
    expect(page.locator("#cancel")).to_be_hidden()
    (stopped,) = inspect(page)["trials"]
    assert stopped["stop"] == "cancelled" and stopped["tick"] < runs[0]["tick"]
    expect(page.locator("#outcome")).to_have_text("0")
    page.close()
    assert not errors, errors
    return {
        "trials": runs,
        "blocked": blocked,
        "cancelled": stopped,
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
        export(root, args.kit, html)
        browser = pw.chromium.launch(
            executable_path=os.getenv("CHROME_PATH"),
            args=["--enable-unsafe-swiftshader", "--use-angle=swiftshader"],
        )
        result = exercise(browser, html, root, control)
        studio_export(browser, args.studio.resolve(), root, out)
        browser.close()
        result["studio_return_tick"] = 2
        (out / "visit.json").write_text(json.dumps(result, indent=2) + "\n")


if __name__ == "__main__":
    main()
