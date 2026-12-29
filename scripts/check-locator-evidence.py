"""Challenge native locator verdicts before, during and after the final load hold."""

from __future__ import annotations

import argparse
import gzip
import json
import runpy
from collections.abc import Callable
from pathlib import Path

from embodied_p8 import HERE, Json

REPLAY = runpy.run_path(str(HERE / "replay-embodied-session.py"))
QUERY = {"op": "locator_evidence"}
Call = Callable[[Json], Json]


def disabled(call: Call) -> None:
    """Require explicit host opt-in before exposing a locator verdict."""
    if call(QUERY)["ok"]:
        raise ValueError("Ordinary session accepted an evidence request")


def check(binary: Path, folder: Path, expected: str) -> None:
    """Replay up to the pull endpoint, then challenge the live score in the same process."""
    fixture = folder / "fixture"
    session = json.loads(gzip.decompress((folder / "session.json.gz").read_bytes()))
    prefix = {"initial": session["initial"], "trace": {"timeline": []}}
    if expected == "passed":
        result = REPLAY["replay"](binary, fixture, prefix, after_replay=disabled)
        if not result["passed"]:
            raise ValueError(result["error"])

    timeline = session["trace"]["timeline"]
    last = max(i for i, event in enumerate(timeline) if event["tool"] == "wait")
    prefix["trace"]["timeline"] = timeline[:last]

    def challenge(call: Call) -> None:
        """Complete the recorded hold, check read-only access and invalidate stale evidence."""
        if call(QUERY)["result"]["status"] != "inconclusive":
            raise ValueError("Scored an incomplete hold")
        for event in timeline[last:]:
            REPLAY["compare"](call(event["command"])["result"], event["result"])
        observed = call({"op": "observe"})["result"]
        REPLAY["compare"](observed, session["final_state"])
        identity = observed["observation"]["identity"]
        verdict = call(QUERY)["result"]
        if verdict["status"] != expected or verdict["end"] != identity:
            raise ValueError(f"Wrong verdict or endpoint for {folder.name}")
        forged = "failed" if expected == "passed" else "passed"
        if call(dict(QUERY, status=forged, observations=[]))["ok"]:
            raise ValueError("Accepted caller-supplied evidence")
        if call(QUERY)["result"] != verdict or call({"op": "observe"})["result"] != observed:
            raise ValueError("Query changed the verdict or physical state")
        wait = dict(
            timeline[last]["command"],
            expected_revision=identity["runtime_revision"],
            seconds=0.02,
        )
        if not call(wait)["ok"] or call(QUERY)["result"]["status"] != "inconclusive":
            raise ValueError("Additional motion failed to invalidate the previous verdict")

    result = REPLAY["replay"](binary, fixture, prefix, locator=True, after_replay=challenge)
    if not result["passed"]:
        raise ValueError(result["error"])


def main() -> None:
    """Exercise both physical outcomes without changing the verification artifacts."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("verification", type=Path)
    args = parser.parse_args()
    check(args.binary, args.verification / "assembled", "passed")
    check(args.binary, args.verification / "missing-right", "failed")
    print("Both locator verdicts reproduced. Incomplete, forged and stale evidence rejected.")


if __name__ == "__main__":
    main()
