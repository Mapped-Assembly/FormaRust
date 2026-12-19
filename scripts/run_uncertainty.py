"""Paired cold starts on sealed, partially observed production cells."""

from __future__ import annotations

import argparse
import csv
import gzip
import io
import json
import random
import time
from collections.abc import Iterator
from concurrent.futures import ProcessPoolExecutor
from functools import lru_cache
from pathlib import Path
from tempfile import TemporaryDirectory

from embodied_p8 import Json, digest, save
from production_event import resource, reveal
from run_heldout import ROOT, Witness, fingerprint
from run_transfer import snapshot
from servo_assembly import phases, run, validate
from team_llm import Local, Recorded
from team_objectives import Coordinator
from team_production import catalog
from uncertain_policy import BUDGET, MODES, decide

CELLS = ROOT / "fixtures/uncertainty"
FREEZE = json.loads((CELLS / "freeze.json").read_text())


def verify() -> Json:
    """Fail closed on policy, schedule or input drift."""
    if (FREEZE["calls"], FREEZE["actions"], FREEZE["seeds"], tuple(FREEZE["modes"])) != (
        BUDGET,
        BUDGET,
        list(range(10)),
        MODES,
    ):
        raise ValueError("Budget or schedule mismatch")
    for path, expected in FREEZE["policy"].items():
        if digest((ROOT / path).read_bytes()) != expected:
            raise ValueError(f"Changed policy: {path}")
    seals = json.loads((CELLS / "commitments.json").read_text())
    if len(seals) != 3 or any(fingerprint(CELLS / name) != seal for name, seal in seals.items()):
        raise ValueError("Changed challenge")
    return seals


def setup(cell: Path, world: Path, seed: int, missing: bool) -> Json:
    """Pair identical visible catalogs across two alternative hidden outcomes."""
    scenario = json.loads((cell / "scenario.json").read_text())
    snapshot(cell, world, scenario["omit"] if missing else None)
    spec = json.loads((world / "cell.json").read_text())
    rng = random.Random(seed // 2)
    rng.shuffle(spec["capabilities"])
    if seed % 2:
        # Compensate for the legacy catalog reversal. Handles still vary.
        spec["capabilities"].reverse()
    save(world / "cell.json", spec)
    return scenario["events"][seed % 2]


def witnesses(spec: Json, event: Json, seed: int) -> dict[bool, list[str]]:
    """Find physical test paths from the dependency graph without calling a policy."""
    order, bindings = catalog(spec, seed)
    paths = {}

    def visit(state: Json, letters: list[str], depth: int) -> None:
        """Enumerate immediate legal options up to the action budget."""
        stock = state["stock"]
        if state["goal"].keys() <= stock.keys():
            paths.setdefault(True, letters)
            return
        options = []
        for op in state["operations"]:
            if (op["inputs"].keys() | op["tools"].keys()) <= stock.keys():
                remainder = {k: 1 for k in stock if k not in op["inputs"]}
                if not remainder.keys() & op["outputs"].keys():
                    options.append(remainder | op["outputs"])
        if not options:
            paths.setdefault(False, letters)
        if depth >= BUDGET:
            raise ValueError("Unexpected cyclic or oversized challenge")
        for i, after in enumerate(options):
            updated = state | {"stock": after}
            if depth + 1 == event["after"]:
                updated = reveal(updated, bindings, event, seed, after.copy())
            visit(updated, letters + ([chr(65 + i)] if len(options) > 1 else []), depth + 1)

    visit(order, [], 0)
    return paths


def preflight(cell: Path, binary: Path, root: Path) -> None:
    """Demonstrate native paths for both events, with no model or answer sharing."""
    for seed in (0, 1):
        dest = root / str(seed)
        event = setup(cell, dest / "world", seed, False)
        spec = json.loads((dest / "world/cell.json").read_text())
        paths = witnesses(spec, event, seed)
        if True not in paths:
            raise ValueError("Unsolvable disturbance")
        for outcome, labels in paths.items():
            report = run(
                binary,
                dest / "world",
                dest / str(outcome),
                seed,
                production_model=Witness(labels),
                policy="llm",
                event=event,
            )
            print(cell.name, seed, outcome, report["actions"], report["failure"], flush=True)
            if (
                not report["replay"]["passed"]
                or report["passed"] != outcome
                or report["failure"] != (None if outcome else "No feasible continuation")
            ):
                raise ValueError("Invalid native path")


@lru_cache(maxsize=1)
def load_weights(weights: Path) -> Local:
    """Keep one weight mapping per process. Local resets its context before each call."""
    model = Local(weights)
    if model.model != FREEZE["weights"]:
        raise ValueError("Wrong weights")
    return model


def worker(dest: Path, binary: Path, mode: str, seed: int, event: Json, weights: Path) -> None:
    """Start one simulator and, where needed, a fresh model context."""
    if mode == "deterministic":
        model = Witness([])
    else:
        model = load_weights(weights)
        model.net.reset()
    report = run(
        binary,
        dest / "world",
        dest,
        seed,
        production_model=model,
        call_limit=BUDGET,
        policy=mode,
        event=event,
    )
    if not report["replay"]["passed"] or report["failure"] not in (
        None,
        "No feasible continuation",
        "Action budget exhausted",
    ):
        raise ValueError(f"Physical or inference failure: {report['failure']}")


def schedule(seals: Json) -> Iterator[tuple[str, int, bool, str]]:
    """Match ten stocked runs and one missing-body control per world and policy."""
    for name in seals:
        for seed, missing in [(s, False) for s in FREEZE["seeds"]] + [(1, True)]:
            for mode in MODES:
                yield name, seed, missing, mode


def trial(root: Path, binary: Path, weights: Path, name: str, seed: int, missing: bool, mode: str) -> None:
    """Run an isolated trial and store its elapsed wall time."""
    dest = root / f"{name}-{seed}-{int(missing)}-{mode}"
    event = setup(CELLS / name, dest / "world", seed, missing)
    start = time.monotonic()
    worker(dest, binary, mode, seed, event, weights)
    save(dest / "wall.json", time.monotonic() - start)
    print(dest.name, flush=True)


def evaluate(root: Path, name: str, seed: int, missing: bool, mode: str) -> Json:
    """Rebuild the sealed world, actions, inferences, event and provenance from evidence."""
    dest = root / f"{name}-{seed}-{int(missing)}-{mode}"
    with TemporaryDirectory() as tmp:
        world = Path(tmp) / "world"
        event = setup(CELLS / name, world, seed, missing)
        for path in world.iterdir():
            if path.read_bytes() != (dest / "world" / path.name).read_bytes():
                raise ValueError("Changed opening world")
        source = (world / "cell.json").read_bytes()
        spec = json.loads(source)
        if (world / "cell.xml").read_bytes() != (dest / "fixture/model.xml").read_bytes():
            raise ValueError("Changed physical model")
    report = json.loads((dest / "report.json").read_text())
    with gzip.open(dest / "session.json.gz", "rt") as stream:
        session = json.load(stream)
    replay = report["replay"]
    if (
        not replay["passed"]
        or replay["provider_calls"]
        or report["spec_sha256"] != digest(source)
        or session["production_seed"] != seed
        or session["team_call_limit"] != BUDGET
        or report["production"] != session["decisions"]
    ):
        raise ValueError("Unbound trial")
    order, bindings = catalog(spec, seed)
    lots = {resource(seed, k): [body] for k, body in spec["units"].items()}
    recorded = Recorded({})
    leader = Coordinator(recorded, BUDGET, [], 0)
    motions = iter(row for row in session["trace"]["timeline"] if row["tool"] == "dispatch")
    actions = []
    receipt = None
    terminal = None
    tokens = 0
    choices = 0
    elapsed = 0.0
    for used, row in enumerate(session["decisions"]):
        if terminal or row["request"] != order:
            raise ValueError("Unexpected decision or inventory")
        recorded.record = row["decision"]
        decision = decide(order, leader, mode, used)
        if recorded.record != decision:
            raise ValueError("Decision drift")
        if decision["status"] != "proposed":
            terminal = decision["status"]
            break
        choices += decision["options"] > 1
        if "inference" in decision:
            reply = decision["inference"]
            if reply["provider"] != "gguf" or reply["model"] != FREEZE["weights"]:
                raise ValueError("Model mismatch")
            tokens += reply["prompt_tokens"] + reply["completion_tokens"]
        key = decision["route"][0]
        op = bindings[key]
        for phase, _, _ in phases(op):
            action = next(motions, None)
            expected = op["axis"] + "-" + phase
            if not action or action["command"]["action"]["action_id"] != expected:
                raise ValueError("Wrong native action")
            validate(action["result"], op, phase)
            elapsed = action["result"]["observation"]["time_s"]
            actions.append(expected)
        members = [body for k in op["inputs"] for body in lots.pop(resource(seed, k))]
        output = resource(seed, next(iter(op["outputs"])))
        if output in lots:
            raise ValueError("Duplicate lot")
        lots[output] = members
        if dict.fromkeys(lots, 1) != decision["expected"]:
            raise ValueError("Wrong predicted inventory")
        order = order | {"stock": dict.fromkeys(lots, 1)}
        if used + 1 == event["after"]:
            order = reveal(order, bindings, event, seed, lots)
            receipt = event | {"time_s": elapsed}
    failure = {
        "complete": None,
        "stranded": "No feasible continuation",
        "exhausted": "Action budget exhausted",
    }[terminal]
    complete = terminal == "complete"
    if (
        next(motions, None)
        or actions != report["actions"]
        or lots != report["lots"]
        or receipt != session.get("event")
        or failure != session.get("failure")
        or failure != report["failure"]
        or complete != session["protocol_completed"]
        or complete != report["passed"]
        or complete != (order["goal"].keys() <= lots.keys())
        or (complete and (missing or receipt is None))
    ):
        raise ValueError("Invalid terminal evidence")
    return {
        "cell": name,
        "seed": seed,
        "missing": missing,
        "mode": mode,
        "status": terminal,
        "event": seed % 2,
        "revealed": receipt is not None,
        "strokes": [a.removesuffix("-during") for a in actions[::2]],
        "calls": leader.calls,
        "choices": choices,
        "tokens": tokens,
        "commands": replay["commands_replayed"],
        "sim_seconds": round(elapsed, 6),
        "wall_seconds": round(json.loads((dest / "wall.json").read_text()), 3),
    }


def measurements(rows: list[Json]) -> str:
    """Export one compact row per trial, including controls and pre-event stops."""
    output = io.StringIO()
    writer = csv.DictWriter(output, fieldnames=list(rows[0]), lineterminator="\n")
    writer.writeheader()
    for row in rows:
        writer.writerow(row | {"strokes": " ".join(row["strokes"])})
    return output.getvalue()


def main() -> None:
    """Run the matched protocol or independently audit archived evidence."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    parser.add_argument("--gguf", type=Path)
    parser.add_argument("--csv", type=Path, help="Export audited trial measurements")
    parser.add_argument("--jobs", type=int, default=1)
    parser.add_argument("--binary", type=Path, default=Path("target/release/forma-service"))
    group = parser.add_mutually_exclusive_group()
    group.add_argument("--preflight", action="store_true")
    group.add_argument("--audit", action="store_true")
    args = parser.parse_args()
    seals = verify()
    root = args.output.resolve()
    binary = args.binary.resolve()
    if not args.audit:
        if not args.preflight and not args.gguf:
            parser.error("Supply --gguf for model trials")
        root.mkdir(parents=True, exist_ok=False)
        if args.preflight:
            for name in seals:
                preflight(CELLS / name, binary, root / name)
            return
        with ProcessPoolExecutor(max_workers=args.jobs) as pool:
            tasks = [pool.submit(trial, root, binary, args.gguf.resolve(), *case) for case in schedule(seals)]
            for task in tasks:
                task.result()
    rows = [evaluate(root, *case) for case in schedule(seals)]
    summary = {"freeze": FREEZE, "commitments": seals, "trials": rows}
    if args.audit:
        if json.loads((root / "summary.json").read_text()) != summary:
            raise ValueError("Changed summary")
    else:
        save(root / "summary.json", summary)
    if args.csv:
        with args.csv.open("x", newline="") as stream:
            stream.write(measurements(rows))
    for mode in MODES:
        for name in seals:
            selected = [r for r in rows if r["mode"] == mode and r["cell"] == name and not r["missing"]]
            print(mode, name, sum(r["status"] == "complete" for r in selected), "/", len(selected))


if __name__ == "__main__":
    main()
