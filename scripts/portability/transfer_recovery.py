"""Reconcile a physical payload after native and offline Studio interruptions."""

from __future__ import annotations

import argparse
import json
import os
from pathlib import Path
from typing import Any
from zipfile import ZIP_DEFLATED, ZipFile

from instance_motion import digest, encode, fixture, write_package
from live_checkpoint import cursor, fresh_studio, native, open_archive, save
from live_inventory import batch, browser_batch, request
from playwright.sync_api import Browser, Page, sync_playwright

Json = dict[str, Any]


def workcell(folder: Path) -> None:
    """A guided carton slides independently of the actuator and rests on the bed."""
    cell = fixture("slide", ("west", "east"), 0)
    payload = """
      <body name="bed" pos="-.85 0 -.035">
        <geom name="base" type="box" size=".30 .07 .01" friction=".03 .001 .001"/>
      </body>
      <body name="carton" pos="-.865 0 0">
        <joint name="travel" type="slide" axis="1 0 0" damping=".2"/>
        <joint name="settle" type="slide" axis="0 0 1"/>
        <geom name="load" type="box" size=".02 .02 .025" mass=".05" friction=".03 .001 .001"/>
      </body>
    """
    xml = cell["model.xml"].replace("</worldbody>", payload + "</worldbody>")
    cell["model.xml"] = xml
    config = cell["configuration.json"]
    config["artifacts"][0]["sha256"] = digest(xml)
    config["live_inventory"] = {
        "schema_id": "forma.inventory/1",
        "account": "source",
        "capacity": 1,
        "machines": ["west"],
        "tools": [],
        "initial": [
            {
                "at": "source",
                "source": "delivery-1",
                "entity": {
                    "id": "lot",
                    "components": [
                        {"material": "carton", "unit": "piece", "quantity": 1}
                    ],
                },
            }
        ],
        "warehouse": {"dock": "dock", "receiving_slots": 1, "dispatch_per_tick": 1},
    }
    config["live_transfer"] = {
        "id": "pull-1",
        "owner": "west",
        "lot": "lot",
        "payload": "carton",
        "support": "bed",
        "destination": "outbound",
        "destination_mm": [-750, 0, 0],
        "tolerance_mm": 20,
        "minimum_support_n": 0.2,
    }
    pin = digest(encode(config))
    cell["machine-package.json"]["adapter"]["configuration_sha256"] = pin
    cell["observation.json"]["identity"]["configuration_sha256"] = pin
    cell["observation.json"]["scope"]["agent_instances"] = ["west", "east"]
    write_package(folder, cell)


def reconcile(tick: int, **changes: Any) -> Json:
    """Request a decision without supplying an outcome or observations."""
    decision = {
        "operation": "resolve",
        "transfer": "pull-1",
        "owner": "west",
        "expected_revision": 1,
        "tick": tick,
    }
    return {"request": encode({"reconcile": {**decision, **changes}})}


def reject_forgery(page: Page, held: Path, confirmed: Path) -> None:
    """Transplant a consistent delivery journal onto a stranded carton and refresh hashes."""
    run = cursor(held)
    tick = run["tick"]
    journal = cursor(confirmed)["inventory"]
    journal["transfer"]["decision"]["tick"] = tick
    journal["receipts"][-1]["command"]["tick"] = tick
    journal["history"]["events"][0]["tick"] = tick
    run["inventory"] = journal
    with ZipFile(held) as src:
        files = {name: src.read(name) for name in src.namelist()}
    raw = encode(run)
    manifest = json.loads(files["package.json"])
    manifest["files"]["run.json"] = {"sha256": digest(raw), "bytes": len(raw.encode())}
    bad = held.with_name("forged.forma.zip")
    with ZipFile(bad, "w", ZIP_DEFLATED) as dst:
        for name, data in {
            **files,
            "run.json": raw,
            "package.json": encode(manifest),
        }.items():
            dst.writestr(name, data)
    native("inspect", bad, reject=True)
    page.set_input_files("#replaceFile", bad)
    page.locator("#agentStatus").filter(
        has_text=f"World kept at tick {tick}"
    ).wait_for()
    bad.unlink()


def finish_stranded(browser: Browser, url: str, root: Path) -> Json:
    """Complete the original claim after a second stroke, then retry from native."""
    errors: list[str] = []
    start = root / "correction.forma.zip"
    native("move", root / "final.forma.zip", "west", 150, 100, start)
    landed = root / "corrected.forma.zip"
    tick = native("resume", start, 2000, landed)["tick"]
    resolve = reconcile(tick)
    control = root / "corrected-control.forma.zip"
    expected = batch(start, control, [{"advance": 2000}, resolve])
    page = fresh_studio(browser, url, errors)
    open_archive(page, start)
    page.click("#liveResume")
    page.locator("#state").filter(has_text="Ready").wait_for()
    save(page, root / "correction-paused.forma.zip")
    assert (root / "correction-paused.forma.zip").read_bytes() == landed.read_bytes()
    assert browser_batch(page, [resolve]) == expected
    result = root / "corrected-studio.forma.zip"
    state = save(page, result)["inventory"]
    page.close()
    assert not errors, errors
    assert state["transfer"]["status"] == "delivered" and not state["lots"]
    assert len(state["history"]["events"]) == 1 and len(state["receipts"]) == 2
    retry = root / "corrected-retry.forma.zip"
    assert batch(result, retry, [resolve]) == expected
    assert result.read_bytes() == control.read_bytes() == retry.read_bytes()
    return {"tick": tick, "inventory": state, "byte_identical": True}


def trial(
    browser: Browser, url: str, root: Path, goal: int, cut: int, outcome: str
) -> Json:
    """Compare a worker handoff and lost acknowledgement with one native process."""
    root.mkdir(parents=True)

    def archive(name: str) -> Path:
        """Return a trial-local checkpoint path."""
        return root / f"{name}.forma.zip"

    seed, start, landed, control, paused, returned, final = map(
        archive, ["seed", "start", "landed", "control", "paused", "returned", "final"]
    )
    native("move", root.parent / "cell", "west", goal, 0, seed)
    native("resume", seed, cut, start)
    tick = native("resume", seed, 2000, landed)["tick"]
    assert cursor(start)["tick"] == cut < tick
    resolve = reconcile(tick)
    expected = batch(seed, control, [{"advance": 2000}, resolve])
    errors: list[str] = []
    page = fresh_studio(browser, url, errors)
    open_archive(page, start)
    bypass = request("bypass", "west", 1, cut, kind="release", reservation="pull-1")
    denied = browser_batch(
        page, [reconcile(cut), bypass, reconcile(cut, outcome="delivered")]
    )
    assert [r["error"]["code"] for r in denied] == [
        "UNCONFIRMED",
        "EVIDENCE_REQUIRED",
        "EVIDENCE_REQUIRED",
    ]
    save(page, archive("held"))
    assert archive("held").read_bytes() == start.read_bytes()
    page.click("#liveResume")
    page.locator("#state").filter(has_text="Ready").wait_for()
    pending = save(page, paused)["inventory"]
    assert paused.read_bytes() == landed.read_bytes()
    assert (
        pending["revision"] == 1
        and pending["reservations"]["pull-1"]["owner"] == "west"
    )
    assert not pending["history"]["events"] and pending["transfer"]["decision"] is None
    assert pending["transfer"]["driver_contact"] == (goal != 10)
    assert pending["receipts"][0]["engine"] == "mujoco"
    assert pending["receipts"][0]["evidence"] == "reservation"
    # A crash after motion but before committing can be resolved on either host.
    if outcome != "pending_reconciliation":
        native("move", paused, "west", 150, 1, archive("unacknowledged"), reject=True)
    assert batch(paused, archive("native"), [resolve]) == expected
    assert archive("native").read_bytes() == control.read_bytes()
    invalid = browser_batch(
        page,
        [
            reconcile(tick, owner="east"),
            reconcile(tick - 1),
            reconcile(tick, expected_revision=0),
        ],
    )
    ambiguous = outcome == "pending_reconciliation"
    assert [r["error"]["code"] for r in invalid] == [
        "OWNER",
        "TIME",
        "UNCONFIRMED" if ambiguous else "REVISION",
    ]
    assert browser_batch(page, [resolve]) == expected
    state = save(page, returned)["inventory"]
    page.close()
    assert returned.read_bytes() == control.read_bytes()
    assert state["transfer"]["status"] == outcome
    events = state["history"]["events"]
    if ambiguous:
        assert state == pending and expected[0]["error"]["code"] == "UNCONFIRMED"
    else:
        assert (
            state["revision"] == len(state["receipts"]) == 2
            and not state["reservations"]
        )
        receipt = expected[0]["receipt"]
        assert receipt == state["receipts"][1]
        assert receipt["engine"] == receipt["mode"] == "mujoco"
        assert receipt["evidence"] == (
            "settled_at_destination" if outcome == "delivered" else "settled_at_source"
        )
        if outcome == "delivered":
            assert not state["lots"] and len(events) == 1
            assert events[0]["action"] == {
                "kind": "dispatch",
                "destination": "outbound",
                "id": "lot",
                "reason": "shipment",
            }
        else:
            assert not events and state["lots"] == pending["lots"]
        native("move", returned, "west", 150, 1, archive("duplicate"), reject=True)
    retries = [
        resolve,
        reconcile(tick, owner="east"),
        reconcile(tick, operation="fresh"),
        bypass,
    ]
    replies = batch(returned, final, retries)
    assert replies[:1] == expected
    assert [r["error"]["code"] for r in replies[1:]] == (
        ["OWNER", "UNCONFIRMED", "EVIDENCE_REQUIRED"]
        if ambiguous
        else ["CONFLICT", "ALREADY_RECONCILED", "EVIDENCE_REQUIRED"]
    )
    assert final.read_bytes() == control.read_bytes()
    page = fresh_studio(browser, url, errors)
    open_archive(page, final)
    if ambiguous:
        reject_forgery(page, final, root.parent / "delivered" / "final.forma.zip")
    assert browser_batch(page, retries) == replies
    save(page, archive("retry"))
    assert archive("retry").read_bytes() == control.read_bytes()
    page.close()
    assert not errors, errors
    return {
        "goal_mm": goal,
        "interruption_tick": cut,
        "tick": tick,
        "inventory": state,
        "byte_identical": True,
        "retry_errors": [r["error"]["code"] for r in replies if not r["ok"]],
    }


def main() -> None:
    """Exercise delivered, untouched and ambiguous physical outcomes offline."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("studio", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    root = args.output.resolve()
    root.mkdir(parents=True)
    workcell(root / "cell")
    with sync_playwright() as pw:
        browser = pw.chromium.launch(
            executable_path=os.getenv("CHROME_PATH"),
            args=["--enable-unsafe-swiftshader", "--use-angle=swiftshader"],
        )
        results = [
            trial(
                browser,
                args.studio.resolve().as_uri(),
                root / status,
                goal,
                cut,
                status,
            )
            for goal, cut, status in [
                (150, 400, "delivered"),
                (10, 100, "at_source"),
                (80, 400, "pending_reconciliation"),
            ]
        ]
        correction = finish_stranded(
            browser, args.studio.resolve().as_uri(), root / "pending_reconciliation"
        )
        report = {
            "chromium": browser.version,
            "trials": results,
            "correction": correction,
            "forged_delivery_rejected": True,
        }
        (root / "report.json").write_text(encode(report), encoding="utf-8")
        print(encode(report))
        browser.close()


if __name__ == "__main__":
    main()
