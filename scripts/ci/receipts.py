"""Collect actual per-host physics coverage after the existing verifiers pass."""
from __future__ import annotations

import json
import os
from pathlib import Path
from typing import Any

EXPECTED = json.loads(Path(__file__).with_name("physics.json").read_bytes())


def checked_ids(folder: Path, suite: str, host: str) -> list[str]:
    """Reject incomplete, substituted, duplicate, wrong-host or failed results."""
    rows = json.loads((folder / "summary.json").read_bytes())
    ids = sorted(row["id"] for row in rows)
    if ids != EXPECTED[suite] or len(ids) != len(set(ids)):
        raise ValueError(f"wrong case identities in {folder}: {ids}")
    if any(row["host"] != host or row["passed"] is not True for row in rows):
        raise ValueError(f"wrong host or failure in {folder}")
    return ids


def collect(root: Path, marker: Path, event: str) -> dict[str, Any]:
    """Distinguish a genuine replay from a shell exit and a push-only run."""
    if event not in ("push", "pull_request"):
        raise ValueError(f"unrecognized execution event {event}")
    selection = marker.read_text().strip() if event == "pull_request" else "push"
    if selection not in ({"selected", "not-selected"} if event == "pull_request" else {"push"}):
        raise ValueError("invalid replay decision")
    results: dict[str, Any] = {"event": event, "selection": selection, "trajectory": {}, "release": {}}
    for host in ("native", "wasm"):
        results["trajectory"][host] = checked_ids(root / "trajectory" / host, "trajectory", host)
        release = root / f"release-{host}"
        if selection == "selected":
            results["release"][host] = checked_ids(release, "release", host)
        elif (release / "summary.json").exists():
            raise ValueError("unexpected replay results on a non-replay path")
    return results


def main() -> None:
    """Publish the tested revision and case IDs alongside the existing evidence."""
    evidence = collect(Path("/tmp"), Path(os.environ["RUNNER_TEMP"]) / "replay-selection",
                       os.environ["GITHUB_EVENT_NAME"])
    evidence.update(revision=os.environ["GITHUB_SHA"], run=os.environ["GITHUB_RUN_ID"],
                    attempt=os.environ["GITHUB_RUN_ATTEMPT"])
    Path("target/execution-coverage.json").write_text(json.dumps(evidence, indent=2) + "\n")
    with Path(os.environ["GITHUB_STEP_SUMMARY"]).open("a", encoding="utf-8") as out:
        print(f"Both trajectory hosts verified. Release replay selection was {evidence['selection']}.", file=out)


if __name__ == "__main__":
    main()
