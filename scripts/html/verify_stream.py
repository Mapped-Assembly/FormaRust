"""Exercise external restocking, backpressure and replay on an installed service."""

from __future__ import annotations

import hashlib
import json
import subprocess
import sys
from pathlib import Path
from typing import Any

from verify_pipeline import generate, verify


def delivery(sequence: int) -> dict[str, Any]:
    """Represent one lot from an external supplier."""
    return {"sequence": sequence, "lot": f"source-{sequence}", "destination": "truck"}


def exercise(service: Path, folder: Path, jam: int | None) -> None:
    """Stream multiple lots through one process, then audit its boundary records."""
    generate(folder, 5, jam)
    requests = [delivery(1), delivery(2)]
    if jam is None:
        requests = [
            delivery(2),
            {"sequence": 1},
            delivery(1),
            delivery(1),
            delivery(2),
            delivery(3),
            delivery(4),
        ]
    data = "".join(json.dumps(item) + "\n" for item in requests)
    (folder / "deliveries.jsonl").write_text(data)
    result = subprocess.run(
        [service, "stream", folder / "machine-package.json", folder / "task.json"],
        input=data,
        text=True,
        capture_output=True,
        timeout=180,
        check=False,
    )
    (folder / "reports.jsonl").write_text(result.stdout)
    (folder / "stderr.txt").write_text(result.stderr)
    assert result.returncode == (0 if jam is None else 1), result.stderr
    lines = result.stdout.splitlines()
    ready = json.loads(lines[0])
    assert ready["status"] == "awaiting_delivery" and ready["next"] == 1
    assert len(ready["slots"]) == 5
    if jam is not None:
        # Even a queued second delivery must not overwrite stranded stock.
        assert len(lines) == 2
    else:
        assert len(lines) == len(requests) + 1
    previous = ""
    elapsed = 0.0
    seen = set()
    sequence = 1
    for raw, request in zip(lines[1:], requests[: len(lines) - 1], strict=True):
        response = json.loads(raw)
        if request != delivery(sequence):
            assert response["status"] == "rejected"
            continue
        assert response["delivery"] == request
        assert response["previous"] == previous
        digest = response["digest"]
        assert raw.count(f'"digest":"{digest}",') == 1
        unsigned = raw.replace(f'"digest":"{digest}",', "", 1)
        assert hashlib.sha256(unsigned.encode()).hexdigest() == digest
        previous = digest
        assert abs(response["start_s"] - elapsed) < 1e-7
        elapsed = response["end_s"]
        assert elapsed > response["start_s"]
        verify(response["execution"], 5, jam)
        ledger = response["ledger"]
        events = ledger["history"]["events"]
        incoming = {
            e["action"]["entity"]["id"]
            for e in events
            if e["action"]["kind"] == "receive"
        }
        assert incoming == {
            f"{sequence}/carton{i}" for i in range(5)
        } and seen.isdisjoint(incoming)
        seen.update(incoming)
        outgoing = {
            e["action"]["id"] for e in events if e["action"]["kind"] == "dispatch"
        }
        if jam is None:
            assert response["status"] == "dispatched" and not ledger["active"]
            assert outgoing == incoming and len(events) == 20
            # The generated solver uses a 2 ms grid. Derive the local tick
            # independently from the continuous clock across lot boundaries.
            duration = response["end_s"] - response["start_s"]
            steps = round(duration / 0.002)
            assert abs(duration - steps * 0.002) < 1e-9
            assert all(e["tick"] == 0 for e in events if e["action"]["kind"] == "receive")
            assert all(e["tick"] == steps * 2 for e in events if e["action"]["kind"] == "dispatch")
            assert all(
                abs(value) <= 0.25
                for value in response["boundary"]["positions"].values()
            )
            assert (
                response["boundary"]["time_s"]
                > response["execution"]["feedback"]["time_s"]
            )
        else:
            assert response["status"] == "reconciliation_required"
            assert not outgoing and set(ledger["active"]) == incoming
        audit = {
            "history": ledger["history"],
            "observed": [
                {"id": key, "location": loc} for key, loc in ledger["active"].items()
            ],
        }
        replay = subprocess.run(
            [service, "audit-lifecycle"],
            input=json.dumps(audit),
            capture_output=True,
            text=True,
            check=True,
            timeout=15,
        )
        assert json.loads(replay.stdout) == ledger
        sequence += 1
    assert len(seen) == (20 if jam is None else 5)
    print(folder.name, len(seen), "received", elapsed, "solver seconds", flush=True)


if __name__ == "__main__":
    if not __debug__:
        raise RuntimeError("Verification requires assertions")
    for blocked in (None, 1):
        exercise(
            Path(sys.argv[1]).resolve(),
            Path(sys.argv[2]) / ("clear" if blocked is None else "jam"),
            blocked,
        )
