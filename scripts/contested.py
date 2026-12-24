"""Run a bounded two-team trial with a physically displaced passive load."""

from __future__ import annotations

import argparse
import gzip
import json
import math
import os
import time
import urllib.request
import xml.etree.ElementTree as ET
from pathlib import Path

from embodied_p8 import Json, save
from servo_assembly import run


def world(root: Path, folder: Path, protect: bool) -> Json:
    """Compose a challenger from a declarative overlay on a shared workcell."""
    cfg = json.loads((root / "match.json").read_text())
    spec = json.loads((root / "cell.json").read_text())
    model = ET.parse(root / "cell.xml")
    bodies = model.find("worldbody")
    motors = model.find("actuator")
    assert bodies is not None and motors is not None
    bodies.remove(next(b for b in bodies if b.get("name") == cfg["remove"]))
    bodies.extend(ET.parse(root / "match.xml").getroot())
    spec["axes"].update(cfg["axes"])
    spec["minimum"].update(cfg["minimum"])
    spec["traffic"] = cfg["traffic"] | {"protect": protect}
    for name in cfg["axes"]:
        for motor in list(motors):
            if motor.get("name") == name:
                motors.remove(motor)
        ET.SubElement(
            motors, "position", name=name, joint=name, **{k: str(v) for k, v in cfg["servo"].items()}
        )
    folder.mkdir(parents=True)
    model.write(folder / "cell.xml")
    save(folder / "cell.json", spec)
    return cfg


def winner(completed: bool, replayed: bool, elapsed: float, deadline: float) -> str:
    """Score verified completion time only. Invalid episodes never award a win."""
    if not completed or not replayed or not 0 < elapsed < math.inf or not 0 < deadline < math.inf:
        return "invalid"
    return "blue" if elapsed <= deadline else "red"


def score(output: Path, cfg: Json) -> Json:
    """Check force transfer and displacement separately from the planner and clock."""
    result = json.loads((output / "report.json").read_text())
    with gzip.open(output / "session.json.gz", "rt") as stream:
        session = json.load(stream)
    gate = cfg["traffic"]
    driver, load = gate["driver"], gate["body"]
    start = session["initial"]["observation"]
    first = start["objects"][load]["body_origin_scene_m"][0]
    force = displacement = travel = 0.0
    first_hit = None
    recovered = None
    valid = True
    for step in session["trace"]["timeline"]:
        for sample in step["result"].get("recorded_observations", []):
            for pair, value in zip(sample["contact_pairs"], sample["contact_pair_force_n"], strict=True):
                if set(pair) == set(gate["contact"]) and value > 0.01:
                    if first_hit is None:
                        first_hit = sample["time_s"]
                    force = max(force, value)
                if set(pair) & set(cfg["opponent_geoms"]) and set(pair) & set(cfg["blue_geoms"]):
                    valid = False
            objects = sample["objects"]
            travel = max(
                travel,
                1000
                * (
                    objects[driver]["body_origin_scene_m"][0]
                    - start["objects"][driver]["body_origin_scene_m"][0]
                ),
            )
            dx = 1000 * (objects[load]["body_origin_scene_m"][0] - first)
            if dx > 1 and first_hit is None:
                valid = False
            displacement = max(displacement, dx)
            if (
                first_hit is not None
                and recovered is None
                and all(
                    abs(objects[o]["body_origin_scene_m"][2] * 1000 + y) <= 1
                    for o, y in cfg["recovery_docks_mm"].items()
                )
            ):
                recovered = sample["time_s"] - first_hit
    attempted = any(move["targets"][gate["axis"]] > 0 for move in session["travel"])
    if attempted:
        valid &= (
            force > 0 and min(displacement, travel) >= gate["min_displacement_mm"] and recovered is not None
        )
    elapsed = session.get("final_state", {}).get("observation", {}).get("time_s", 0)
    return {
        "winner": winner(
            valid and result["passed"] and session["protocol_completed"],
            result["replay"]["passed"],
            elapsed,
            cfg["deadline_s"],
        ),
        "deadline_s": cfg["deadline_s"],
        "elapsed_s": elapsed,
        "peak_push_n": force,
        "load_motion_mm": displacement,
        "opponent_motion_mm": travel,
        "contact_to_dock_s": recovered,
        "replay": result["replay"],
        "failure": result["failure"],
    }


def choose(model: str, team: str, choices: list[str], state: Json) -> Json:
    """Request one bounded tactical decision using only anonymous public geometry."""
    goal = (
        "Finish before the deadline. Choose current obstacle poses or reserve the possible push sweep."
        if team == "blue"
        else "Delay completion by obstructing a traffic lane. Choose whether to push the loose load in positive X."
    )
    payload = {
        "model": model,
        "temperature": 0,
        "max_tokens": 32,
        "messages": [
            {"role": "system", "content": goal + " Return only a zero-based choice index."},
            {"role": "user", "content": json.dumps({"choices": choices, "state_mm": state}, allow_nan=False)},
        ],
    }
    req = urllib.request.Request(
        "https://api.fireworks.ai/inference/v1/chat/completions",
        data=json.dumps(payload).encode(),
        headers={
            "Authorization": "Bearer " + os.environ["FIREWORKS_API_KEY"],
            "Content-Type": "application/json",
        },
    )
    with urllib.request.urlopen(req, timeout=30) as response:
        reply = json.load(response)
    value = reply["choices"][0]["message"]["content"].strip()
    if value not in {str(i) for i in range(len(choices))}:
        raise ValueError("Invalid model decision")
    usage = reply["usage"]
    return {
        "team": team,
        "model": model,
        "choice": choices[int(value)],
        "prompt_tokens": usage["prompt_tokens"],
        "completion_tokens": usage["completion_tokens"],
    }


def match(
    binary: Path,
    root: Path,
    output: Path,
    protect: bool = False,
    control: Path | None = None,
    model: str | None = None,
    prices: tuple[float, float] | None = None,
) -> Json:
    """Run one cold episode, with local policies or one optional model decision per team."""
    folder = output / "world"
    cfg = world(root, folder, protect)
    started = time.monotonic()
    calls = []
    if model:
        if control or protect:
            raise ValueError("Model and manual tactics are mutually exclusive")
        from planar_travel import compile_routes

        spec = json.loads((folder / "cell.json").read_text())
        compile_routes(ET.parse(folder / "cell.xml"), spec)
        state = {
            "seconds": cfg["deadline_s"],
            "load_xy": spec["traffic"]["origin_mm"],
            "load_half": spec["traffic"]["half_mm"],
            "push_limit": max(cfg["traffic"]["commands"].values()),
            "corridors": [
                {
                    "start": t["path"][0],
                    "goal": t["path"][-1],
                    "blocked_centers": t["blocked"],
                    "half": t["half_mm"],
                }
                for op in spec["capabilities"]
                if (t := op.get("carrier"))
            ],
        }
        calls.append(choose(model, "blue", ["current", "reserve"], state))
        calls.append(choose(model, "red", list(cfg["traffic"]["commands"]), state))
        spec = json.loads((folder / "cell.json").read_text())
        spec["traffic"]["protect"] = calls[0]["choice"] == "reserve"
        save(folder / "cell.json", spec)
        control = output / "choice.txt"
        control.write_text(calls[1]["choice"])
    run(binary.resolve(), folder, output, control=control)
    summary = score(output, cfg)
    cost = 0.0 if not model else None
    if model and prices:
        cost = sum(c["prompt_tokens"] * prices[0] + c["completion_tokens"] * prices[1] for c in calls) / 1e6
    summary.update(
        wall_s=time.monotonic() - started,
        decisions=calls,
        inference_usd=cost,
        policy="model" if model else "operator" if control else "local",
    )
    save(output / "match.json", summary)
    return summary


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("root", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--protect", action="store_true")
    parser.add_argument("--control", type=Path)
    parser.add_argument("--fireworks-model", help="Opt into two paid high-level calls")
    parser.add_argument("--usd-per-million", nargs=2, type=float, metavar=("INPUT", "OUTPUT"))
    args = parser.parse_args()
    if args.fireworks_model and not os.getenv("FIREWORKS_API_KEY"):
        parser.error("Set FIREWORKS_API_KEY for model play")
    report = match(
        args.binary,
        args.root,
        args.output,
        args.protect,
        args.control,
        args.fireworks_model,
        args.usd_per_million,
    )
    print(json.dumps(report))
    if report["winner"] == "invalid":
        raise SystemExit(1)
