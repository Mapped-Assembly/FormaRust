"""Sensor-driven carrier moves and conservative reservations for independent work areas."""

from __future__ import annotations

import itertools
import math
import sys
from collections.abc import Callable
from pathlib import Path
from typing import TYPE_CHECKING

from embodied_p8 import Json
from planar_travel import NoRoute, Point, check_clearance, clear, route

if TYPE_CHECKING:
    from continuous_exchange import Contest


def position(obs: Json, body: str) -> Point:
    """Read a measured body origin in model XY millimeters."""
    x, _, z = obs["objects"][body]["body_origin_scene_m"]
    if not math.isfinite(x) or not math.isfinite(z):
        raise ValueError("Invalid carrier measurement")
    return x * 1000, -z * 1000


def separated(a: Json, b: Json) -> bool:
    """Reserve full work regions including tool envelopes and tracking margin."""

    def envelope(t: Json) -> tuple[float, float, float, float]:
        """Inflate center bounds by the tool footprint and clearance."""
        x, y, u, v = t["bounds_mm"]
        w, h = t["half_mm"]
        r = t["clearance_mm"]
        return x - w - r, y - h - r, u + w + r, v + h + r

    x, y, u, v = envelope(a)
    return clear((x, y), (u, v), [envelope(b)])


def companion(order: Json, ids: list[str], bindings: Json) -> bool:
    """Allow a second approach only for an independently ready, disjoint operation."""
    if len(ids) < 2:
        return False
    a, b = (bindings[k] for k in ids[:2])
    if any("axes" not in op.get("carrier", {}) for op in (a, b)) or a["machine"] == b["machine"]:
        return False
    first, second = [next(o for o in order["operations"] if o["id"] == k) for k in ids[:2]]
    if any(order["stock"].get(k, 0) < v for k, v in (second["inputs"] | second["tools"]).items()):
        return False
    if set(a["carrier"]["axes"]) & set(b["carrier"]["axes"]):
        return False
    if (
        first["inputs"].keys() & (second["inputs"].keys() | second["tools"].keys())
        or first["tools"].keys() & second["inputs"].keys()
    ):
        return False
    return separated(a["carrier"], b["carrier"])


def transit_action(spec: Json) -> Json:
    """Expose only declared planar drives and one bounded environment actuator."""
    axes = {axis for op in spec["capabilities"] for axis in op.get("carrier", {}).get("axes", [])}
    axes.add(spec["traffic"]["axis"])
    if "lateral" in spec["traffic"]:
        axes.add(spec["traffic"]["lateral"])
    limits = {
        k: {"minimum": spec.get("minimum", {}).get(k, 0), "maximum": spec["axes"][k][0]} for k in sorted(axes)
    }
    return {
        "action_id": "transit",
        "handler": "move",
        "parameters": limits,
        "parameter_axes": {k: k for k in limits},
        "targets": {},
        "rates": {},
        "tool_parameters": [],
        "completion": {
            "source": "simulated",
            "positions": True,
            "tolerance": 0.8,
            "conditions": [],
            "dwell_s": 0.5,
            "timeout_s": 8,
        },
    }


def relative_clear(t: Json, p: Point, q: Point, gate: Json, before: Point, after: Point) -> bool:
    """Require disjoint swept footprints even if the two drives finish at different times."""
    x, y = [a + b for a, b in zip(t["half_mm"], gate["half_mm"], strict=True)]
    return clear(
        p,
        q,
        [
            (
                min(before[0], after[0]) - x,
                min(before[1], after[1]) - y,
                max(before[0], after[0]) + x,
                max(before[1], after[1]) + y,
            )
        ],
    )


def command_for_leg(gate: Json, control: Path | None, previous: float, now: float) -> str:
    """Read an operator command at a leg boundary without exposing raw servo targets."""
    options = gate["commands"]
    if control is None:
        command = gate["default"]
    elif control == Path("-"):
        current = next((k for k, v in options.items() if v == previous), gate["default"])
        print(f"{now:.2f}s  {' / '.join(options)}  [Enter keeps {current}]", file=sys.stderr, flush=True)
        line = sys.stdin.readline()
        if not line:
            raise ValueError("Operator stream closed")
        command = line.strip() or current
    else:
        try:
            command = control.read_text().strip()
        except OSError as error:
            raise ValueError("Operator command unavailable") from error
    if command not in options:
        raise ValueError("Unknown barrier command")
    return command


def occupied(
    t: Json, gate: Json, load: Point, driver: Point | None, shift: float
) -> list[tuple[float, float, float, float]]:
    """Conservatively include the possible swept range of a single positive-X push."""
    items = [(load, gate["half_mm"])]
    if driver is not None:
        items.append((driver, gate["half_driver_mm"]))
    pad = t["clearance_mm"]
    boxes = [(a - pad, b - pad, c + pad, d + pad) for a, b, c, d in t["blocked"]]
    for (x, y), half in items:
        w, h = [a + b + t["clearance_mm"] for a, b in zip(t["half_mm"], half, strict=True)]
        boxes.append((x - w, y - h, x + w + shift, y + h))
    return boxes


def red_choice(carriers: list[Json], gate: Json, obs: Json, previous: float) -> str:
    """Maximize shortest-path distance from observed positions to public docks without seeing blue plans."""

    def cost(shift: float) -> float:
        """Estimate extra travel if the load advances with the bumper."""
        total = 0.0
        for t in carriers:
            current = tuple(round(x, 1) for x in position(obs, t["body"]))
            boxes = occupied(t, gate, position(obs, gate["body"]), position(obs, gate["driver"]), shift)
            try:
                path = route(current, tuple(t["goal_mm"]), t["reachable"], boxes)
            except ValueError:
                return -math.inf
            total += sum(math.dist(a, b) for a, b in itertools.pairwise(path))
        return total

    return max(
        (k for k, v in gate["commands"].items() if v >= previous),
        key=lambda k: (cost(gate["commands"][k] - previous), -gate["commands"][k]),
    )


def navigate(
    spec: Json,
    ops: list[Json],
    mode: str,
    obs: Json,
    log: list[Json],
    dispatch: Callable[[str, Json], Json],
    validate: Callable[[Json, Json, str], None],
    control: Path | None,
    contest: Contest | None = None,
) -> Json:
    """Execute one leg at a time, replanning from measured obstacle poses before each dispatch."""
    gate = spec["traffic"]
    carriers = [op["carrier"] for op in ops]
    targets = {k: 0.0 for k in transit_action(spec)["parameters"]}
    if log:
        targets.update(log[-1]["targets"])
    for t in carriers:
        for key, value, home in zip(t["axes"], position(obs, t["body"]), t["path"][0], strict=True):
            if abs(value - home - targets[key]) > 1:
                raise ValueError("Unconfirmed carrier start")
    pending = None
    if contest:
        contest.begin(obs)
    for _ in range(32):
        before = position(obs, gate["body"])
        plans = {}
        for t in carriers:
            name = t["body"]
            home = t["path"][0]
            current = tuple(x + targets[k] for x, k in zip(home, t["axes"], strict=True))
            goal = t["path"][-1] if mode == "approach" else home
            driver = position(obs, gate["driver"]) if "driver" in gate else None
            reserve = max(gate["commands"].values()) - targets[gate["axis"]] if gate.get("protect") else 0
            boxes = occupied(t, gate, before, driver, reserve)
            try:
                plans[name] = route(current, goal, t["reachable"], boxes)
            except NoRoute:
                if not contest:
                    raise
                plans[name] = []
        if all(len(path) == 1 for path in plans.values()):
            return obs
        event = None
        resumed = pending is not None
        if pending is not None:
            pending["replanned"] = plans
            pending = None
        # Every recovered route gets one protected leg before another challenge.
        blocked = any(not path for path in plans.values())
        if contest and (blocked or not resumed):
            event = contest.choose(obs, plans, mode)
            if event and event["interrupt"]:
                obs, _ = contest.perform(event, obs)
                pending = event
                continue
            if blocked:
                raise NoRoute("No safe material recovery")
        previous = targets[gate["axis"]]
        if driver is not None and control is None:
            command = red_choice(carriers, gate, obs, previous)
        else:
            command = command_for_leg(gate, control, previous, obs["time_s"])
        targets[gate["axis"]] = gate["commands"][command]
        end = (gate["origin_mm"][0] + targets[gate["axis"]], gate["origin_mm"][1])
        if driver is not None:
            end = (before[0] + max(0, targets[gate["axis"]] - previous), before[1])
            driver_end = (gate["driver_origin_mm"][0] + targets[gate["axis"]], gate["driver_origin_mm"][1])
            for candidate in spec["capabilities"]:
                other = candidate.get("carrier", {})
                if "axes" in other:
                    path = plans.get(other["body"], [position(obs, other["body"])])
                    if not relative_clear(
                        other,
                        path[0],
                        path[min(1, len(path) - 1)],
                        {"half_mm": gate["half_driver_mm"]},
                        driver,
                        driver_end,
                    ):
                        raise ValueError("Conflicting carrier reservations")
        for t in carriers:
            path = plans[t["body"]]
            point = path[min(1, len(path) - 1)]
            if not relative_clear(t, path[0], point, gate, before, end):
                raise ValueError("Barrier motion conflicts with reserved leg")
            for k, v, h in zip(t["axes"], point, t["path"][0], strict=True):
                targets[k] = v - h
        # The gate may also cross a parked carrier during another operation.
        for candidate in spec["capabilities"]:
            parked = candidate.get("carrier", {})
            if "axes" in parked and parked["body"] not in plans:
                point = position(obs, parked["body"])
                for active in carriers:
                    path = plans[active["body"]]
                    if not relative_clear(active, path[0], path[min(1, len(path) - 1)], parked, point, point):
                        raise ValueError("Travel conflicts with parked carrier")
                if not relative_clear(parked, point, point, gate, before, end):
                    raise ValueError("Barrier motion conflicts with parked carrier")
        log.append(
            {
                "start_s": obs["time_s"],
                "mode": mode,
                "command": command,
                "plans": plans,
                "barrier_mm": before,
                "targets": targets.copy(),
            }
        )
        if contest and event:
            released, result = contest.perform(event, obs, targets.copy())
            assert result is not None
        else:
            result = dispatch("transit", targets.copy())
            if contest:
                contest.guard(obs, result)
            released = result["observation"]
        samples = result["recorded_observations"]
        for op, t in zip(ops, carriers, strict=True):
            path = plans[t["body"]]
            arrival = path[min(1, len(path) - 1)]
            guards = [
                [f"body:{t['body']}:{dim}_mm", v - 1, v + 1] for dim, v in zip("xy", arrival, strict=True)
            ]
            if len(path) <= 2:
                guards.extend(op[mode])
            validate(result, {"contact": op["contact"], mode: guards}, mode)
            check_clearance(t, samples, obs)
            for older, newer in itertools.pairwise([obs, *samples]):
                if not relative_clear(
                    t,
                    position(older, t["body"]),
                    position(newer, t["body"]),
                    gate,
                    position(older, gate["body"]),
                    position(newer, gate["body"]),
                ):
                    raise ValueError("Measured moving obstacle conflict")
        obs = released
    raise ValueError("Travel leg budget exhausted")
