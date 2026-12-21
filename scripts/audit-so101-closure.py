"""Compare grasp forecasts with an SO-101 close locally, omitting conversation text."""
from __future__ import annotations

import argparse
import json
import math
from pathlib import Path
from typing import Any

Json = dict[str, Any]


def request_order(session: Json) -> dict[int, tuple[int, int | None]]:
    """Link requests to timeline indices only when counts and argument order agree."""
    calls: dict[str, list[tuple[int, str, Json]]] = {}
    responses: dict[str, int] = {}
    for turn, message in enumerate(session.get("conversation") or []):
        for part in message.get("content", []):
            if part["type"] == "toolRequest":
                call = part["toolCall"].get("value") or {}
                if isinstance(call, dict) and "name" in call:
                    calls.setdefault(call["name"], []).append((turn, part["id"], call["arguments"]))
            elif part["type"] == "toolResponse" and part["toolResult"]["status"] == "success":
                responses[part["id"]] = turn
    order = {}
    for tool, key in [("check_grasp_feasibility", "goal"), ("set_gripper", "action")]:
        entries = [(i, (entry.get("command") or {}).get(key))
                   for i, entry in enumerate(session["trace"]["timeline"]) if entry["tool"] == tool]
        requests = calls.get(tool, [])
        if len(entries) != len(requests):
            continue
        if all(cmd and args and all(k in cmd and cmd[k] == v for k, v in args.items())
               for (_, cmd), (_, _, args) in zip(entries, requests)):
            for (i, _), (turn, identifier, _) in zip(entries, requests):
                order[i] = turn, responses.get(identifier)
    return order


def audit(session: Json, goal: Json, revision: int) -> Json:
    """Measure differences without assuming a successful forecast implied a safe close."""
    order = request_order(session)
    observation = None
    previews = []
    for i, entry in enumerate(session["trace"]["timeline"]):
        command = entry.get("command") or {}
        result = entry.get("result") or {}
        if entry["tool"] == "observe" and result.get("observation"):
            observation = result["observation"]
        if command.get("op") == "check_grasp_feasibility":
            previews.append((i, command["goal"], result))
        action = command.get("action") or {}
        if (entry["tool"] != "set_gripper" or action.get("expected_revision") != revision
                or action.get("action_id") != "close_gripper" or not result.get("receipt")):
            continue
        identity = (observation or {}).get("identity", {})
        if identity.get("runtime_revision") != revision or identity.get("epoch") != action["epoch"]:
            observation = None
        rows = []
        for index, proposal, forecast in previews:
            distance = angle = seen = None
            if observation:
                distance = 1000 * math.dist(proposal["position_scene_m"], observation["tcp_scene_m"])
                z = proposal.get("tool_z_scene")
                rotation = observation.get("tcp_rotation_scene_xyzw")
                if z and rotation and math.hypot(*z):
                    x, y, q, w = rotation
                    axis = (2*(x*q + w*y), 2*(y*q - w*x), 1 - 2*(x*x + y*y))
                    cosine = sum(a*b for a, b in zip(axis, z)) / math.hypot(*z)
                    angle = math.degrees(math.acos(max(-1, min(1, cosine))))
            if index in order and i in order:
                requested, returned = order[index]
                if returned is not None and returned > requested:
                    seen = returned < order[i][0]
            rows.append(dict(
                epoch_matches=proposal["epoch"] == action["epoch"],
                revision_matches=proposal["expected_revision"] == revision,
                object_matches_goal=proposal["object_id"] == goal["object_id"],
                tcp_difference_mm=distance, direction_difference_deg=angle,
                assumes_open_gripper=proposal.get("open_action_id") == "open_gripper",
                default_open_parameters=proposal.get("open_parameters") == {},
                close_action_matches=proposal["close_action_id"] == action["action_id"],
                parameters_match=proposal["close_parameters"] == action["parameters"],
                dynamic_requested=proposal.get("dynamic"), status=forecast.get("status"),
                dynamic_status=(forecast.get("dynamic") or {}).get("status"),
                response_recorded_before_close_request=seen))
        return dict(revision=revision, receipt=result["receipt"]["status"],
                    measured_gripper_degrees=(observation or {}).get("gripper", {}).get("gripper", {}).get("position"),
                    preceding_previews=rows)
    raise SystemExit("No recorded close receipt at that revision.")


def main() -> None:
    """Read the private trace on the original host and emit only comparison metrics."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("session", type=Path)
    parser.add_argument("goal", type=Path)
    parser.add_argument("--revision", type=int, default=1131)
    args = parser.parse_args()
    print(json.dumps(audit(json.loads(args.session.read_text()), json.loads(args.goal.read_text()),
                           args.revision), indent=2))


if __name__ == "__main__":
    main()
