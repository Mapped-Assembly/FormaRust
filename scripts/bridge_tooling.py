"""P12 bridge assembly and proof loading on the same two measured spacers."""

from __future__ import annotations

import math
from collections.abc import Callable
from statistics import mean

from embodied_p8 import EVAL, Json


def bind(cert: Json, job: Json) -> None:
    """Add host-owned capabilities and the contact evidence needed for reservation."""
    batch = job["batch"]
    spec = batch["tooling"]
    cert["limits"]["tooling"] = spec
    locator = {cert["instance"]: 1}
    feet = [sorted(["bridge_" + key, key + "_face"]) for key in batch["stock"]]
    seated = [sorted(["land", key + "_face"]) for key in batch["stock"]]
    x, y, z = cert["components"][job["base"]["id"]]["body_origin_scene_m"]
    height = (
        y
        + job["base"]["size_m"][2] / 2
        + job["join"]["wall_height_m"]
        + job["downstream"]["blank_height_m"] / 2
    )
    tol = job["load"]["max_height_error_m"]
    bounds = {
        k: [
            [x + batch["min_alignment_shift_m"], x + job["load"]["max_x_error_m"]],
            [height - tol, height + tol],
            [z - line["offset_y_m"] - tol, z - line["offset_y_m"] + tol],
        ]
        for k, line in batch["stock"].items()
    }
    cert["dependent_operations"] = [
        {
            "operation": {
                "id": "proof-load",
                "machine": job["machine"],
                "inputs": {"assembled-bridge": 1},
                "tools": {**locator, "weight": 1},
                "outputs": spec["goal"],
            },
            "supports": feet + seated,
            "position_bounds_m": bounds,
            "minimum_force_n": job["load"]["min_land_support_n"],
        },
        {
            "operation": {
                "id": "seat-bridge",
                "machine": job["machine"],
                "inputs": {"aligned": 2, "rail": 1},
                "tools": locator,
                "outputs": {"assembled-bridge": 1},
            },
            "supports": seated,
            "position_bounds_m": bounds,
            "minimum_force_n": job["load"]["min_land_support_n"],
        },
    ]


def point(state: Json, name: str) -> list[float]:
    """Read a scoped body origin in scene meters."""
    return EVAL["vector"](state["objects"][name]["body_origin_scene_m"])


def target(state: Json, job: Json) -> list[float]:
    """Locate the bridge from the two real seat centers and measured blank thickness."""
    spec = job["batch"]["tooling"]
    centers = [point(state, k) for k in job["batch"]["stock"]]
    x, y, z = map(mean, zip(*centers, strict=True))
    return [
        x,
        y
        + job["downstream"]["blank_height_m"] / 2
        + spec["bridge"]["foot_size_m"][2]
        + spec["bar_height_m"] / 2,
        z,
    ]


def assess(samples: list[Json], job: Json, goal: list[float], loaded: bool) -> Json:
    """Require stable, independent support on both feet over the entire dwell."""
    batch = job["batch"]
    spec = batch["tooling"]
    expected = 9.81 * (spec["bridge"]["mass_kg"] + (spec["proof"]["mass_kg"] if loaded else 0))
    if not samples:
        raise ValueError("No proof samples")
    if abs(samples[-1]["time_s"] - samples[0]["time_s"] - spec["dwell_s"]) > 1e-8:
        raise ValueError("Incomplete proof interval")
    rows = []
    previous = -1
    identity = samples[0]["identity"]
    for s in samples:
        EVAL["number"](s["time_s"])
        revision = EVAL["number"](s["identity"]["runtime_revision"])
        if revision <= previous or any(
            s["identity"][key] != identity[key] for key in ("epoch", "scene_revision")
        ):
            raise ValueError("Invalid proof revision")
        previous = revision
        if rows and not 0 < s["time_s"] - rows[-1]["time_s"] <= job["load"]["max_interval_s"]:
            raise ValueError("Missing proof sample")
        if (
            s["identity"]["configuration_sha256"] != job["configuration_sha256"]
            or s["source"] != "simulated_feedback"
        ):
            raise ValueError("Changed physical identity")
        contacts = {
            frozenset(pair): EVAL["number"](f)
            for pair, f in zip(s["contact_pairs"], s["contact_pair_force_n"], strict=True)
        }
        feet = {k: contacts.get(frozenset(("bridge_" + k, k + "_face")), 0.0) for k in batch["stock"]}
        weight = contacts.get(frozenset(("proof_load", "bridge_bar")), 0.0)
        q = [EVAL["number"](v) for v in s["objects"]["bridge"]["rotation_scene_xyzw"]]
        if len(q) != 4 or abs(math.hypot(*q) - 1) > 1e-6:
            raise ValueError("Invalid bridge orientation")
        angle = 2 * math.degrees(math.acos(min(1, abs(q[3] - q[0]) / math.sqrt(2))))
        error = math.dist(point(s, "bridge"), goal)
        if (
            min(feet.values()) < expected * spec["min_foot_fraction"]
            or abs(sum(feet.values()) - expected) > spec["force_tolerance_n"]
            or abs(weight - (spec["proof"]["mass_kg"] * 9.81 if loaded else 0)) > spec["force_tolerance_n"]
            or angle > spec["max_angle_deg"]
            or EVAL["number"](s["objects"]["bridge"]["linear_speed_m_s"])
            > job["acceptance"]["max_speed_m_s"]
            or EVAL["number"](s["objects"]["bridge"]["angular_speed_rad_s"])
            > job["acceptance"]["max_angular_speed_rad_s"]
            or error > spec["max_position_error_m"]
            or any(max(s["gripper_contact_force_n"][k]) >= 0.01 for k in ("bridge", "proof"))
            or any(
                contacts.get(frozenset(("land", k + "_face")), 0) < job["load"]["min_land_support_n"]
                for k in feet
            )
        ):
            raise ValueError(f"Invalid support {feet}, load {weight}, angle {angle}, error {error}")
        rows.append(
            {
                "time_s": s["time_s"],
                "angle_deg": angle,
                "error_m": error,
                "weight_n": weight,
                **{k + "_n": v for k, v in feet.items()},
            }
        )
    return {
        "samples": len(rows),
        "identity": samples[-1]["identity"],
        "bridge_scene_m": point(samples[-1], "bridge"),
        "ranges": {k: [min(r[k] for r in rows), max(r[k] for r in rows)] for k in rows[0]},
    }


def execute(
    operation: str,
    job: Json,
    report: Json,
    observe: Callable,
    move: Callable,
    grip: Callable,
    wait: Callable,
) -> None:
    """Physically perform the selected capability without editing any pose."""
    spec = job["batch"]["tooling"]

    def transfer(name: str, destination: list[float]) -> None:
        """Transport one loose object with a measured bilateral lift."""
        start = point(observe(), name)
        travel = spec["travel_height_m"]
        move([start[0], travel, start[2]])
        move(start)
        grip(True)
        move([start[0], travel, start[2]])
        state = observe()
        if point(state, name)[1] - start[1] < 0.015 or min(state["gripper_contact_force_n"][name]) < 0.01:
            raise ValueError("Missing lift of " + name)
        move([destination[0], travel, destination[2]])
        if min(observe()["gripper_contact_force_n"][name]) < 0.01:
            raise ValueError("Lost " + name)
        move(destination)
        grip(False)
        move([destination[0], travel, destination[2]])

    if operation == "seat-bridge":
        report["target"] = target(observe(), job)
        transfer("bridge", report["target"])
        report["seated"] = assess(wait(spec["dwell_s"]), job, report["target"], False)
    elif operation == "proof-load":
        original = point(observe(), "proof")
        x, y, z = point(observe(), "bridge")
        transfer("proof", [x, y + spec["bar_height_m"] + spec["proof"]["foot_size_m"][2], z])
        report["loaded"] = assess(wait(spec["dwell_s"]), job, report["target"], True)
        transfer("proof", original)
        report["released"] = assess(wait(spec["dwell_s"]), job, report["target"], False)
        shift = math.dist(report["seated"]["bridge_scene_m"], report["released"]["bridge_scene_m"])
        if (
            shift > spec["max_residual_shift_m"]
            or math.dist(point(observe(), "proof"), original) > spec["max_position_error_m"]
        ):
            raise ValueError("Residual motion or lost test weight")
        report["residual_shift_m"] = shift
    else:
        raise ValueError("Unknown operation")
