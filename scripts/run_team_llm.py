"""Run one private material contest with live model decisions and native replay."""

from __future__ import annotations

import argparse
import gzip
import json
from pathlib import Path

from check_material_exchange import scenario, variant, verify_private
from embodied_p8 import Json, digest
from servo_assembly import run
from team_llm import Fireworks, Local
from team_plans import read_memory, save_memory
from team_production import verify_lots


def audit(output: Path) -> Json:
    """Rebuild private prompts and match grants to recorded, replayed native pushes."""
    with gzip.open(output / "session.json.gz", "rt") as f:
        session = json.load(f)
    report = json.loads((output / "report.json").read_text())
    source = (output / "world/cell.json").read_bytes()
    if digest(source) != report["spec_sha256"]:
        raise ValueError("Mismatched world")
    spec = json.loads(source)
    cfg = spec["materials"]
    if not report["replay"]["passed"] or "team_call_limit" not in session:
        raise ValueError("Missing native replay or model mode")
    if session["team_history"] != report["team_history"] or session["exchange"] != report["exchange"]:
        raise ValueError("Report and session disagree")
    for field in ("initial_memory", "final_memory"):
        if session.get(field) != report.get(field):
            raise ValueError("Memory and session disagree")
    if "producer" in cfg and (
        not session.get("objectives") or report.get("production") != session["decisions"]
    ):
        raise ValueError("Missing production decisions")
    verify_private(session, cfg, {}, spec)
    axes = {a["axes"][0] for t in cfg["teams"] for a in t["agents"]}
    expected = {
        event["time_s"]: {g["axis"]: g["stroke"] for g in event["grants"]} for event in session["exchange"]
    }
    previous = session["initial"]["observation"]
    for row in session["trace"]["timeline"]:
        if row["tool"] != "dispatch":
            continue
        action = row["command"]["action"]
        motion = {k: v for k, v in action["parameters"].items() if k in axes and v != 0}
        if motion != expected.pop(previous["time_s"], {}):
            raise ValueError("Native motion and grants disagree")
        previous = row["result"]["observation"]
    if expected:
        raise ValueError("Missing native dispatch")
    result = {}
    for t in cfg["teams"]:
        key = t["id"]
        entries = [step["teams"][key] for step in session["team_history"]]
        calls = [e for e in entries if "inference" in e]
        result[key] = {
            "calls": len(calls),
            "strategies": [e["decision"]["strategy"] for e in calls],
            "tokens": sum(
                e["inference"]["prompt_tokens"] + e["inference"]["completion_tokens"] for e in calls
            ),
        }
        if "initial_memory" in session:
            result[key].update(
                plans=[e["inference"]["label"] for e in calls],
                triggers=[e["trigger"] for e in calls],
                steps=[e["step"] for e in entries if "step" in e],
                prior=len(session["initial_memory"][key]),
            )
        if session.get("objectives"):
            queries = [e["discovery"] for e in entries if "discovery" in e]
            result[key]["calls"] += len(queries)
            result[key]["tokens"] += sum(q["prompt_tokens"] + q["completion_tokens"] for q in queries)
            result[key]["queries"] = [q["label"] for q in queries]
            result[key]["assignments"] = [
                e["waves"][0][: len(e["decision"]["choices"])] for e in entries if e["decision"]["choices"]
            ]
    if "producer" in cfg:
        verify_lots(report, spec, session["production_seed"])
        owner = result[cfg["producer"]]
        calls = [r["decision"]["inference"] for r in session["decisions"] if "inference" in r["decision"]]
        owner["production_calls"] = len(calls)
        owner["calls"] += len(calls)
        owner["tokens"] += sum(c["prompt_tokens"] + c["completion_tokens"] for c in calls)
    return result


def main() -> None:
    """Choose a provider explicitly. Never spend credits from a fixture setting."""
    parser = argparse.ArgumentParser(description=__doc__)
    modes = parser.add_subparsers(dest="command", required=True)
    check = modes.add_parser(
        "audit", help="Check saved model receipts without inference or a service process"
    )
    check.add_argument("output", type=Path)
    live = modes.add_parser("run", help="Execute a live model trial in a fresh directory")
    live.add_argument("binary", type=Path)
    live.add_argument("root", type=Path, help="Fixture with private.json, cell.json and cell.xml")
    live.add_argument("output", type=Path)
    live.add_argument("--case", required=True)
    provider = live.add_mutually_exclusive_group(required=True)
    provider.add_argument("--gguf", type=Path)
    provider.add_argument("--fireworks-model")
    live.add_argument(
        "--max-calls", type=int, default=None, choices=range(1, 33), metavar="1..32", help="Per team"
    )
    live.add_argument(
        "--memory", type=Path, help="Enable three-step plans and load/save private histories here"
    )
    live.add_argument(
        "--objectives", action="store_true", help="Assign visible capabilities to waves of work"
    )
    live.add_argument("--production", action="store_true", help="Enable opposing production objectives")
    args = parser.parse_args()
    if args.command == "audit":
        print(json.dumps(audit(args.output)))
        return
    if args.memory is not None and args.memory.resolve().is_relative_to(args.output.resolve()):
        parser.error("Keep persistent memory outside the trial output")
    test = json.loads((args.root / "private.json").read_text())
    if args.case not in test["variants"]:
        parser.error("Unknown case")
    case = scenario(test, args.case)
    if args.production:
        if not isinstance(test.get("producer"), str) or not test["producer"]:
            parser.error("Declare a producer team in private.json")
        args.objectives = True
        case["materials"] = case.get("materials", {}) | {"producer": test["producer"]}
    source = args.output / "world"
    model = Local(args.gguf) if args.gguf else Fireworks(args.fireworks_model)
    variant(args.root, source, case)
    memory = None
    if args.memory is not None:
        teams = json.loads((source / "cell.json").read_text())["materials"]["teams"]
        memory = read_memory(args.memory, {t["id"] for t in teams})
    report = run(
        args.binary.resolve(),
        source,
        args.output,
        case["seed"],
        model=model,
        call_limit=args.max_calls or (16 if args.production else 8),
        memory=memory,
        objectives=args.objectives,
    )
    print(json.dumps({k: report[k] for k in ("passed", "failure", "replay")}))
    if not report["passed"]:
        raise SystemExit(1)
    print(json.dumps(audit(args.output)))
    if args.memory is not None:
        save_memory(args.memory, report["final_memory"])


if __name__ == "__main__":
    main()
