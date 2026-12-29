"""Compare live inventory handoffs with uninterrupted MuJoCo controls."""

from __future__ import annotations

import argparse
import json
import os
import subprocess
from pathlib import Path
from typing import Any
from zipfile import ZIP_DEFLATED, ZipFile

from instance_motion import ROOT, SERVICE, digest, encode, fixture, write_package
from live_checkpoint import cursor, fresh_studio, native, open_archive, save
from live_forks import browser_fork
from playwright.sync_api import Browser, Page, sync_playwright

Json = dict[str, Any]


def request(
    operation: str, owner: str, revision: int, tick: int, **action: Any
) -> Json:
    """Use the same exact JSON text at both inventory boundaries."""
    return {
        "request": encode(
            {
                "apply": {
                    "operation": operation,
                    "owner": owner,
                    "expected_revision": revision,
                    "tick": tick,
                    "action": action,
                }
            }
        )
    }


def amount(qty: int) -> Json:
    """Return an exact steel mass in milligrams."""
    return {"material": "steel", "unit": "mg", "quantity": qty}


def batch(source: Path, output: Path, commands: list[Json]) -> list[Json]:
    """Advance and transact in a single native process with no intermediate save."""
    result = subprocess.run(
        [str(SERVICE), "live", "inventory", str(source), str(output)],
        input=encode(commands),
        text=True,
        capture_output=True,
        timeout=45,
        check=False,
    )
    assert result.returncode == 0, result.stderr
    return json.loads(result.stdout)["inventory_replies"]


def browser_batch(page: Page, commands: list[Json]) -> list[Json]:
    """Use the active frozen Studio worker and the real one-tick button."""
    replies = []
    for item in commands:
        if "advance" in item:
            assert item["advance"] == 1
            tick = page.evaluate("snapshot.tick")
            page.click("#liveStep")
            page.wait_for_function("t => snapshot.tick === t + 1", arg=tick)
        else:
            reply = page.evaluate(
                "text => window.formaLiveInventory(text)", item["request"]
            )
            replies.append(json.loads(reply))
    return replies


def corruptions(source: Path, root: Path) -> None:
    """Refresh outer hashes to test semantic validation of the journal."""
    with ZipFile(source) as bundle:
        files = {name: bundle.read(name) for name in bundle.namelist()}
    for kind in ("absent", "owner", "balance", "future", "receipt"):
        run = cursor(source)
        journal = run["inventory"]
        if kind == "absent":
            del run["inventory"]
            run["profile"] = "interactive-position/1"
        elif kind == "owner":
            journal["reservations"]["a"]["owner"] = "east"
        elif kind == "balance":
            journal["lots"]["blank"]["quantity"] += 1
        elif kind == "future":
            journal["receipts"][0]["command"]["tick"] += 1
        else:
            journal["receipts"][0]["revision"] += 1
        manifest = json.loads(files["package.json"])
        raw = encode(run)
        manifest["files"]["run.json"] = {
            "sha256": digest(raw),
            "bytes": len(raw.encode()),
        }
        bad = root / f"bad-{kind}.forma.zip"
        with ZipFile(bad, "w", ZIP_DEFLATED) as bundle:
            for name, data in {
                **files,
                "run.json": raw,
                "package.json": encode(manifest),
            }.items():
                bundle.writestr(name, data)
        native("inspect", bad, reject=True)


def experiment(browser: Browser, url: str, root: Path, winner: str, other: str) -> Json:
    """Run identical commands with each machine winning the only blank."""
    root.mkdir(parents=True)
    cell = fixture("xy", ("west", "east"), 1)
    config = cell["configuration.json"]
    config["live_inventory"] = json.loads(
        (ROOT / "fixtures/factory/inventory/contention.json").read_bytes()
    )
    pin = digest(encode(config))
    cell["machine-package.json"]["adapter"]["configuration_sha256"] = pin
    cell["observation.json"]["identity"]["configuration_sha256"] = pin
    cell["observation.json"]["scope"]["agent_instances"] = ["west", "east"]
    write_package(root / "cell", cell)

    def archive(name: str) -> Path:
        """Name an immutable checkpoint in this trial."""
        return root / (name + ".forma.zip")

    goal = encode({"axis-" + winner: 150, "y-" + winner: 60})
    seed, start, returned, final = map(archive, ("seed", "start", "returned", "final"))
    native("move", root / "cell", winner, goal, 0, seed)
    claim = request(
        "a",
        winner,
        0,
        173,
        kind="reserve",
        lot="blank",
        amount=amount(1000),
        tool="clamp",
    )
    rival = request(
        "b", other, 1, 173, kind="reserve", lot="blank", amount=amount(1000)
    )
    first = [{"advance": 173}, claim, rival]
    cut = request(
        "cut",
        winner,
        1,
        174,
        kind="commit",
        reservation="a",
        used=amount(600),
        product="plate",
        remainder="offcut",
    )
    hold = request(
        "hold",
        other,
        2,
        174,
        kind="reserve",
        lot="offcut",
        amount=amount(400),
        tool="clamp",
    )
    middle = [claim, rival, {"advance": 1}, cut, hold]
    cancel = request("cancel", other, 3, 175, kind="release", reservation="hold")
    last = [
        cut,
        {"advance": 1},
        cancel,
        cancel,
        request("spent", winner, 4, 175, kind="reserve", lot="blank", amount=amount(1)),
        request("early", other, 4, 176, kind="reserve", lot="offcut", amount=amount(1)),
        request(
            "left",
            winner,
            4,
            175,
            kind="reserve",
            lot="offcut",
            amount=amount(250),
            tool="clamp",
        ),
        request(
            "right", other, 5, 175, kind="reserve", lot="offcut", amount=amount(150)
        ),
        request(
            "excess", other, 6, 175, kind="reserve", lot="offcut", amount=amount(1)
        ),
        request(
            "second",
            winner,
            6,
            175,
            kind="commit",
            reservation="left",
            used=amount(250),
            product="washer",
            remainder="tail",
        ),
        request(
            "last",
            other,
            7,
            175,
            kind="commit",
            reservation="right",
            used=amount(150),
            product="ring",
        ),
        request(
            "a",
            winner,
            0,
            173,
            kind="reserve",
            lot="blank",
            amount=amount(999),
            tool="clamp",
        ),
        cut,
    ]
    complete = {"advance": 2000}
    control = batch(seed, archive("control"), first + middle + last + [complete])
    batch(seed, archive("boundary"), first + middle)
    replies = batch(seed, start, first)
    opening = cursor(start)
    assert (
        opening["tick"] == 173
        and opening["inventory"]["reservations"]["a"]["owner"] == winner
    )
    assert replies[1]["error"]["code"] == "RESERVED"
    if winner == "west":
        corruptions(start, root)
    errors: list[str] = []
    page = fresh_studio(browser, url, errors)
    open_archive(page, start)
    assert save(page, archive("reopened")) == opening
    assert archive("reopened").read_bytes() == start.read_bytes()
    if winner == "west":
        page.set_input_files("#replaceFile", root / "bad-owner.forma.zip")
        page.locator("#agentStatus").filter(
            has_text="World kept at tick 173"
        ).wait_for()
        assert save(page, archive("rollback")) == opening
    replies.extend(browser_batch(page, middle))
    boundary = save(page, returned)
    assert boundary == cursor(archive("boundary"))
    assert returned.read_bytes() == archive("boundary").read_bytes()
    assert (
        boundary["tick"] == 174
        and boundary["inventory"]["reservations"]["hold"]["owner"] == other
    )
    page.close()
    replies.extend(batch(returned, final, last + [complete]))
    assert replies == control
    assert final.read_bytes() == archive("control").read_bytes()
    # Independent Studio continuation with no intervening save or host change.
    page = fresh_studio(browser, url, errors)
    open_archive(page, start)
    assert browser_batch(page, middle + last) == control[2:]
    page.click("#liveResume")
    page.locator("#state").filter(has_text="Ready").wait_for()
    end = save(page, archive("studio"))
    assert archive("studio").read_bytes() == final.read_bytes()
    page.close()
    # Branch while the only blank and clamp are reserved. Replaying a claim
    # is idempotent in the new ledger, and its next commit leaves the parent intact.
    page = fresh_studio(browser, url, errors)
    open_archive(page, start)
    child = archive("fork")
    child_id = browser_fork(page, start, child)
    child_replies = browser_batch(page, middle)
    assert child_replies == batch(child, archive("fork-native"), middle)
    assert all(reply.pop("run_id") == child_id for reply in child_replies)
    assert child_replies == control[2:6]
    branched = save(page, archive("fork-studio"))
    assert branched["inventory"] == boundary["inventory"]
    assert archive("fork-native").read_bytes() == archive("fork-studio").read_bytes()
    assert cursor(start) == opening
    page.close()
    assert not errors, errors
    assert end["inventory"]["lots"] == {
        "plate": amount(600),
        "washer": amount(250),
        "ring": amount(150),
    }
    assert end["inventory"]["revision"] == 8 and not end["inventory"]["reservations"]
    assert replies[0] == replies[2] and replies[4]["receipt"] == replies[6]["receipt"]
    assert replies[7] == replies[8] and replies[9]["error"]["code"] == "MISSING"
    assert [r["error"]["code"] for r in replies if not r["ok"]] == [
        "RESERVED",
        "RESERVED",
        "MISSING",
        "TIME",
        "RESERVED",
        "CONFLICT",
    ]
    assert (
        replies[-1]["receipt"] == replies[4]["receipt"]
        and replies[-1]["state"] == end["inventory"]
    )
    assert end["moves"][-1]["status"] == "completed" and end["tick"] == 937
    return {
        "winner": winner,
        "fork_run_id": child_id,
        "ticks": [173, 174, end["tick"]],
        "inventory": end["inventory"],
        "byte_identical": True,
        "rejections": [r["error"]["code"] for r in replies if not r["ok"]],
    }


def main() -> None:
    """Run the two selection orders in a fresh artifact directory."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("studio", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    root = args.output.resolve()
    with sync_playwright() as pw:
        browser = pw.chromium.launch(
            executable_path=os.getenv("CHROME_PATH"),
            args=["--enable-unsafe-swiftshader", "--use-angle=swiftshader"],
        )
        results = [
            experiment(browser, args.studio.resolve().as_uri(), root / a, a, b)
            for a, b in [("west", "east"), ("east", "west")]
        ]
        report = {"chromium": browser.version, "trials": results}
        (root / "report.json").write_text(encode(report), encoding="utf-8")
        print(encode(report))
        browser.close()


if __name__ == "__main__":
    main()
