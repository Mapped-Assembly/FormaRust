"""Interleave bounded opposing material decisions with observed carrier legs."""

from __future__ import annotations

import math
from collections.abc import Callable

from embodied_p8 import Json
from live_travel import position, relative_clear, transit_action
from material_exchange import action, bids, execute, refresh, reserve, verify_contacts
from planar_travel import clear
from team_llm import Model
from team_objectives import strategy_for
from team_observation import Team


def joint_action(spec: Json) -> Json:
    """Combine independently owned position drives in a single native action."""
    if "traffic" not in spec or not any("axes" in o.get("carrier", {}) for o in spec["capabilities"]):
        raise ValueError("Continuous exchange requires live planar travel")
    travel = transit_action(spec)
    push = action(spec)
    if travel["parameters"].keys() & push["parameters"].keys():
        raise ValueError("Shared travel and transfer drive")
    for key in ("parameters", "parameter_axes"):
        travel[key].update(push[key])
    travel["action_id"] = "concurrent"
    return travel


def safe(bid: Json, carriers: list[Json], obs: Json, plans: Json) -> bool:
    """Reserve the full out-and-back push against active and parked carrier envelopes."""
    x, y, u, v = bid["box"]
    for t in carriers:
        p = position(obs, t["body"])
        path = plans.get(t["body"], [p])
        q = path[min(1, len(path) - 1)]
        w, h = t["half_mm"]
        if not clear(p, q, [(x - w - 2, y - h - 2, u + w + 2, v + h + 2)]):
            return False
    return True


class Contest:
    """Maintain match credits and rotate proposal priority across navigation calls."""

    def __init__(
        self,
        spec: Json,
        log: list[Json],
        dispatch: Callable[[str, Json], Json],
        validate: Callable[[Json, Json, str], None],
        model: Model | None = None,
        call_limit: int = 8,
        memory: Json | None = None,
        objectives: bool = False,
    ) -> None:
        """Use immutable resource identities and one shared native command stream."""
        self.spec = spec
        self.cfg = spec["materials"]
        self.log = log
        self.dispatch = dispatch
        self.validate = validate
        self.teams = self.cfg["teams"]
        self.remaining = {t["id"]: t["budget"] for t in self.teams}
        self.carriers = [o["carrier"] for o in spec["capabilities"] if "axes" in o.get("carrier", {})]
        self.items = self.cfg["loads"] + [a for t in self.teams for a in t["agents"]]
        self.private: dict[str, Team] = {}
        self.history: list[Json] = []
        if objectives and (model is None or memory is None or "sensor_mm" not in self.cfg):
            raise ValueError("Objectives require private model teams")
        if "sensor_mm" in self.cfg:
            ranges = self.cfg["sensor_mm"]
            if set(ranges) != set(self.remaining):
                raise ValueError("Every team needs its own sensor range")
            if memory is not None and (model is None or memory.keys() != ranges.keys()):
                raise ValueError("Missing planner or memory")
            for team in self.teams:
                key = team["id"]
                strategy = (
                    strategy_for(team, model, call_limit, memory, objectives, self.cfg.get("producer"))
                    if model is not None
                    else None
                )
                self.private[key] = Team(ranges[key], strategy)
        self.neutral = dict.fromkeys(action(spec)["parameters"], 0.0)
        self.limit = self.cfg["per_trip"]
        if type(self.limit) is not int or self.limit < 1:
            raise ValueError("Invalid trip allowance")

    def begin(self, obs: Json) -> None:
        """Limit repeated challenges on one trip so production can make progress."""
        self.allowance = {k: min(v, self.limit) for k, v in self.remaining.items()}
        refresh(self.spec, obs)

    def choose(self, obs: Json, plans: Json, mode: str) -> Json | None:
        """Defer unsafe candidates, interrupt conflicting legs and overlap disjoint work."""
        if len(self.log) >= self.cfg["round_limit"]:
            return None
        proposals = []
        decisions = {}
        for t in self.teams:
            key = t["id"]
            if self.private:
                record, selected = self.private[key].propose(
                    t, self.cfg, obs, self.remaining[key], self.allowance[key]
                )
                decisions[key] = record
                # The referee may veto but never substitute another team's choice.
                approved = {(b["agent"], b["load"]) for b in bids(t, self.cfg, obs)}
                candidates = [b for b in selected if (b["agent"], b["load"]) in approved]
            else:
                candidates = bids(t, self.cfg, obs) if self.allowance[key] else []
            proposals.append([b for b in candidates if safe(b, self.carriers, obs, {})])
        if self.private:
            self.history.append({"time_s": obs["time_s"], "teams": decisions})
        grants = reserve(proposals, self.allowance)
        if not grants:
            return None
        event = {
            "time_s": obs["time_s"],
            "mode": mode,
            "remaining": self.remaining.copy(),
            "proposals": proposals,
            "grants": grants,
            "planned": plans,
            "interrupt": any(not path for path in plans.values())
            or any(not safe(b, self.carriers, obs, plans) for b in grants),
        }
        self.log.append(event)
        return event

    def perform(self, event: Json, obs: Json, targets: Json | None = None) -> tuple[Json, Json | None]:
        """Hold conflicting drives or execute a joint move, then measure the released world."""
        grants = event["grants"]
        joint = None
        if targets is not None:
            params = targets | self.neutral | {g["axis"]: g["stroke"] for g in grants}
            joint = self.dispatch("concurrent", params)
        before = obs
        if joint is not None:
            self.check_sweeps(before, joint, True)
            before = joint["observation"]

        def checked(action_id: str, parameters: Json) -> Json:
            """Keep all carriers stationary throughout separate transfers and retraction."""
            nonlocal before
            result = self.dispatch(action_id, parameters)
            self.check_sweeps(before, result, False)
            before = result["observation"]
            return result

        end = execute(self.cfg, grants, self.neutral, self.remaining, obs, checked, self.validate, joint)
        for g in grants:
            self.allowance[g["team"]] -= 1
            if self.private:
                owner = self.private[g["team"]]
                owner.placed[g["load"]] = g["settled"]
                if owner.strategy is not None:
                    owner.strategy.confirm()
        self.teams = self.teams[1:] + self.teams[:1]
        event["release_s"] = end["time_s"]
        refresh(self.spec, end)
        return end, joint

    def check_sweeps(self, start: Json, result: Json, moving: bool) -> None:
        """Check the measured swept footprints including the first sample interval."""
        previous = start
        for sample in result["recorded_observations"]:
            for t in self.carriers:
                name = t["body"]
                p, q = position(previous, name), position(sample, name)
                if not moving and math.dist(position(start, name), q) > 1:
                    raise ValueError("Carrier drifted during material hold")
                for item in self.items:
                    key = item["body"]
                    if not relative_clear(t, p, q, item, position(previous, key), position(sample, key)):
                        raise ValueError("Measured material conflict")
            previous = sample

    def guard(self, obs: Json, result: Json) -> None:
        """Detect unassigned load motion during ordinary travel and process strokes."""
        self.check_sweeps(obs, result, True)
        verify_contacts(self.cfg, [], obs, result["recorded_observations"], "after")
