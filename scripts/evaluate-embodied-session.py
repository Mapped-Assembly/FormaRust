"""Independently score a recorded embodied session against a host-authored goal.

No model calls, action selection, or simulated motion occur here. The goal is
kept separate from the natural-language objective and is not sent to the agent.
All lengths are scene-world meters; times are simulated seconds.
"""
from __future__ import annotations

import argparse
import json
import math
from pathlib import Path
from typing import Any

Json = dict[str, Any]


def number(value: Any) -> float:
    """Reject absent, nonnumeric or nonfinite physical evidence."""
    if isinstance(value, bool) or not isinstance(value, (float, int)) or not math.isfinite(value):
        raise ValueError("Missing or invalid numeric evidence")
    return float(value)


def vector(value: Any) -> list[float]:
    """Validate a three-dimensional position."""
    if not isinstance(value, list) or len(value) != 3:
        raise ValueError("Missing XYZ evidence")
    return [number(v) for v in value]


def samples(session: Json) -> list[Json]:
    """Read canonical observations in chronological tool-call order.

    An explicit observe after a motion is distinct from its receipt. Repeated
    samples at the same simulation time do not extend a dwell.
    """
    result = [session["initial"]["observation"]]
    for entry in session["trace"]["timeline"]:
        value = entry.get("result")
        if not isinstance(value, dict):
            continue
        result.extend(value.get("recorded_observations") or [])
        if isinstance(value.get("observation"), dict):
            result.append(value["observation"])
    final = session.get("final_state")
    if isinstance(final, dict) and isinstance(final.get("observation"), dict):
        result.append(final["observation"])
    initial_identity = result[0]["identity"]
    unique: list[Json] = []
    for sample in result:
        if sample.get("source") != "simulated_feedback":
            raise ValueError("Noncanonical observation source")
        identity = sample["identity"]
        for key in ("epoch", "configuration_sha256", "scene_revision"):
            if identity[key] != initial_identity[key]:
                raise ValueError("Scene or runtime identity changed")
        t = number(sample["time_s"])
        revision = number(identity["runtime_revision"])
        if unique:
            prev = unique[-1]
            if t < number(prev["time_s"]) - 1e-9 or revision < number(prev["identity"]["runtime_revision"]):
                raise ValueError("Nonmonotonic physical evidence")
            if abs(t - number(prev["time_s"])) < 1e-9:
                # Same physical instant: replace without manufacturing elapsed time.
                unique[-1] = sample
                continue
        unique.append(sample)
    return unique


def container_evidence(sample: Json, goal: Json, pos: list[float], target: list[float], up: int) -> dict[str, bool]:
    """Require oriented payload bounds inside the bin and measured floor contact.

    Local box half-extents refer to the native body frame, not a world AABB.
    Quaternion XYZW maps native local axes into scene coordinates.
    """
    obj = sample["objects"][goal["object_id"]]
    half = vector(goal["object_half_native_m"])
    quat = obj["rotation_scene_xyzw"]
    if not isinstance(quat, list) or len(quat) != 4:
        raise ValueError("Missing payload orientation")
    x, y, z, w = [number(v) for v in quat]
    if abs(x*x+y*y+z*z+w*w-1) > 1e-4:
        raise ValueError("Invalid payload quaternion")
    rot = [[1-2*(y*y+z*z), 2*(x*y-z*w), 2*(x*z+y*w)],
           [2*(x*y+z*w), 1-2*(x*x+z*z), 2*(y*z-x*w)],
           [2*(x*z-y*w), 2*(y*z+x*w), 1-2*(x*x+y*y)]]
    extent = [sum(abs(rot[i][j])*half[j] for j in range(3)) for i in range(3)]
    horizontal = [i for i in range(3) if i != up]
    inner = goal["container_inner_half_m"]
    tolerance = number(goal["containment_tolerance_m"])
    floor = number(goal["floor_height_m"])
    rim = floor + number(goal["wall_height_m"])
    inside = all(abs(pos[i]-target[i])+extent[i] <= number(inner[k])+tolerance
                 for k,i in enumerate(horizontal))
    inside = inside and pos[up]-extent[up] >= target[up]+floor-tolerance
    inside = inside and pos[up]+extent[up] <= target[up]+rim+tolerance
    pairs = sample.get("contact_pairs")
    forces = sample.get("contact_pair_force_n")
    supported = False
    if isinstance(pairs, list) and isinstance(forces, list) and len(pairs)==len(forces):
        expected = sorted([goal["payload_geom"], goal["floor_geom"]])
        supported = any(sorted(pair)==expected and number(force)>=number(goal["minimum_support_force_n"])
                        for pair,force in zip(pairs,forces))
    clear = math.dist(vector(sample["tcp_scene_m"]), pos) >= number(goal["minimum_tool_clearance_m"])
    return {"inside": inside, "supported": supported, "clear": clear}


def evaluate(session: Json, goal: Json) -> Json:
    """Score a generic TCP goal or a released, lifted object placement.

    Object placement requires sampled bilateral retention during a lift and
    consecutive settled samples. Missing samples break a dwell rather than
    granting credit for an unobserved interval.
    """
    history = samples(session)
    initial, final = history[0], history[-1]
    errors: list[str] = []
    trace = session["trace"]
    mutations = trace.get("physical_calls", [])
    faults = [
        x for x in mutations
        if isinstance(x.get("result"), dict) and (
            x["result"].get("status") == "faulted" or x["result"].get("feedback_valid") is False
        )
    ]
    checks = {
        "protocol_completed": session.get("protocol_completed") is True,
        "no_terminal_fault": not faults and not trace.get("terminal") and not session.get("final_error"),
        "time_advanced": number(final["time_s"]) > number(initial["time_s"]),
        "completed_action": any(
            isinstance(x.get("result"), dict)
            and (x["result"].get("receipt") or {}).get("status") == "completed"
            for x in mutations
        ),
    }
    metrics: Json = {}
    kind = goal["kind"]
    if kind == "tcp_position":
        target = vector(goal["position_scene_m"])
        tolerance = number(goal["tolerance_m"])
        if tolerance <= 0:
            raise ValueError("Tolerance must be positive")
        distance = math.dist(vector(final["tcp_scene_m"]), target)
        metrics["tcp_error_m"] = distance
        checks["positioned"] = distance <= tolerance
    elif kind in ("object_placement", "container_placement"):
        object_id = goal["object_id"]
        target_id = goal["target_id"]
        up = int(goal.get("up_axis_index", 1))
        if up not in (0, 1, 2):
            raise ValueError("Invalid up axis")
        horizontal = [i for i in range(3) if i != up]
        lift_min = number(goal["minimum_lift_m"])
        force_min = number(goal["minimum_side_force_n"])
        horizontal_tol = number(goal["horizontal_tolerance_m"])
        height_tol = number(goal["height_tolerance_m"])
        height_offset = number(goal["resting_center_offset_m"])
        retention_min = number(goal["retention_seconds"])
        settle_min = number(goal["settle_seconds"])
        max_gap = number(goal["maximum_sample_gap_s"])
        linear_max = number(goal["maximum_linear_speed_m_s"])
        angular_max = number(goal["maximum_angular_speed_rad_s"])
        if min(lift_min, force_min, horizontal_tol, height_tol, retention_min,
               settle_min, max_gap, linear_max, angular_max) <= 0:
            raise ValueError("Physical thresholds must be positive")
        start = vector(initial["objects"][object_id]["body_origin_scene_m"])
        target = vector(initial["objects"][target_id]["body_origin_scene_m"])
        container = kind == "container_placement"
        max_lift = 0.0
        retention = settle = best_retention = 0.0
        lifted = False
        was_held = False
        released = False
        prev_t: float | None = None
        prev_held = prev_settled = False
        for sample in history:
            t = number(sample["time_s"])
            dt = 0.0 if prev_t is None else t - prev_t
            obj = sample["objects"][object_id]
            pos = vector(obj["body_origin_scene_m"])
            lift = pos[up] - start[up]
            max_lift = max(max_lift, lift)
            sides = sample["gripper_contact_force_n"].get(object_id)
            known = isinstance(sides, list) and len(sides) == 2
            held = known and min(number(v) for v in sides) >= force_min
            contact_free = known and max(number(v) for v in sides) < force_min
            near_tool = math.dist(pos, vector(sample["tcp_scene_m"])) <= number(goal["maximum_object_tcp_distance_m"])
            qualified = bool(held and near_tool and lift >= lift_min)
            retention = retention + dt if qualified and prev_held and 0 < dt <= max_gap else 0.0
            best_retention = max(best_retention, retention)
            if retention >= retention_min - 1e-9:
                lifted = True
            if lifted and held:
                was_held = True
            if was_held and contact_free:
                released = True
            horizontal_error = math.hypot(*(pos[i] - target[i] for i in horizontal))
            height_error = abs(pos[up] - target[up] - height_offset)
            containment = container_evidence(sample, goal, pos, target, up) if container else {"inside": True, "supported": True, "clear": True}
            stable = bool(all(containment.values()) and lifted and released and contact_free
                          and horizontal_error <= horizontal_tol and height_error <= height_tol
                          and number(obj["linear_speed_m_s"]) <= linear_max
                          and number(obj["angular_speed_rad_s"]) <= angular_max)
            settle = settle + dt if stable and prev_settled and 0 < dt <= max_gap else 0.0
            prev_t, prev_held, prev_settled = t, qualified, stable
        checks.update(lifted=lifted, retained=best_retention >= retention_min - 1e-9,
                      released=released, positioned=horizontal_error <= horizontal_tol,
                      resting_height=height_error <= height_tol, final_settled=stable,
                      settling_dwell=settle >= settle_min - 1e-9)
        if container:
            checks.update(inside_container=containment["inside"], floor_supported=containment["supported"],
                          tool_clear=containment["clear"])
            for other in goal.get("untouched_objects", []):
                before = vector(initial["objects"][other]["body_origin_scene_m"])
                maximum = max(math.dist(before, vector(s["objects"][other]["body_origin_scene_m"])) for s in history)
                checks[f"untouched:{other}"] = maximum <= number(goal["maximum_distractor_displacement_m"])
                metrics[f"maximum_displacement_m:{other}"] = maximum
        metrics.update(maximum_lift_m=max_lift, retention_s=best_retention,
                       final_settling_s=settle, horizontal_error_m=horizontal_error,
                       height_error_m=height_error)
    else:
        raise ValueError(f"Unknown goal kind: {kind}")
    errors.extend(key for key, passed in checks.items() if not passed)
    return {"passed": all(checks.values()), "kind": kind, "checks": checks,
            "metrics": metrics, "observations": len(history), "failures": errors,
            "source": "independent_trace_evaluation"}


def main() -> None:
    """Evaluate and save a report even when measurements fail validation."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("session", type=Path)
    parser.add_argument("goal", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    try:
        report = evaluate(json.loads(args.session.read_text()), json.loads(args.goal.read_text()))
    except (ValueError, KeyError, TypeError, IndexError) as error:
        report = {"passed": False, "error": str(error), "source": "independent_trace_evaluation"}
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(json.dumps(report, indent=2, allow_nan=False) + "\n")
    print(json.dumps(report, indent=2))
    raise SystemExit(0 if report["passed"] else 1)


if __name__ == "__main__":
    main()
