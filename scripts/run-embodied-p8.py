"""Compare Goose and privileged scripted references on the same P8 fixtures."""

from __future__ import annotations

import argparse
import gzip
import json
import math
import os
import runpy
import time
from pathlib import Path

from embodied_p8 import FAMILIES, HERE, Json, digest, prepare, save, score
from p8_baseline import reference

RUN = runpy.run_path(str(HERE / "run-embodied-p5.py"))["run"]
REPLAY = runpy.run_path(str(HERE / "replay-embodied-session.py"))["replay"]


def live(args: argparse.Namespace, path: Path, spec: Json) -> Json:
    """Invoke Goose with the public fixture and role text only."""
    fixture = path / "fixture"
    command = [
        str(args.agent),
        "--session",
        str(args.binary),
        str(fixture / "machine-package.json"),
        str(fixture / "observation.json"),
        str(path / "role-0.txt"),
    ]
    if spec["team"]:
        command.extend(["--handoff", str(path / "role-1.txt")])
    env = dict(
        os.environ,
        FORMA_INFERENCE_ALLOCATION_USD=str(args.usd_per_case),
        FORMA_SESSION_JOURNAL=str(path / "journal.jsonl"),
    )
    result = RUN(command, path, "goose", seconds=300, env=env)
    save(path / "process.json", result)
    session = json.loads((path / "goose.stdout").read_text())
    if result.get("exit_code") != 0:
        session["protocol_completed"] = False
    return session


def check_negatives(session: Json, spec: Json) -> None:
    """Exercise fail-closed scoring with counterfactual evidence in memory."""
    if spec["family"] == "selection":
        swapped = dict(spec, first=spec["other"], other=spec["first"])
        if score(session, swapped)["passed"]:
            raise AssertionError("Wrong semantic target accepted")
    if spec["team"] and score(dict(session, handoff=None), spec)["passed"]:
        raise AssertionError("Missing handoff accepted")
    if score(dict(session, protocol_completed=False), spec)["passed"]:
        raise AssertionError("Incomplete session accepted")
    final = session["final_state"]["observation"]
    altered = dict(final, contact_pair_force_n=[0] * len(final["contact_pairs"]))
    if score(dict(session, final_state={"observation": altered}), spec)["passed"]:
        raise AssertionError("Unsupported part accepted")


def main() -> None:
    """Keep every predeclared case in the denominator and report paired results."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--split", choices=("development", "holdout"), required=True)
    parser.add_argument("--agent", type=Path)
    parser.add_argument("--usd-per-case", type=float)
    args = parser.parse_args()
    if (args.agent or args.usd_per_case is not None) and not (
        args.agent
        and args.agent.is_file()
        and args.usd_per_case
        and math.isfinite(args.usd_per_case)
        and args.usd_per_case > 0
        and os.environ.get("OPENAI_API_KEY")
        and os.environ.get("FORMA_REASONING_MODEL") == "gpt-5.5"
    ):
        parser.error("Live mode needs agent, positive allocation, credential and gpt-5.5")
    args.output.mkdir(parents=True, exist_ok=False)
    seeds = (8100,) if args.split == "development" else (8201, 8202)
    families = FAMILIES if args.split == "development" else (*FAMILIES, "team_stack")
    modes = ["reference", "goose"] if args.agent else ["reference"]
    rows = [
        {"seed": seed, "family": f, "mode": m, "passed": False, "status": "pending"}
        for seed in seeds
        for f in families
        for m in modes
    ]
    summary = {"split": args.split, "rows": rows, "allocation_per_case_usd": args.usd_per_case}
    save(args.output / "summary.json", summary)
    for row in rows:
        started = time.monotonic()
        path = args.output / f"{row['seed']}-{row['family']}"
        try:
            scripted = row["mode"] == "reference"
            if scripted:
                spec = prepare(path, row["seed"], row["family"])
            else:
                spec = json.loads((path / "rubric.json").read_text())
            row["configuration_sha256"] = spec["configuration_sha256"]
            fixture = path / "fixture"
            session = reference(args.binary, fixture, spec) if scripted else live(args, path, spec)
            raw = json.dumps(session, allow_nan=False).encode()
            (path / (row["mode"] + ".json.gz")).write_bytes(gzip.compress(raw, compresslevel=1, mtime=0))
            row["session_sha256"] = digest(raw)
            row["replay"] = REPLAY(args.binary, fixture, session)
            row["evaluation"] = score(session, spec)
            row["simulated_s"] = session["final_state"]["observation"]["time_s"]
            row["inference_budget"] = session["trace"].get("inference_budget")
            if scripted:
                check_negatives(session, spec)
            row.update(status="scored", passed=row["replay"]["passed"] and row["evaluation"]["passed"])
        except Exception as exc:  # noqa: BLE001 - retain all cases even on harness errors
            row.update(status="error", error=str(exc))
        row["elapsed_s"] = time.monotonic() - started
        print(path.name, row["mode"], row["passed"], row.get("error", ""), flush=True)
        save(args.output / "summary.json", summary)
    summary["results"] = {
        mode: {
            "successes": sum(r["passed"] for r in rows if r["mode"] == mode),
            "trials": len(seeds) * len(families),
        }
        for mode in modes
    }
    save(args.output / "summary.json", summary)
    if any(r["status"] == "error" or (r["mode"] == "reference" and not r["passed"]) for r in rows):
        raise SystemExit(1)


if __name__ == "__main__":
    main()
