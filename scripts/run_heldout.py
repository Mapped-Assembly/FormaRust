"""Freeze, validate and score data-only production challenges with mid-run outages."""

from __future__ import annotations

import argparse
import gzip
import hashlib
import json
import subprocess
import sys
import time
from pathlib import Path
from string import ascii_uppercase
from tempfile import TemporaryDirectory

from embodied_p8 import Json, digest, save
from run_transfer import audit, snapshot
from servo_assembly import run, withdraw
from team_llm import Local
from team_production import catalog, ready

ROOT = Path(__file__).resolve().parents[1]
CELLS = ROOT / "fixtures/heldout"
FREEZE = json.loads((CELLS / "freeze.json").read_text())
LIMIT = FREEZE["calls"]
NEW_CELLS = ROOT / "fixtures/heldout21"
NEW_FREEZE = json.loads((NEW_CELLS / "freeze.json").read_text())


def verify_policy(freeze: Json = FREEZE) -> None:
    """Require the policy files published before fixture design."""
    if any(freeze[k] != FREEZE[k] for k in ("weights", "model", "calls", "seeds")):
        raise ValueError("Incompatible evaluation settings")
    for name, expected in freeze["policy"].items():
        if digest((ROOT / name).read_bytes()) != expected:
            raise ValueError(f"Frozen file changed: {name}")


def paths(spec: Json, event: Json, seed: int) -> dict[bool, list[str]]:
    """Find feasibility and dead-end witnesses independently of model outputs."""
    order, bindings = catalog(spec, seed)
    witnesses = {}

    def visit(state: Json, letters: list[str]) -> None:
        """Explore both outcomes under the declared outage without querying the policy."""
        if len(witnesses) == 2:
            return
        if len(letters) == event["after"]:
            state = withdraw(state, bindings, event["disable"])
        stock = state["stock"]
        if all(stock.get(k, 0) >= n for k, n in state["goal"].items()):
            witnesses.setdefault(True, letters)
            return
        options = ready(state)
        if not options:
            witnesses.setdefault(False, letters)
            return
        if len(letters) >= LIMIT:
            return
        for label, key in zip(ascii_uppercase, options):
            op = next(o for o in state["operations"] if o["id"] == key)
            next_stock = {k: v for k, v in stock.items() if k not in op["inputs"]} | op["outputs"]
            visit(state | {"stock": next_stock}, letters + [label])

    visit(order, [])
    return witnesses


class Witness:
    """Offline validation only. Witness labels never enter a model trial."""

    def __init__(self, letters: list[str]) -> None:
        """Keep one preflight path."""
        self.letters = iter(letters)

    def __call__(self, text: str, labels: str, steps: int = 1, *, purpose: str = "inference") -> Json:
        """Exercise the native service using the selected path."""
        return {"label": next(self.letters), "provider": "witness"}


def preflight(cell: Path, out: Path, binary: Path, *, lookahead: bool = False) -> None:
    """Require real successful and stranded physical paths before sealing."""
    spec = json.loads((cell / "cell.json").read_text())
    event = json.loads((cell / "scenario.json").read_text())
    for seed in FREEZE["seeds"]:
        routes = paths(spec, event, seed)
        print(cell.name, seed, routes, flush=True)
        if len(routes) != 2 or len(routes[True]) <= event["after"]:
            raise ValueError("Missing viable or stranded witness")
        checks = [(str(outcome), labels, outcome) for outcome, labels in routes.items()]
        checks.append(("first legal", ["A"] * LIMIT, None))
        if lookahead:
            checks.append(("first viable", ["A"] * LIMIT, None))
        for name, labels, outcome in checks:
            filtered = name == "first viable"
            report = run(
                binary,
                cell,
                out / str(seed) / name.replace(" ", "-"),
                seed,
                production_model=Witness(labels),
                call_limit=LIMIT,
                outage=event,
                lookahead=filtered,
            )
            print(
                name if outcome is None else "witness",
                report["passed"],
                report["failure"],
                report["actions"],
                flush=True,
            )
            if (
                not report["replay"]["passed"]
                or (outcome is not None and report["passed"] != outcome)
                or (
                    not report["passed"]
                    and report["failure"]
                    != ("No feasible continuation" if filtered else "No ready production assignment")
                )
            ):
                raise ValueError("Witness failed")


def fingerprint(cell: Path) -> Json:
    """Bind all three inputs before inference, including the hidden disturbance."""
    return {file: digest((cell / file).read_bytes()) for file in ("cell.json", "cell.xml", "scenario.json")}


def evaluate(folder: Path, cell: Path, seed: int, missing: bool, *, lookahead: bool = False) -> Json:
    """Audit from committed inputs and classify stranded orders separately from controls."""
    event = json.loads((cell / "scenario.json").read_text())
    with TemporaryDirectory() as tmp:
        expected = Path(tmp) / "world"
        snapshot(cell, expected, event["omit"] if missing else None)
        if any(p.read_bytes() != (folder / "world" / p.name).read_bytes() for p in expected.iterdir()):
            raise ValueError("Wrong trial world")
    result = audit(folder, seed, missing, FREEZE["weights"], {}, outage=event, lookahead=lookahead)
    with gzip.open(folder / "session.json.gz", "rt") as stream:
        session = json.load(stream)
    report = json.loads((folder / "report.json").read_text())
    if not missing and "outage" not in session:
        raise ValueError("No disturbance")
    actual = [
        r["command"]["action"]["action_id"] for r in session["trace"]["timeline"] if r["tool"] == "dispatch"
    ]
    if actual != report["actions"] or session.get("failure") != report["failure"]:
        raise ValueError("Report disagrees with physical trace")
    if lookahead:
        result["pruned"] = sum(
            item["remaining"] is None
            for row in session["decisions"]
            for item in row["decision"].get("counterfactuals", [])
        )
    return result | {
        "cell": cell.name,
        "outage": session.get("outage"),
        "strokes": report["actions"][::2],
        "wall_seconds": json.loads((folder / "wall.json").read_text()),
    }


def main() -> None:
    """Run the sealed challenge in fresh processes or check stored evidence offline."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    parser.add_argument("--gguf", type=Path)
    parser.add_argument("--binary", type=Path, default=Path("target/release/forma-service"))
    parser.add_argument(
        "--suite",
        choices=("p2", "regression", "p21", "baseline"),
        default="p2",
        help="p2 or regression on original cells, baseline or p21 on new cells. Regression and p21 enable lookahead.",
    )
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--audit", action="store_true")
    mode.add_argument("--preflight", action="store_true")
    args = parser.parse_args()
    lookahead = args.suite in ("regression", "p21")
    cells = NEW_CELLS if args.suite in ("baseline", "p21") else CELLS
    freeze = NEW_FREEZE if lookahead else FREEZE
    verify_policy(freeze)
    seals = json.loads((cells / "commitments.json").read_text())
    root = args.output.resolve()
    if not args.audit:
        root.mkdir(parents=True, exist_ok=False)
    if not (args.audit or args.preflight):
        if not args.gguf:
            parser.error("--gguf required")
        with args.gguf.open("rb") as stream:
            if hashlib.file_digest(stream, "sha256").hexdigest() != FREEZE["weights"]:
                raise ValueError("Wrong model")
    results = []
    for name, seal in seals.items():
        cell = cells / name
        if fingerprint(cell) != seal:
            raise ValueError("World changed since commitment")
        if args.preflight:
            preflight(cell, root / name, args.binary.resolve(), lookahead=lookahead)
            continue
        event = json.loads((cell / "scenario.json").read_text())
        for seed, missing in [*((s, False) for s in FREEZE["seeds"]), (1, True)]:
            folder = root / f"{name}-{seed}-{int(missing)}"
            if not args.audit:
                snapshot(cell, folder / "world", event["omit"] if missing else None)
                start = time.monotonic()
                subprocess.run(
                    [
                        sys.executable,
                        str(Path(__file__).resolve()),
                        "_trial",
                        str(args.binary.resolve()),
                        str(folder),
                        str(seed),
                        str(args.gguf.resolve()),
                        json.dumps(event),
                        str(int(lookahead)),
                    ],
                    check=True,
                )
                save(folder / "wall.json", time.monotonic() - start)
            row = evaluate(folder, cell, seed, missing, lookahead=lookahead)
            print(json.dumps(row), flush=True)
            results.append(row)
    if args.preflight:
        return
    summary = {"freeze": freeze, "commitments": seals, "trials": results}
    if args.audit:
        if json.loads((root / "summary.json").read_text()) != summary:
            raise ValueError("Changed summary")
    else:
        save(root / "summary.json", summary)


if __name__ == "__main__":
    if sys.argv[1:2] == ["_trial"]:
        lookahead = bool(int(sys.argv[7]))
        verify_policy(NEW_FREEZE if lookahead else FREEZE)
        folder = Path(sys.argv[3])
        run(
            Path(sys.argv[2]),
            folder / "world",
            folder,
            int(sys.argv[4]),
            production_model=Local(Path(sys.argv[5])),
            call_limit=LIMIT,
            outage=json.loads(sys.argv[6]),
            lookahead=lookahead,
        )
    else:
        main()
