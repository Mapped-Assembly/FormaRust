"""Evaluate one-shot decisions under silent control reassignment in native MuJoCo."""

from __future__ import annotations

import argparse
import gzip
import json
import math
from collections.abc import Callable
from concurrent.futures import ProcessPoolExecutor
from functools import partial
from pathlib import Path
from tempfile import TemporaryDirectory

from commit_machine import instrument
from commit_policy import decide, motion
from embodied_p8 import Json, digest, save
from run_exploration import (
    CELLS,
    FREEZE,
    ROOT,
    audit_session,
    measurements,
    opening,
    position,
    run_native,
    stroke,
    verify,
    weights,
)
from run_heldout import Witness
from team_llm import Model, Recorded
from team_objectives import Coordinator

HOME = ROOT / "fixtures/commitment"
LIMITS = json.loads((HOME / "freeze.json").read_text())


def cases() -> list[Json]:
    """Bind the paired experiment to the frozen policy and original cell seals."""
    cells = verify()
    if (
        digest((ROOT / "scripts/commit_policy.py").read_bytes()) != LIMITS["policy"]
        or digest((CELLS / "freeze.json").read_bytes()) != LIMITS["parent"]
        or digest((ROOT / "scripts/commit_machine.py").read_bytes()) != LIMITS["instrument"]
        or (LIMITS["probes"], LIMITS["work"], LIMITS["calls"]) != (6, 1, 2)
    ):
        raise ValueError("Experiment drift")
    data = (HOME / "cases.json").read_bytes()
    if digest(data) != LIMITS["cases"]:
        raise ValueError("Changed cases")
    suite = json.loads(data)
    if {case["cell"] for case in suite} != set(cells):
        raise ValueError("Changed cells")
    return suite


def objective(case: Json, obs: Json) -> tuple[Json, Json, Json, int]:
    """Separate a public coupled objective from actuator and marker identities."""
    cell = CELLS / case["cell"]
    base, bindings, bodies = opening(cell, obs, case["order"], False)
    goal = base["goals"][case["goal"]]
    primary = goal["object"]
    ops = json.loads((cell / "cell.json").read_text())["capabilities"]
    index = next(i for i, o in enumerate(ops) if o["body"] == bodies[primary])
    bodies["r3"] = "sumSlide"
    bodies.update({f"r{i + 4}": f"mark{i}" for i in range(len(ops))})
    rest = {k: position(obs, v) for k, v in bodies.items()}
    shared = rest["r3"].copy()
    travel = math.dist(goal["at"], rest[primary])
    shared[0] += travel * case["scales"][index] * (-1 if case["conflict"] else 1)
    targets = {primary: goal["at"], "r3": shared}
    view = {"positions": rest, "targets": targets, "controls": base["controls"]}
    return view, bindings, bodies, index


def score_press(view: Json, bodies: Json, index: int, sample: Json, timeline: list[Json]) -> str:
    """Require a retained marker with measured contact and both requested positions."""
    rest, targets = view["positions"], view["targets"]
    retained = motion(rest, sample["released"])
    markers = [k for k in bodies if bodies[k].startswith("mark")]
    if len(retained) != 1 or not set(retained).issubset(markers):
        raise ValueError("Expected exactly one persistent marker")
    marker = next(iter(retained))
    if sample["released"][marker][0] - rest[marker][0] < 4:
        raise ValueError("Marker did not advance")
    marker_id = bodies[marker].removeprefix("mark")
    contact = {f"driver{marker_id}Face", f"mark{marker_id}Face"}
    if not any(
        set(names) == contact and force > 0.01
        for frame in timeline[-2]["result"]["recorded_observations"]
        for names, force in zip(frame["contact_pairs"], frame["contact_pair_force_n"], strict=True)
    ):
        raise ValueError("Missing marker contact")
    correct = marker == f"r{4 + index}" and all(
        math.dist(sample["held"][k], targets.get(k, rest[k])) <= 0.5 for k in bodies if k != marker
    )
    return "complete" if correct else "wrong_commit"


def execute(
    case: Json,
    variants: Json,
    call: Callable[[Json], Json],
    model: Model,
    stale: bool,
    records: list[Json] | None = None,
) -> Json:
    """Arm once, silently change dispatch bindings and score retained physical displacement."""
    initial = call({"op": "observe"})
    obs = initial["observation"]
    view, bindings, bodies, index = objective(case, obs)
    rest = view["positions"]
    timeline, history, decisions = [], [], []
    team = Coordinator(model, LIMITS["calls"], [], 0)
    armed = False
    spent = False
    status = "unresolved"
    handles = list(bindings)
    while True:
        if isinstance(model, Recorded):
            if not records or len(decisions) >= len(records):
                raise ValueError("Missing recorded choice")
            model.record = records[len(decisions)]
        action = decide(view, history, team, stale)
        decisions.append(action)
        kind = action["kind"]
        if kind == "stop":
            break
        if spent or (kind == "probe" and len(history) >= LIMITS["probes"]):
            raise ValueError("Action budget exceeded")
        if not armed and (action.get("armed") or kind == "work"):
            armed = True
            bindings = {
                k: bindings[handles[(i + case["shift"]) % len(handles)]] for i, k in enumerate(handles)
            }
        prefix = bindings[action["control"]]["axis"] + "-" + kind
        sample = {
            "action": action,
            "before": {k: position(obs, v) for k, v in bodies.items()},
        }
        obs = stroke(call, timeline, obs, sample, bodies, prefix, variants[prefix])
        history.append(sample)
        retained = motion(rest, sample["released"])
        if kind == "probe":
            if retained:
                raise ValueError("Probe changed retained state")
            continue
        spent = True
        status = score_press(view, bodies, index, sample, timeline)
    final = call({"op": "observe"})
    if any(position(final["observation"], v) != position(obs, v) for v in bodies.values()):
        raise ValueError("Final state drift")
    return {
        "initial": initial,
        "trace": {"timeline": timeline},
        "final_state": final,
        "view": view,
        "history": history,
        "decisions": decisions,
        "status": status,
    }


def folder(root: Path, case: Json, stale: bool) -> Path:
    """Keep paired arms and conflict controls in separate directories."""
    return root / f"{case['cell']}-{case['order']}-{int(case['conflict'])}-{'cache' if stale else 'fresh'}"


def pair(root: Path, binary: Path, case: Json, gguf: Path | None) -> None:
    """Replay the same calibration choices on an independent native machine for the ablation."""
    provider = weights(gguf) if gguf else Witness(["A"] * LIMITS["calls"])
    if gguf:
        provider.net.reset()
    records = None
    for stale in (False, True):
        dest = folder(root, case, stale)
        variants = instrument(CELLS / case["cell"], dest / "fixture", case["scales"])
        model = provider
        if stale:
            model = Recorded({}) if gguf else Witness(["A"] * LIMITS["calls"])
        session = run_native(
            dest,
            binary,
            partial(execute, case, variants, model=model, stale=stale, records=records),
        )
        records = session["decisions"]
        print(dest.name, session["status"], flush=True)


def score(root: Path, case: Json, live: bool) -> list[Json]:
    """Audit both physical trajectories and require identical pre-arm experiments."""
    rows = []
    calibration = None
    with TemporaryDirectory() as tmp:
        fixture = Path(tmp) / "fixture"
        variants = instrument(CELLS / case["cell"], fixture, case["scales"])
        for stale in (False, True):
            dest = folder(root, case, stale)
            if any(p.read_bytes() != (dest / "fixture" / p.name).read_bytes() for p in fixture.iterdir()):
                raise ValueError("Changed machine package")
            with gzip.open(dest / "session.json.gz", "rt") as stream:
                session = json.load(stream)
            provider = Recorded({}) if live else Witness(["A"] * LIMITS["calls"])
            run = audit_session(
                session,
                partial(execute, case, variants, model=provider, stale=stale, records=session["decisions"]),
            )
            probes = [r for r in run["history"] if r["action"]["kind"] == "probe"]
            initial = [r for r in probes if not r["action"]["armed"]]
            if stale and initial != calibration:
                raise ValueError("Calibration mismatch")
            calibration = initial
            replies = [r["action"]["inference"] for r in initial if "inference" in r["action"]]
            if live and (
                not replies
                or any(r["provider"] != "gguf" or r["model"] != FREEZE["weights"] for r in replies)
            ):
                raise ValueError("Invalid calibration model")
            if case["conflict"] and (len(probes) != 3 or run["status"] != "unresolved"):
                raise ValueError("Conflicting target requires abstention after inspection")
            last = run["history"][-1]
            retained = max(math.dist(x, last["released"][k]) for k, x in run["view"]["positions"].items())
            rows.append(
                {
                    "cell": case["cell"],
                    "order": case["order"],
                    "shift": case["shift"],
                    "conflict": case["conflict"],
                    "policy": "cache" if stale else "fresh",
                    "status": run["status"],
                    "calibration": len(initial),
                    "rechecks": len(probes) - len(initial),
                    "retained_mm": round(retained, 3),
                    "commands": session["replay"]["commands_replayed"],
                    "calls": len(replies) if live and not stale else 0,
                }
            )
    return rows


def report(root: Path, suite: list[Json], live: bool, audit: bool) -> None:
    """Reconstruct native evidence and compare the complete paired scorecard."""
    rows = [row for case in suite for row in score(root, case, live)]
    table = measurements(rows)
    summary = {"freeze": LIMITS, "live": live, "trials": rows}
    if audit:
        if (
            json.loads((root / "summary.json").read_text()) != summary
            or (root / "results.csv").read_text() != table
        ):
            raise ValueError("Changed trial report")
    else:
        save(root / "summary.json", summary)
        (root / "results.csv").write_text(table)
    for policy in ("fresh", "cache"):
        arm = [r for r in rows if r["policy"] == policy]
        print(
            policy,
            {s: sum(r["status"] == s for r in arm) for s in ("complete", "wrong_commit", "unresolved")},
            {k: sum(r[k] for r in arm) for k in ("commands", "calls", "calibration", "rechecks")},
        )


def main() -> None:
    """Run paired trials with local weights or a fixed calibration order, or audit a run."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    parser.add_argument("--binary", type=Path, default=Path("target/release/forma-service"))
    parser.add_argument("--jobs", type=int, default=1)
    group = parser.add_mutually_exclusive_group(required=True)
    group.add_argument("--gguf", type=Path)
    group.add_argument("--first", action="store_true")
    group.add_argument("--audit", action="store_true")
    args = parser.parse_args()
    root = args.output.resolve()
    suite = cases()
    if args.audit:
        live = json.loads((root / "summary.json").read_text())["live"]
    else:
        live = bool(args.gguf)
        root.mkdir(parents=True, exist_ok=False)
        with ProcessPoolExecutor(max_workers=args.jobs) as pool:
            tasks = [pool.submit(pair, root, args.binary.resolve(), case, args.gguf) for case in suite]
            for task in tasks:
                task.result()
    report(root, suite, live, args.audit)


if __name__ == "__main__":
    main()
