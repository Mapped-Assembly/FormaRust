"""Evaluate change detection from physical job results with no disruption signal."""

from __future__ import annotations

import argparse
import gzip
import json
from collections.abc import Callable
from concurrent.futures import ProcessPoolExecutor
from functools import partial
from pathlib import Path
from tempfile import TemporaryDirectory

from change_policy import MODES, calibrate, select, update
from commit_machine import instrument
from commit_policy import motion
from embodied_p8 import Json, digest, save
from probe_memory import propose
from risk_policy import RiskPolicy
from run_commitment import cases, objective, score_press
from run_exploration import (
    CELLS,
    FREEZE,
    ROOT,
    audit_session,
    measurements,
    position,
    run_native,
    stroke,
    weights,
)
from run_heldout import Witness
from team_llm import Model, Recorded
from team_objectives import Coordinator

HOME = ROOT / "fixtures/change"


def suite() -> Json:
    """Verify the new schedule and policy along with all inherited physical inputs."""
    allowed = {case["cell"] for case in cases()}
    freeze = json.loads((HOME / "freeze.json").read_text())
    for file, expected in freeze["files"].items():
        if digest((ROOT / file).read_bytes()) != expected:
            raise ValueError(f"Changed input {file}")
    data = json.loads((HOME / "suite.json").read_text())
    if {layout["cell"] for layout in data["layouts"]} != allowed:
        raise ValueError("Cell mismatch")
    return data


def execute(
    call: Callable[[Json], Json],
    *,
    layout: Json,
    stream: Json,
    mode: str,
    variants: Json,
    provider: Model,
    records: list[Json] | None,
    prices: Json | None = None,
    skills: Json | None = None,
) -> Json:
    """Present one job at a time, changing only the private dispatch table between jobs."""
    policy = RiskPolicy(prices) if prices is not None else None
    initial = call({"op": "observe"})
    obs = initial["observation"]
    view, bindings, bodies, _ = objective(layout | {"goal": stream["jobs"][0], "conflict": False}, obs)
    start = view["positions"]
    keys = list(bindings)
    memory = {"controls": keys, "effects": {}, "clock": 0, "surprise": False}
    team = Coordinator(provider, 2, [], 0)
    history, timeline, outcomes = [], [], []

    def apply(action: Json) -> Json:
        """Execute a bounded stroke and expose only measured poses to the policy."""
        nonlocal obs
        kind = "work" if action["kind"] == "work" else "probe"
        prefix = bindings[action["control"]]["axis"] + "-" + kind
        sample = {"action": action, "before": {k: position(obs, v) for k, v in bodies.items()}}
        before = obs["time_s"]
        obs = stroke(call, timeline, obs, sample, bodies, prefix, variants[prefix])
        history.append(sample)
        if kind == "probe":
            if motion(start, sample["released"]):
                raise ValueError("Probe left a physical mark")
            sample["mismatch"] = update(memory, sample, "adaptive" if policy else mode)
        if policy:
            policy.observe(
                action["control"], action["kind"], sample.get("mismatch", False), obs["time_s"] - before
            )
        return sample

    primary = next(iter(view["targets"]))
    prompt = {
        "positions": start,
        "controls": view["controls"],
        "goal": {"object": primary, "at": view["targets"][primary]},
    }
    tested = []
    for i in range(len(keys)):
        if isinstance(provider, Recorded):
            if not records or i >= len(records):
                raise ValueError("Missing calibration")
            provider.record = records[i]["action"]
        action = (
            calibrate(prompt, tested, team) | {"kind": "calibrate"}
            if skills is None
            else propose(prompt, tested, team, skills)
        )
        tested.append(action["control"])
        sample = apply(action)
        if skills is not None:
            sample["confirmed"] = motion(start, sample["held"]) == motion(start, start | view["targets"])
            if sample["confirmed"]:
                break
    for j, (goal, rotation) in enumerate(zip(stream["jobs"], stream["rotate"], strict=True)):
        bindings = {k: bindings[keys[(i + rotation) % len(keys)]] for i, k in enumerate(keys)}
        target, _, _, index = objective(layout | {"goal": goal, "conflict": False}, initial["observation"])
        need = motion(start, start | target["targets"])
        last = j == len(stream["jobs"]) - 1
        tested = []
        while True:
            action = (
                policy.decide(memory, need, last, tested)
                if policy
                else select(memory, need, last, tested, mode)
            )
            if action["kind"] == "stop":
                outcomes.append("unresolved")
                break
            if action["kind"] == "probe":
                if action["control"] in tested:
                    raise ValueError("Repeated check")
                tested.append(action["control"])
            sample = apply(action)
            sample["job"] = j
            if action["kind"] == "probe":
                continue
            if last:
                outcomes.append(score_press(target, bodies, index, sample, timeline))
            else:
                outcomes.append("hit" if motion(start, sample["held"]) == need else "miss")
            break
    final = call({"op": "observe"})
    if any(position(final["observation"], v) != position(obs, v) for v in bodies.values()):
        raise ValueError("Final pose drift")
    return {
        "initial": initial,
        "trace": {"timeline": timeline},
        "history": history,
        "outcomes": outcomes,
        "final_state": final,
    }


def folder(root: Path, layout: Json, stream: Json, mode: str) -> Path:
    """Identify a single cold run."""
    return root / f"{layout['cell']}-{stream['name']}-{mode}"


def trial(
    root: Path,
    binary: Path,
    layout: Json,
    stream: Json,
    mode: str,
    gguf: Path | None,
    records: list[Json] | None = None,
    prices: Json | None = None,
    skills: Json | None = None,
) -> list[Json]:
    """Use real calibration replies once per layout and replay them in matched runs."""
    dest = folder(root, layout, stream, mode)
    variants = instrument(CELLS / layout["cell"], dest / "fixture", layout["scales"])
    if gguf is None and (records is None or prices is None):
        provider = Witness(["A", "A"])
    elif records is not None:
        provider = Recorded({})
    else:
        provider = weights(gguf)
        provider.net.reset()
    session = run_native(
        dest,
        binary,
        partial(
            execute,
            layout=layout,
            stream=stream,
            mode=mode,
            variants=variants,
            provider=provider,
            records=records,
            prices=prices,
            skills=skills,
        ),
    )
    print(dest.name, session["outcomes"], flush=True)
    return session["history"][:3]


def batch(root: Path, binary: Path, data: Json, gguf: Path | None, jobs: int) -> None:
    """Collect the common starting evidence before branching into separate simulations."""
    root.mkdir(parents=True, exist_ok=False)
    with ProcessPoolExecutor(max_workers=jobs) as pool:
        first = data["streams"][0]
        seeds = [
            pool.submit(trial, root, binary, layout, first, MODES[0], gguf) for layout in data["layouts"]
        ]
        tasks = []
        for layout, seed in zip(data["layouts"], seeds, strict=True):
            records = seed.result()
            for stream in data["streams"]:
                for mode in MODES:
                    if stream != first or mode != MODES[0]:
                        tasks.append(pool.submit(trial, root, binary, layout, stream, mode, gguf, records))
        for task in tasks:
            task.result()


def inspect_run(
    dest: Path,
    layout: Json,
    stream: Json,
    mode: str,
    live: bool,
    prices: Json | None = None,
    skills: Json | None = None,
) -> Json:
    """Reconstruct the policy and physical score from native receipts, without inference."""
    with TemporaryDirectory() as tmp:
        path = Path(tmp) / "fixture"
        variants = instrument(CELLS / layout["cell"], path, layout["scales"])
        if any(p.read_bytes() != (dest / "fixture" / p.name).read_bytes() for p in path.iterdir()):
            raise ValueError("Changed physical fixture")
    with gzip.open(dest / "session.json.gz", "rt") as src:
        session = json.load(src)
    provider = Recorded({}) if live else Witness(["A", "A"])
    run = audit_session(
        session,
        partial(
            execute,
            layout=layout,
            stream=stream,
            mode=mode,
            variants=variants,
            provider=provider,
            records=session["history"],
            prices=prices,
            skills=skills,
        ),
    )
    if live:
        replies = [s["action"]["inference"] for s in run["history"] if "inference" in s["action"]]
        if (
            (skills is None and len(replies) != 2)
            or len(replies) > 2
            or any(r["provider"] != "gguf" or r["model"] != FREEZE["weights"] for r in replies)
        ):
            raise ValueError("Invalid calibration receipts")
    return run | {"commands": session["replay"]["commands_replayed"]}


def measure(run: Json, layout: Json, stream: Json, mode: str) -> Json:
    """Keep missed low-force jobs separate from wrong one-shot decisions and inspection cost."""
    events = [r for r in run["history"] if "job" in r]
    checks = [r for r in events if r["action"]["kind"] == "probe"]
    surprises = [r["job"] + 1 for r in events if r.get("mismatch")]
    results = run["outcomes"]
    return {
        "cell": layout["cell"],
        "stream": stream["name"],
        "policy": mode,
        "pulse_hits": results[:-1].count("hit"),
        "pulses": len(results) - 1,
        "final": results[-1],
        "perfect": all(r == "hit" for r in results[:-1]) and results[-1] == "complete",
        "probes": len(checks),
        "reasons": " ".join(r["action"]["reason"] for r in checks),
        "mismatch_jobs": " ".join(map(str, surprises)),
        "commands": run["commands"],
    }


def report(root: Path, data: Json, live: bool, audit: bool) -> None:
    """Verify matched calibrations and compare paired histories before last-job changes."""
    rows = []
    for layout in data["layouts"]:
        calibration = None
        prefixes = {}
        for stream in data["streams"]:
            for mode in MODES:
                run = inspect_run(folder(root, layout, stream, mode), layout, stream, mode, live)
                history = run["history"]
                if calibration is None:
                    calibration = history[:3]
                if history[:3] != calibration:
                    raise ValueError("Unmatched calibration")
                # Identical public histories must give identical first decisions, even across a hidden change.
                key = (mode, tuple(stream["jobs"]), tuple(stream["rotate"][:-1]))
                end = next(
                    (i for i, s in enumerate(history) if s.get("job") == len(stream["jobs"]) - 1),
                    len(history),
                )
                prefix = (history[:end], history[end]["action"] if end < len(history) else None)
                if prefixes.setdefault(key, prefix) != prefix:
                    raise ValueError("Pre-change decisions differ")
                rows.append(measure(run, layout, stream, mode))
    table = measurements(rows)
    summary = {"freeze": json.loads((HOME / "freeze.json").read_text()), "live": live, "trials": rows}
    if audit:
        if (
            json.loads((root / "summary.json").read_text()) != summary
            or (root / "results.csv").read_text() != table
        ):
            raise ValueError("Changed measurements")
    else:
        save(root / "summary.json", summary)
        (root / "results.csv").write_text(table)
    for mode in MODES:
        arm = [r for r in rows if r["policy"] == mode]
        print(
            mode,
            "final",
            sum(r["final"] == "complete" for r in arm),
            "/",
            len(arm),
            {k: sum(r[k] for r in arm) for k in ("pulse_hits", "pulses", "perfect", "probes", "commands")},
        )


def main() -> None:
    """Collect matched native runs with local weights or fixed calibration, or audit them."""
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
    data = suite()
    if args.audit:
        live = json.loads((root / "summary.json").read_text())["live"]
    else:
        live = bool(args.gguf)
        batch(root, args.binary.resolve(), data, args.gguf, args.jobs)
    report(root, data, live, args.audit)


if __name__ == "__main__":
    main()
