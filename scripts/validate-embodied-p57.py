"""Run the pinned P5.6 agent goals through real Goose handlers without a provider."""

from __future__ import annotations

import argparse
import gzip
import hashlib
import json
import math
import os
from pathlib import Path
import runpy
import subprocess
import sys
from typing import Any

Json = dict[str, Any]
ROOT = Path(__file__).resolve().parents[1]
ARCHIVE = ROOT / "evidence" / "embodied-p5.6"


def save(path: Path, value: Any) -> None:
    """Save a reproducible inspection file in the new run directory."""
    path.write_text(json.dumps(value, indent=2, allow_nan=False) + "\n", encoding="utf-8")


def extract(output: Path) -> list[Json]:
    """Extract measured agent requests, never goals or actions from reference solutions."""
    index = json.loads((ARCHIVE / "recording-archive.json").read_text())
    cases: list[Json] = []
    queries: list[list[Json]] = []
    for arm in ("A", "B"):
        for seed in range(5101, 5113):
            key = f"live-{arm}/{seed}/session.stdout.gz"
            raw = gzip.decompress((ARCHIVE / key).read_bytes())
            if hashlib.sha256(raw).hexdigest() != index[key]["uncompressed_sha256"]:
                raise ValueError(f"Recording changed: {key}")
            entries: list[Json] = []
            prefix: list[Json] = []
            for i, entry in enumerate(json.loads(raw)["trace"]["timeline"]):
                cmd = entry.get("command") or {}
                result = entry.get("result") or {}
                if isinstance(result, dict):
                    # Samples were already withheld from model responses in P5.6.
                    result.pop("recorded_observations", None)
                entries.append(dict(tool=entry["tool"], command=cmd, result=result))
                if cmd.get("op") in {"dispatch", "set_gripper", "wait", "move_end_effector"}:
                    prefix.append(cmd)
                if cmd.get("op") != "plan_trajectory":
                    continue
                goal = dict(cmd["goal"])
                revision = goal.pop("expected_revision")
                goal.pop("epoch")
                if (revision == 0) != (not prefix):
                    raise ValueError("Invalid recorded state prefix")
                if any(c["op"] != "move_end_effector" for c in prefix):
                    raise ValueError("Unexpected prefix operation")
                route = result["candidates"][result["selected_index"]]
                pairs = [p["geometry_pair"] for leg in route["legs"] for p in leg["contacts"]]
                cases.append(dict(id=f"{arm}-{seed}-{i}", input=goal, revision=revision,
                                  prefix=prefix.copy(), original_status=result["status"],
                                  original_contacts=pairs,
                                  fixture=str(output / "prepared" / arm / str(seed) / "fixture")))
            queries.append(entries)
    if len(cases) != 27 or sum(c["revision"] == 0 for c in cases) != 26:
        raise ValueError("Expected 26 startup plans and one mid-session plan")
    save(output / "cases.json", cases)
    save(output / "queries.json", queries)
    return cases


def check(binary: Path, output: Path, case: Json) -> Json:
    """Require ordinary authorized dispatch, a fresh observation and exact trace replay."""
    session = json.loads((output / "traces" / (case["id"] + ".json")).read_text())
    trace = session["trace"]
    timeline = trace["timeline"]
    plans = [e for e in timeline if e["tool"] == "plan_trajectory"]
    actions = [e for e in timeline if e["tool"] == "execute_planned_step"]
    assert len(plans) == 1 and trace["inference_requests"] == 0
    plan = plans[0]["result"]
    assert len(actions) == int(plan["status"] == "plan_found")
    assert timeline[-1]["tool"] == "observe"
    # These are the two frozen P5.6 proposals with jaw contacts beyond
    # the three initial support pairs. The planner never sees these labels.
    jaw_contact = case["id"] in {"A-5107-30", "A-5109-20"}
    assert plan["status"] == ("contact_review_required" if jaw_contact else "plan_found")
    final = timeline[-1]["result"]["observation"]
    error_mm = None
    if case["revision"] == 0:
        init = timeline[0]["result"]
        assert timeline[0]["command"]["op"] == "settle" and init["status"] == "settled"
        assert init["recorded_observations"] and init["steady_s"] >= 0.1
        assert init["runtime_revision"] == plan["runtime_revision"]
        assert init["support_candidates"]
        supports = {tuple(pair) for pair in init["support_candidates"]}
        additional = {tuple(pair) for pair in case["original_contacts"]} - supports
        assert bool(additional) == jaw_contact
        if jaw_contact:
            direct = plan["candidates"][0]["legs"][0]
            assert additional.intersection(tuple(p["geometry_pair"]) for p in direct["contacts"])
    if actions:
        action = actions[0]
        assert action["command"]["op"] == "dispatch"
        assert action["result"]["receipt"]["status"] == "completed"
        assert action["command"]["action"] == dict(
            plan["next_action"], request_id=action["command"]["action"]["request_id"])
        assert final["identity"]["runtime_revision"] > plan["runtime_revision"]
        selected = plan["candidates"][plan["selected_index"]]
        assert all(leg["status"] == "completed_without_observed_contact_changes"
                   and not leg["predicted_grasp_loss"] for leg in selected["legs"])
        position = case["input"].get("position_scene_m")
        if position is not None and len(selected["legs"]) == 1:
            error_mm = 1000 * math.dist(final["tcp_scene_m"], position)
    else:
        assert plan.get("next_action") is None
        assert final["identity"]["runtime_revision"] == plan["runtime_revision"]
    replay = runpy.run_path(str(ROOT / "scripts/replay-embodied-session.py"))["replay"]
    comparison = replay(binary, Path(case["fixture"]), session)
    assert comparison["passed"], (case["id"], comparison)
    return dict(id=case["id"], before=case["original_status"], after=plan["status"],
                original_contacts=case["original_contacts"], startup=case["revision"] == 0,
                dispatched=bool(actions), direct_endpoint_error_mm=error_mm, replay=comparison)


def main() -> None:
    """Run the paired check in isolation from any live inference configuration."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    out = args.output.resolve()
    out.mkdir(parents=True, exist_ok=False)
    (out / "traces").mkdir()
    binary = args.binary.resolve(strict=True)
    cases = extract(out)
    subprocess.run([sys.executable, str(ROOT / "scripts/prepare-embodied-p56.py"),
                    str(out / "prepared")], check=True)
    env = {k: v for k, v in os.environ.items()
           if k != "OPENAI_API_KEY" and not k.startswith("FORMA_")}
    env.update(FORMA_P57_ROOT=str(out), FORMA_TEST_BINARY=str(binary))
    subprocess.run(["cargo", "test", "--locked", "--manifest-path",
                    str(ROOT / "spikes/goose/Cargo.toml"), "--bin", "live_reasoning",
                    "recorded_goals_through_goose", "--", "--ignored", "--nocapture"],
                   cwd=ROOT, env=env, check=True)
    results = [check(binary, out, case) for case in cases]
    errors = [r["direct_endpoint_error_mm"] for r in results
              if r["direct_endpoint_error_mm"] is not None]
    summary = dict(startup_plans=sum(r["startup"] for r in results),
                   direct_cartesian_steps=len(errors), target_errors_over_2mm=sum(x > 2 for x in errors),
                   maximum_endpoint_error_mm=max(errors, default=None),
                   startup_steps=sum(r["startup"] and r["dispatched"] for r in results),
                   mid_session_steps=sum(not r["startup"] and r["dispatched"] for r in results),
                   replayed=len(results), provider_calls=0,
                   context=json.loads((out / "context.json").read_text()))
    save(out / "summary.json", dict(summary, cases=results))
    print("P5.7 results", json.dumps(summary), flush=True)
    assert summary["startup_steps"] == 24 and summary["mid_session_steps"] == 1


if __name__ == "__main__":
    main()
