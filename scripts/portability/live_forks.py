"""Exercise explicit workcell forks across native MuJoCo and offline Studio (#343)."""

from __future__ import annotations

import argparse
import hashlib
import json
import os
from pathlib import Path
from zipfile import ZIP_DEFLATED, ZipFile

from instance_motion import Json, encode
from live_checkpoint import cursor, fresh_studio, native, open_archive, save
from playwright.sync_api import Browser, Page, sync_playwright


def check_fork(parent: Path, child: Path) -> str:
    """Require exactly one new edge from these bytes and no change to the physical world."""
    before, after = cursor(parent), cursor(child)
    lineage = after.pop("lineage")
    assert lineage[:-1] == before.pop("lineage", [])
    edge = lineage[-1]
    run = after["target"]["run_id"]
    assert run.startswith("fork-") and run != before["target"]["run_id"]
    assert edge["run_id"] == run and edge["nonce"]
    assert edge["parent_run_id"] == before["target"]["run_id"]
    assert edge["parent_sha256"] == hashlib.sha256(parent.read_bytes()).hexdigest()
    assert (
        edge["fork_tick"] == before["tick"]
        and edge["fork_revision"] == before["revision"]
    )
    result = native("inspect", child)
    assert result["lineage"] == lineage and result["run_id"] == run
    before["target"]["run_id"] = run
    # Retain completed history verbatim. Only outstanding requests change owners.
    for old, new in zip(before["moves"], after["moves"], strict=True):
        if old["status"] == "accepted":
            request_id = new["request"]["request_id"]
            assert run in request_id and old["request"]["request_id"] != request_id
            old["request"]["request_id"] = request_id
    assert before == after
    with ZipFile(parent) as original, ZipFile(child) as forked:
        assert set(original.namelist()) == set(forked.namelist())
        for name in set(original.namelist()) - {"run.json", "package.json"}:
            assert original.read(name) == forked.read(name), name
    return run


def attach(page: Page, run: str) -> str:
    """Acquire a real permission on west and verify its owner."""
    page.click("#liveResume")
    page.click('[data-instance="west"]')
    page.click("#agentAttach")
    page.wait_for_selector("#agentBound")
    active = page.evaluate("async () => (await policy({op:'discover'})).result.active")
    assert active["run_id"] == run and active["instance_id"] == "west"
    return active["session_id"]


def browser_fork(page: Page, parent: Path, child: Path) -> str:
    """Fork the displayed frozen frame and verify the worker, screen and downloaded bytes."""
    previous = cursor(parent)
    parent_id = previous["target"]["run_id"]
    page.click("#liveFork")
    page.wait_for_function(
        "id => snapshot?.target?.run_id !== id && snapshot?.frozen", arg=parent_id
    )
    page.locator("#liveLineage").filter(has_text=parent_id).wait_for()
    assert str(previous["tick"]) in page.inner_text("#liveLineage")
    title = page.get_attribute("#liveLineage", "title")
    assert title and hashlib.sha256(parent.read_bytes()).hexdigest() in title
    assert not page.evaluate(
        "async () => (await policy({op:'discover'})).result.active"
    )
    assert page.evaluate("snapshot.tick") == previous["tick"]
    save(page, child)
    run = check_fork(parent, child)
    assert run == page.evaluate("snapshot.target.run_id")
    assert run in page.inner_text("#liveRun")
    return run


def round_trip(page: Page, source: Path, dest: Path) -> None:
    """Require a byte-identical save, including the lineage and all solver values."""
    save(page, dest)
    assert dest.read_bytes() == source.read_bytes(), (source, dest)
    assert native("inspect", source) == native("inspect", dest)


def check_requests(
    requests: list[Json], root: str, child: str, request_id: str
) -> None:
    """Distinguish inherited completed work from a new or rebound child request."""
    by_id = {r["request_id"]: r["target"]["run_id"] for r in requests}
    assert len(requests) == 2 and by_id[request_id] == child and child in request_id
    assert sorted(by_id.values()) == sorted([root, child])


def check_receipts(state: Json) -> None:
    """Verify chronological receipt attribution for completed work on either host."""
    completed = [
        (r["request_id"], r["target"]["run_id"])
        for r in state["requests"]
        if r["status"] == "completed"
    ]
    receipts = [(r["request_id"], r["run_id"]) for r in state["receipts"]]
    assert receipts and receipts == completed


def repack(source: Path, record: Json, dest: Path) -> None:
    """Recompress a checkpoint with a matching manifest for the given run document."""
    with ZipFile(source) as archive:
        files = {name: archive.read(name) for name in archive.namelist()}
    body = files["run.json"] = encode(record).encode()
    manifest = json.loads(files["package.json"])
    manifest["files"]["run.json"] = {
        "bytes": len(body),
        "sha256": hashlib.sha256(body).hexdigest(),
    }
    files["package.json"] = encode(manifest).encode()
    with ZipFile(dest, "w", ZIP_DEFLATED) as archive:
        for name, data in files.items():
            archive.writestr(name, data)


def reject_edits(
    page: Page, source: Path, sibling: Path, pending_root: Path
) -> list[str]:
    """Rehash the ZIP manifest so structural integrity alone cannot reject each edit."""
    cases = [
        "parent",
        "digest",
        "tick",
        "ancestor",
        "truncated",
        "run",
        "stripped-lineage",
        "sibling-request",
        "completed-root-request",
        "invalid-pending-root-request",
    ]
    control = source.with_name("repacked.forma.zip")
    repack(source, cursor(source), control)
    assert control.read_bytes() != source.read_bytes()
    assert native("inspect", source) == native("inspect", control)
    fork = source.with_name("repacked-child.forma.zip")
    native("fork", control, fork)
    check_fork(control, fork)
    other = cursor(sibling)
    for case in cases:
        record = cursor(source)
        edge = record["lineage"][-1]
        if case == "parent":
            edge["parent_run_id"] = other["target"]["run_id"]
        elif case == "digest":
            edge["parent_sha256"] = hashlib.sha256(sibling.read_bytes()).hexdigest()
        elif case == "tick":
            edge["fork_tick"] -= 1
        elif case == "ancestor":
            record["lineage"][0]["nonce"] = other["lineage"][0]["nonce"]
        elif case == "truncated":
            record["lineage"].pop(0)
        elif case == "run":
            record["target"]["run_id"] = other["target"]["run_id"]
        elif case == "stripped-lineage":
            record["target"]["run_id"] = record.pop("lineage")[0]["parent_run_id"]
        elif case == "completed-root-request":
            record["moves"][0]["request"]["request_id"] = "history-999"
        elif case == "invalid-pending-root-request":
            # This ID would be replaced by the child. Reject it before rekeying.
            record = cursor(pending_root)
            assert (
                not record.get("lineage")
                and record["moves"][-1]["status"] == "accepted"
            )
            record["moves"][-1]["request"]["request_id"] = " "
        else:
            foreign = other["moves"][-1]["request"]["request_id"]
            record["moves"][-1]["request"]["request_id"] = foreign
        bad = source.with_name(f"invalid-{case}.zip")
        repack(
            pending_root if case == "invalid-pending-root-request" else source,
            record,
            bad,
        )
        native("inspect", bad, reject=True)
        rejected = source.with_name("unexpected.forma.zip")
        native("fork", bad, rejected, reject=True)
        assert not rejected.exists()
        page.set_input_files("#liveFile", bad)
        page.locator("#liveFile:enabled").wait_for()
        assert page.locator("#agentLoad").is_hidden(), case
        bad.unlink()
    open_archive(page, control)
    return cases


def verify(
    browser: Browser, url: str, source: Path, out: Path, errors: list[str]
) -> Json:
    """Reproduce the two measurements in #343 and follow each branch across both hosts."""
    control = source / "control.forma.zip"
    original = control.read_bytes()
    root = cursor(control)
    assert (root["tick"], root["revision"]) == (937, 938) and not root.get("lineage")
    root_id = root["target"]["run_id"]
    resumed = out / "resumed.forma.zip"
    native("resume", control, 0, resumed)
    assert resumed.read_bytes() == original
    left, right = out / "native.forma.zip", out / "studio.forma.zip"
    result = native("fork", control, left)
    left_id = check_fork(control, left)
    assert result["run_id"] == left_id
    observed = native("observe", left)
    assert observed["run_id"] == left_id and observed["lineage"] == result["lineage"]
    assert result["receipts"][0]["run_id"] == root_id
    assert (
        result["receipts"][0]["request_id"] == root["moves"][0]["request"]["request_id"]
    )
    check_receipts(result)
    # The same host forking the same bytes twice must mint independent identities.
    again = out / "native-sibling.forma.zip"
    native("fork", control, again)
    assert check_fork(control, again) != left_id
    native("fork", control, left, reject=True)
    assert native("inspect", left) == result

    page = fresh_studio(browser, url, errors)
    open_archive(page, control)
    old = attach(page, root_id)
    round_trip(page, control, out / "ordinary.forma.zip")
    right_id = browser_fork(page, control, right)
    assert left_id != right_id
    assert attach(page, right_id) != old
    assert page.locator("#liveFork").is_hidden()
    assert page.evaluate("session_id => policy({op:'observe',session_id})", old)[
        "rejected"
    ]
    page.click("#recoverPrevious")
    page.locator("#liveRun").filter(has_text=root_id).wait_for()
    round_trip(page, control, out / "recovered-parent.forma.zip")
    page.close()

    branches = []
    for x, expected, path, run in [
        (5, 93.79972753313933, left, left_id),
        (120, 120.04295081844649, right, right_id),
    ]:
        moving = out / f"moving-{x}.forma.zip"
        state = native(
            "move", path, "west", encode({"axis-west": x, "y-west": 60}), 300, moving
        )
        frame = cursor(moving)
        assert (frame["tick"], frame["revision"]) == (1237, 1239)
        assert frame["lineage"] == cursor(path)["lineage"]
        request_id = frame["moves"][-1]["request"]["request_id"]
        check_requests(state["requests"], root_id, run, request_id)
        check_receipts(state)
        measured = state["positions"]["axis-west"]
        assert abs(measured - expected) < 1e-8, measured
        page = fresh_studio(browser, url, errors)
        open_archive(page, moving)
        assert page.evaluate("snapshot.feedback.positions") == state["positions"]
        round_trip(page, moving, out / f"reopened-{x}.forma.zip")
        check_requests(page.evaluate("snapshot.requests"), root_id, run, request_id)
        done = out / f"done-{x}.forma.zip"
        completed = native("resume", moving, 2000, done)
        assert (
            len(completed["receipts"]) == 2 and completed["lineage"] == frame["lineage"]
        )
        check_requests(completed["requests"], root_id, run, request_id)
        check_receipts(completed)
        page.click("#liveResume")
        page.locator("#state").filter(has_text="Ready").wait_for()
        round_trip(page, done, out / f"studio-done-{x}.forma.zip")
        check_receipts(page.evaluate("snapshot"))
        assert page.evaluate("snapshot.receipts") == completed["receipts"]
        page.close()
        # Issue the same move in a fresh WASM owner. Its local lease differs,
        # but the persisted branch identity and completed bytes must agree.
        page = fresh_studio(browser, url, errors)
        open_archive(page, path)
        attach(page, run)
        page.fill("#agentGoal", str(x))
        page.fill("#agentGoal1", "60")
        page.click("#agentSend")
        page.wait_for_selector("#agentHistory small")
        round_trip(page, done, out / f"studio-dispatched-{x}.forma.zip")
        check_receipts(page.evaluate("snapshot"))
        page.close()
        branches.append(
            {
                "goal_mm": x,
                "measured_mm": measured,
                "run_id": run,
                "request_id": request_id,
            }
        )
    assert branches[0]["request_id"] != branches[1]["request_id"]

    # Fork after completion as well as during the same move. Only unfinished work changes owner.
    settled = out / "done-5.forma.zip"
    descendant = out / "after-completion.forma.zip"
    inherited = native("fork", settled, descendant)
    check_fork(settled, descendant)
    assert inherited["receipts"] == native("inspect", settled)["receipts"]
    check_receipts(inherited)

    page = fresh_studio(browser, url, errors)
    moving = out / "moving-5.forma.zip"
    open_archive(page, moving)
    grandchild = out / "grandchild.forma.zip"
    grandchild_id = browser_fork(page, moving, grandchild)
    assert grandchild_id != right_id
    rebound = cursor(grandchild)["moves"][-1]["request"]["request_id"]
    check_requests(page.evaluate("snapshot.requests"), root_id, grandchild_id, rebound)
    page.click("#liveStep")
    page.locator("#liveTick").filter(has_text="1238").wait_for()
    step = out / "grandchild-step.forma.zip"
    native("resume", grandchild, 1, step)
    round_trip(page, step, out / "studio-grandchild-step.forma.zip")
    page.close()

    start = source / "start.forma.zip"
    factory = cursor(start)["factory"]
    assert factory["tick"] == 173 and factory["held"] == ["Forklift"]
    assert factory["running"]["cut"]["locks"] and "wrap" in factory["pending"]
    assert factory["running"]["fold"]["until"] == 174
    mid = out / "mid-action.forma.zip"
    native("fork", start, mid)
    check_fork(start, mid)
    after = native("resume", mid, 1, out / "mid-action-step.forma.zip")
    assert (
        "fold" in after["factory"]["completed"]
        and "wrap" in after["factory"]["pending"]
    )

    program = source / "program.forma.zip"
    tail = out / "program.forma.zip"
    page = fresh_studio(browser, url, errors)
    open_archive(page, program)
    program_id = browser_fork(page, program, tail)
    assert cursor(tail)["remaining"] == [{"axis-west": 65, "y-west": 30}]
    idle = out / "idle.forma.zip"
    native("resume", tail, 2000, idle)
    final = native("next", idle, 2000, out / "finished.forma.zip")
    assert final["remaining"] == [] and final["factory"]["status"] == "complete"
    assert len(final["requests"]) == 3
    check_receipts(final)
    assert sum(r["target"]["run_id"] == program_id for r in final["requests"]) == 2
    page.close()

    page = fresh_studio(browser, url, errors)
    rejected = reject_edits(page, grandchild, out / "moving-120.forma.zip", start)
    page.close()
    assert control.read_bytes() == original
    return {
        "parent_run_id": root_id,
        "parent_tick": 937,
        "branches": branches,
        "measured_tick": 1237,
        "grandchild_run_id": grandchild_id,
        "reserved_tick": 173,
        "queued_program": True,
        "byte_identical": True,
        "rejected": rejected,
    }


def main() -> None:
    """Write the independent checkpoints and a machine-readable comparison report."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--studio", type=Path, required=True)
    parser.add_argument("checkpoints", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    out = args.output.resolve()
    out.mkdir(parents=True)
    source = args.checkpoints.resolve()
    errors: list[str] = []
    with sync_playwright() as pw:
        browser = pw.chromium.launch(
            executable_path=os.getenv("CHROME_PATH"),
            args=["--enable-unsafe-swiftshader", "--use-angle=swiftshader"],
        )
        report = verify(browser, args.studio.resolve().as_uri(), source, out, errors)
        assert not errors, errors
        report["chromium"] = browser.version
        browser.close()
    (out / "report.json").write_text(encode(report), encoding="utf-8")
    print(encode(report))


if __name__ == "__main__":
    main()
