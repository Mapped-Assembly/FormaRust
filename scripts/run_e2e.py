"""Run one policy cold, then pass verified probe memory between native machines."""

from __future__ import annotations

import argparse
import json
import time
from pathlib import Path

from embodied_p8 import Json, digest, save
from probe_memory import learn
from run_change import folder, inspect_run, trial
from run_exploration import FREEZE, ROOT, measurements
from run_risk import charge, inputs

PIN = ROOT / "fixtures/e2e/freeze.json"


def run(root: Path, binary: Path, gguf: Path | None, audit: bool = False) -> list[Json]:
    """Complete all cold runs first. Rotate the starting layout and replay every handoff."""
    data, prices = inputs()
    pin = json.loads(PIN.read_text())
    for name, expected in pin["files"].items():
        if digest((ROOT / name).read_bytes()) != expected:
            raise ValueError(f"Changed agent input {name}")
    layouts = data["layouts"]
    stream = next(s for s in data["streams"] if s["name"] == pin["stream"])
    price = prices[pin["price"]]
    if audit:
        manifest = json.loads((root / "manifest.json").read_text())
        live = manifest["provider"] == "gguf"
        if manifest["freeze"] != pin:
            raise ValueError("Different freeze")
    else:
        live = gguf is not None
        manifest = {
            "freeze": pin,
            "provider": "gguf" if live else "witness",
            "binary": digest(binary.read_bytes()),
            "model": FREEZE["weights"] if live else None,
        }
        root.mkdir(parents=True, exist_ok=False)
        save(root / "manifest.json", manifest)
    if manifest["model"] != (FREEZE["weights"] if live else None):
        raise ValueError("Different model")
    rows = []
    previous = {}
    for step in range(len(layouts)):
        for origin in range(len(layouts)):
            layout = layouts[(origin + step) % len(layouts)]
            mode = f"start{origin}-step{step}"
            dest = folder(root, layout, stream, mode)
            store = json.loads(previous[origin].read_text()) if step else {"version": 1, "counts": []}
            if not audit:
                started = time.monotonic()
                trial(root, binary, layout, stream, mode, gguf, prices=price, skills=store)
                save(dest / "wall.json", round(time.monotonic() - started, 3))
            session = inspect_run(dest, layout, stream, mode, live, price, skills=store)
            updated = learn(store, session)
            path = dest / "memory.json"
            if audit:
                if json.loads(path.read_text()) != updated:
                    raise ValueError("Memory differs from verified evidence")
            else:
                save(path, updated)
            previous[origin] = path
            history = session["history"]
            actions = [r["action"] for r in history]
            replies = [a["inference"] for a in actions if "inference" in a]
            bill = charge(session, price)
            rows.append(
                {
                    "start": origin,
                    "step": step,
                    "cell": layout["cell"],
                    "prior": sum(store["counts"]),
                    "first_choice": actions[0]["source"],
                    "calls": len(replies),
                    "tokens": sum(r["prompt_tokens"] + r["completion_tokens"] for r in replies)
                    if live
                    else 0,
                    "calibration": sum(a["kind"] == "calibrate" for a in actions),
                    "checks": sum(a["kind"] == "probe" for a in actions),
                    "mismatches": sum(bool(s.get("mismatch")) for s in history),
                    "commands": session["commands"],
                    "seconds": bill["seconds"],
                    "wall_seconds": json.loads((dest / "wall.json").read_text()),
                    "cost": bill["total"],
                    "failures": bill["failures"],
                }
            )
    table = measurements(rows)
    path = root / "results.csv"
    if audit:
        if path.read_text() != table:
            raise ValueError("Changed results")
    else:
        path.write_text(table)
    print(table, end="")
    return rows


def main() -> None:
    """Use live local weights for collection and recorded choices for offline audit."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    parser.add_argument("--binary", type=Path, default=Path("target/release/forma-service"))
    group = parser.add_mutually_exclusive_group(required=True)
    group.add_argument("--gguf", type=Path)
    group.add_argument("--audit", action="store_true")
    group.add_argument(
        "--preflight", action="store_true", help="Exercise the pipeline with fixed model replies"
    )
    args = parser.parse_args()
    rows = run(args.output, args.binary.resolve(), args.gguf, args.audit)
    if any(row["failures"] for row in rows):
        raise SystemExit("Incomplete jobs retained in results")


if __name__ == "__main__":
    main()
