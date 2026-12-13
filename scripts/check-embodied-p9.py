"""Run Goose policy checks over pinned P8 conversations without a provider."""

import argparse
import gzip
import json
import os
import subprocess
from pathlib import Path

from embodied_p8 import HERE, digest, save, score


def main() -> None:
    """Extract real decision inputs, preserving the original session and rubric."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    args.output.mkdir(parents=True, exist_ok=False)
    root = HERE.parent / "evidence/embodied-p8/live/holdout"
    for row in json.loads((root / "summary.json").read_text())["rows"]:
        if row["mode"] != "goose":
            continue
        folder = root / f"{row['seed']}-{row['family']}"
        raw = gzip.decompress((folder / "goose.json.gz").read_bytes())
        if digest(raw) != row["session_sha256"]:
            raise ValueError(folder)
        session = json.loads(raw)
        if score(session, json.loads((folder / "rubric.json").read_text()))["passed"] != row["passed"]:
            raise ValueError("P8 baseline score changed")
        conversations = [session["conversation"]]
        if session.get("handoff"):
            conversations.insert(0, session["handoff"]["conversation"])
        events = session["trace"]["timeline"]
        for event in events:
            if isinstance(event.get("result"), dict):
                event["result"].pop("recorded_observations", None)
        save(args.output / (folder.name + ".json"), {"events": events, "roles": conversations})
    subprocess.run(
        [
            "cargo",
            "test",
            "--locked",
            "--manifest-path",
            "spikes/goose/Cargo.toml",
            "--bin",
            "live_reasoning",
            "p9::",
            "--",
            "--include-ignored",
            "--nocapture",
        ],
        check=True,
        env=dict(os.environ, FORMA_P9=str(args.output.resolve())),
    )


if __name__ == "__main__":
    main()
