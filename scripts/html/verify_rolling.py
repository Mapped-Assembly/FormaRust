"""Verify overlapping supply and process recovery against real native MuJoCo."""

from __future__ import annotations

import json
import subprocess
import sys
from copy import deepcopy
from pathlib import Path
from typing import Any

from verify_pipeline import generate


def fixture(folder: Path, jam: int | None = None, *, count: int = 2) -> None:
    """Split the indexed fixture into independent routes in the same world."""
    generate(folder, count, jam, independent=True)
    original = json.loads((folder / "task.json").read_bytes())
    tasks = []
    for i in range(count):
        task = deepcopy(original)
        f = task["factory"]
        project = f["project"]
        project["initial"] = [project["initial"][i]]
        jobs = project["jobs"][2 * i : 2 * i + 2]
        project["jobs"] = jobs
        jobs[0]["after"] = []
        jobs[1]["after"] = [jobs[0]["id"]]
        f["job"] = jobs[0]["id"]
        f["pipeline"]["following"] = [jobs[1]["id"]]
        task["actions"] = task["actions"][2 * i : 2 * i + 2]
        tasks.append(task)
    (folder / "tasks.json").write_text(json.dumps(tasks, indent=2))


def supply(n: int, slot: int) -> dict[str, Any]:
    """Submit a new external load with a sequence-qualified identity."""
    return {
        "id": n,
        "op": "supply",
        "slot": f"carton{slot}",
        "lot": f"lot{n}",
        "destination": "truck",
    }


def advance(n: int, steps: int) -> dict[str, Any]:
    """Request a bounded number of shared physics steps."""
    return {"id": n, "op": "advance", "steps": steps}


def command(service: Path, folder: Path, mode: str, log: str) -> list[str]:
    """Use the same model and tasks for baseline and recovered sessions."""
    return [
        str(service),
        "rolling",
        mode,
        str(folder / "machine-package.json"),
        str(folder / "tasks.json"),
        str(folder / log),
    ]


def exchange(
    proc: subprocess.Popen[str], request: dict[str, Any] | None = None
) -> dict[str, Any]:
    """Read a single flushed reply, optionally sending a command first."""
    assert proc.stdin and proc.stdout
    if request is not None:
        proc.stdin.write(json.dumps(request) + "\n")
        proc.stdin.flush()
    return json.loads(proc.stdout.readline())


def replay(service: Path, folder: Path) -> None:
    """Compare the recovered world, receipts and ledger against continuous operation."""
    fixture(folder)
    requests = [
        supply(1, 0),
        advance(2, 1100),
        supply(3, 1),
        advance(4, 850),
        advance(5, 600),
        supply(6, 0),
        advance(7, 1400),
        advance(8, 1500),
    ]
    baseline = subprocess.run(
        command(service, folder, "new", "baseline"),
        text=True,
        input="".join(json.dumps(q) + "\n" for q in requests),
        capture_output=True,
        timeout=90,
        check=True,
    )
    expected = [json.loads(line) for line in baseline.stdout.splitlines()]
    assert len(expected) == 9 and all(x["status"] == "committed" for x in expected[1:])
    assert expected[4]["state"]["slots"]["carton0"]["status"] == "returning"
    assert expected[5]["state"]["slots"]["carton0"]["status"] == "available"
    assert expected[5]["state"]["slots"]["carton1"]["status"] == "running"
    assert expected[5]["state"]["time_s"] == expected[6]["state"]["time_s"]
    assert (
        expected[5]["state"]["slots"]["carton1"]
        == expected[6]["state"]["slots"]["carton1"]
    )
    receipts = [r for reply in expected[1:] for r in reply["receipts"]]
    assert [r["delivery"]["sequence"] for r in receipts] == [1, 3, 6]
    for r in receipts:
        assert r["status"] == "dispatched" and not r["ledger"]["active"]
        assert len(r["execution"]["receipts"]) == 2
        assert [e["action"]["kind"] for e in r["ledger"]["history"]["events"]] == [
            "receive",
            "transfer",
            "transfer",
            "dispatch",
        ]
    # Kill during active transfer, during retraction and after a durable
    # shipment. Retry the last command to model a lost acknowledgement.
    for start, end in [(0, 3), (3, 4), (4, 5), (5, 8)]:
        args = command(service, folder, "resume" if start else "new", "restart")
        with subprocess.Popen(
            args, text=True, stdin=subprocess.PIPE, stdout=subprocess.PIPE
        ) as proc:
            try:
                ready = exchange(proc)
                assert (
                    ready["last"] == start
                    and ready["state"] == expected[start]["state"]
                )
                assert ready["digest"] == expected[start]["digest"]
                if start:
                    assert exchange(proc, requests[start - 1]) == {
                        "status": "duplicate",
                        "cached": expected[start],
                    }
                    assert exchange(proc, advance(start, 1))["status"] == "rejected"
                for i in range(start, end):
                    if i == 1:
                        assert exchange(proc, supply(2, 0))["status"] == "rejected"
                        assert exchange(proc, supply(4, 1))["status"] == "rejected"
                    assert exchange(proc, requests[i]) == expected[i + 1]
            finally:
                proc.kill()
                proc.wait(timeout=10)
    for i in range(9):
        assert (folder / "baseline" / f"{i}.json").read_bytes() == (
            folder / "restart" / f"{i}.json"
        ).read_bytes()
    # Simulate a crash after the data file is durable but before the head
    # pointer is replaced. There can be at most one such command.
    journal = folder / "restart"
    head = (journal / "head").read_bytes()
    (journal / "head").write_text(f"7 {expected[7]['digest']}")
    recovered = subprocess.run(
        command(service, folder, "resume", "restart"),
        input="",
        text=True,
        capture_output=True,
        timeout=90,
        check=True,
    )
    assert json.loads(recovered.stdout)["digest"] == expected[8]["digest"]
    assert (journal / "head").read_bytes() == head
    for i in [3, 8]:
        path = folder / "restart" / f"{i}.json"
        saved = path.read_bytes()
        if i == 8:
            path.unlink()
        else:
            path.write_bytes(saved + b" ")
        failed = subprocess.run(
            command(service, folder, "resume", "restart"),
            check=False,
            input="",
            text=True,
            capture_output=True,
            timeout=90,
        )
        assert failed.returncode and not failed.stdout
        path.write_bytes(saved)
    print(
        "Mid-cycle exchange and three restarts matched all eight committed commands",
        flush=True,
    )


def blocked(service: Path, folder: Path) -> None:
    """A stranded load must remain held after reopening the journal."""
    fixture(folder, 1)
    requests = [supply(1, 1), advance(2, 4000)]
    result = subprocess.run(
        command(service, folder, "new", "journal"),
        text=True,
        input="".join(json.dumps(q) + "\n" for q in requests),
        capture_output=True,
        timeout=90,
        check=True,
    )
    fault = json.loads(result.stdout.splitlines()[-1])
    assert fault["state"]["blocked"] and not fault["receipts"]
    state = fault["state"]["slots"]["carton1"]
    assert state["factory"]["running"]["unload1"]["locks"] == ["entity/carton1"]
    replayed = subprocess.run(
        command(service, folder, "resume", "journal"),
        text=True,
        input=json.dumps(supply(3, 1)) + "\n",
        capture_output=True,
        timeout=90,
        check=True,
    )
    ready, answer = map(json.loads, replayed.stdout.splitlines())
    assert (
        ready["state"] == fault["state"]
        and answer["status"] == "reconciliation_required"
    )
    print("Jammed reservation survived restart", flush=True)


if __name__ == "__main__":
    if not __debug__:
        raise RuntimeError("Verification requires assertions")
    binary = Path(sys.argv[1]).resolve()
    output = Path(sys.argv[2])
    replay(binary, output / "clear")
    blocked(binary, output / "jam")
