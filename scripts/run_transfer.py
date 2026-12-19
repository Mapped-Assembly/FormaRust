"""Cold-start one frozen production policy on data-defined native workcells."""

from __future__ import annotations

import argparse
import gzip
import hashlib
import json
import math
import shutil
import subprocess
import sys
import time
import xml.etree.ElementTree as ET
from pathlib import Path
from tempfile import TemporaryDirectory

import counterfactual
from embodied_p8 import Json, digest, save
from servo_assembly import phases, run, validate, withdraw
from team_llm import Local, Recorded
from team_objectives import Coordinator
from team_production import catalog, ready, select, verify_lots

LIMIT = 8


def snapshot(source: Path, world: Path, omit: str | None) -> None:
    """Copy native inputs, optionally removing an opening body and its stock entry."""
    world.mkdir(parents=True)
    for name in ("cell.json", "cell.xml"):
        shutil.copyfile(source / name, world / name)
    if omit is None:
        return
    spec = json.loads((world / "cell.json").read_text())
    body = spec["units"].pop(omit)
    tree = ET.parse(world / "cell.xml")
    parent = tree.find("worldbody")
    node = next(b for b in parent.findall("body") if b.get("name") == body)
    parent.remove(node)
    tree.write(world / "cell.xml")
    save(world / "cell.json", spec)


def trial(binary: Path, world: Path, out: Path, seed: int, weights: Path) -> None:
    """Load the same local policy in a new process with no previous trial state."""
    model = Local(weights)
    run(binary, world, out, seed, production_model=model, call_limit=LIMIT)


def verify_travel(session: Json, minimum: Json) -> None:
    """Use independent evaluator thresholds for net body travel after tool withdrawal."""
    start, end = [session[k]["observation"]["objects"] for k in ("initial", "final_state")]
    for name, limit in minimum.items():
        mm = 1000 * math.dist(start[name]["body_origin_scene_m"], end[name]["body_origin_scene_m"])
        if not math.isfinite(mm) or mm < limit:
            raise ValueError("Insufficient net body travel")


def audit(
    out: Path,
    seed: int,
    missing: bool,
    model_hash: str,
    minimum: Json,
    *,
    outage: Json | None = None,
    lookahead: bool = False,
) -> Json:
    """Reconstruct every choice and verify measured work including negative controls."""
    report = json.loads((out / "report.json").read_text())
    with gzip.open(out / "session.json.gz", "rt") as stream:
        session = json.load(stream)
    source = (out / "world/cell.json").read_bytes()
    if (
        report["spec_sha256"] != digest(source)
        or (out / "world/cell.xml").read_bytes() != (out / "fixture/model.xml").read_bytes()
        or not report["replay"]["passed"]
        or report["replay"]["provider_calls"] != 0
        or session["production_seed"] != seed
        or session["team_call_limit"] != LIMIT
        or report["production"] != session["decisions"]
    ):
        raise ValueError("Unbound trial or missing replay")
    spec = json.loads(source)
    order, bindings = catalog(spec, seed)
    recorded = Recorded({})
    leader = Coordinator(recorded, LIMIT, [], 0)
    staged = None
    complete = False
    tokens = 0
    alternatives = 0
    motions = iter(r for r in session["trace"]["timeline"] if r["tool"] == "dispatch")
    interruption = None
    stranded = False
    for index, row in enumerate(session["decisions"], 1):
        if complete or stranded or row["request"] != order:
            raise ValueError("Wrong inventory or extra decision")
        recorded.record = row["decision"]
        decision = (
            counterfactual.plan(order, leader) if lookahead else select(order, bindings, leader, staged)
        )
        if recorded.record != decision | {"history_index": 0}:
            raise ValueError("Wrong production decision")
        stranded = decision["status"] == "stranded"
        if stranded:
            continue
        complete = decision["status"] == "complete"
        if complete:
            continue
        if "inference" in decision:
            receipt = decision["inference"]
            if receipt["provider"] != "gguf" or receipt["model"] != model_hash:
                raise ValueError("Changed model")
            tokens += receipt["prompt_tokens"] + receipt["completion_tokens"]
            alternatives += len(receipt["options"]) > 1
        route = decision["route"]
        staged = route[1] if len(route) > 1 else None
        op = bindings[route[0]]
        for mode, _, _ in phases(op):
            motion = next(motions, None)
            if not motion or motion["command"]["action"]["action_id"] != op["axis"] + "-" + mode:
                raise ValueError("Wrong physical action")
            validate(motion["result"], op, mode)
        # Preserve native lot insertion order when rebuilding the prompt aliases.
        op = next(item for item in order["operations"] if item["id"] == route[0])
        stock = {k: v for k, v in order["stock"].items() if k not in op["inputs"]} | op["outputs"]
        if stock != decision["expected"]:
            raise ValueError("Wrong predicted stock")
        order = order | {"stock": stock}
        if outage and index == outage["after"]:
            order = withdraw(order, bindings, outage["disable"])
            interruption = {
                "after": index,
                "disable": outage["disable"],
                "time_s": motion["result"]["observation"]["time_s"],
            }
    if session.get("outage") != interruption:
        raise ValueError("Outage receipt mismatch")
    if next(motions, None) or complete != session["protocol_completed"] or report["passed"] != complete:
        raise ValueError("Unexpected completion state")
    verify_lots(report if not stranded else report | {"production": report["production"][:-1]}, spec, seed)
    if complete:
        verify_travel(session, minimum)
    failure = session.get("failure")
    if lookahead and not (complete or stranded):
        raise ValueError("Missing terminal decision")
    if stranded:
        if failure != "No feasible continuation":
            raise ValueError("Invalid stop")
    elif (
        (complete and missing)
        or (not complete and not missing and not outage)
        or (
            not complete
            and (
                failure != "No ready production assignment"
                or ready(order)
                or all(order["stock"].get(k, 0) >= n for k, n in order["goal"].items())
            )
        )
    ):
        raise ValueError(f"Unexpected trial result: {failure}")
    return {
        "seed": seed,
        "missing": missing,
        "completed": complete,
        "failure": failure,
        "calls": leader.calls,
        "choices_with_alternatives": alternatives,
        "tokens": tokens,
        "commands": report["replay"]["commands_replayed"],
        "sim_seconds": session["final_state"]["observation"]["time_s"] if complete else None,
    }


def main() -> None:
    """Run all public trials in fresh processes or verify their archived receipts."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    parser.add_argument("--manifest", type=Path, default=Path("fixtures/production/trials.json"))
    parser.add_argument("--binary", type=Path, default=Path("target/release/forma-service"))
    parser.add_argument("--gguf", type=Path)
    parser.add_argument("--audit", action="store_true")
    args = parser.parse_args()
    root = args.output.resolve()
    manifest = json.loads(args.manifest.read_text())
    if args.audit:
        model_hash = json.loads((root / "summary.json").read_text())["model_sha256"]
    else:
        if not args.gguf:
            parser.error("--gguf required for live runs")
        with args.gguf.open("rb") as f:
            model_hash = hashlib.file_digest(f, "sha256").hexdigest()
        root.mkdir(parents=True, exist_ok=False)
    results = []
    for i, item in enumerate(manifest):
        for seed, missing in ((0, False), (1, False), (1, True)):
            out = root / f"{i}-{seed}-{int(missing)}"
            if args.audit:
                with TemporaryDirectory() as tmp:
                    expected = Path(tmp) / "world"
                    snapshot(
                        args.manifest.resolve().parents[1] / item["cell"],
                        expected,
                        item["omit"] if missing else None,
                    )
                    if any(
                        f.read_bytes() != (out / "world" / f.name).read_bytes() for f in expected.iterdir()
                    ):
                        raise ValueError("World differs from manifest")
            else:
                snapshot(
                    args.manifest.resolve().parents[1] / item["cell"],
                    out / "world",
                    item["omit"] if missing else None,
                )
                start = time.monotonic()
                subprocess.run(
                    [
                        sys.executable,
                        str(Path(__file__).resolve()),
                        "_trial",
                        str(args.binary.resolve()),
                        str(out),
                        str(seed),
                        str(args.gguf.resolve()),
                    ],
                    check=True,
                )
                save(out / "wall.json", time.monotonic() - start)
            row = audit(out, seed, missing, model_hash, item["minimum_mm"]) | {
                "cell": item["cell"],
                "wall_seconds": json.loads((out / "wall.json").read_text()),
            }
            results.append(row)
            print(json.dumps(row), flush=True)
    summary = {"model_sha256": model_hash, "trials": results}
    if args.audit:
        if summary != json.loads((root / "summary.json").read_text()):
            raise ValueError("Summary mismatch")
    else:
        save(root / "summary.json", summary)


if __name__ == "__main__":
    if sys.argv[1:2] == ["_trial"]:
        folder = Path(sys.argv[3])
        trial(Path(sys.argv[2]), folder / "world", folder, int(sys.argv[4]), Path(sys.argv[5]))
    else:
        main()
