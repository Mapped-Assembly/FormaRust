"""Project private observations and validate high-level choices against physical authority."""

from __future__ import annotations

import json
import math
import subprocess
import sys
from pathlib import Path

from embodied_p8 import Json
from live_travel import position
from material_exchange import bids
from team_llm import Strategy
from team_objectives import Coordinator


class Team:
    """Keep only one team's sensor history and its own confirmed placements."""

    def __init__(self, radius: float, strategy: Strategy | None = None) -> None:
        """Configure a finite shared sensing range for cooperating handlers."""
        if type(radius) not in (float, int) or not math.isfinite(radius) or radius <= 0:
            raise ValueError("Invalid sensor range")
        self.strategy = strategy
        self.radius = radius
        self.aliases: dict[str, str] = {}
        self.placed: dict[str, float] = {}

    def observe(
        self, team: Json, cfg: Json, obs: Json, credits: int, allowance: int
    ) -> tuple[Json, list[Json]]:
        """Generate offers locally before checking any hidden obstacles or reservations."""
        agents = team["agents"]
        own = {a["body"]: f"a{i}" for i, a in enumerate(agents)}
        visible = []
        readings = {}
        reversed_loads = []
        for load in cfg["loads"]:
            name = load["body"]
            p = position(obs, name)
            if not any(math.dist(p, position(obs, k)) <= self.radius for k in own):
                continue
            visible.append(load)
            alias = self.aliases.setdefault(name, f"m{len(self.aliases)}")
            readings[alias] = list(p)
            if name in self.placed and abs(p[0] - self.placed[name]) >= cfg["min_delta_mm"]:
                reversed_loads.append(alias)
        local = {"loads": visible, "teams": [team], "min_delta_mm": cfg["min_delta_mm"]}
        nearby = {a["body"] for a in visible} | set(own)
        scoped = {
            "objects": {k: obs["objects"][k] for k in nearby},
            "axes": {a["axes"][0]: obs["axes"][a["axes"][0]] for a in agents},
        }
        options = bids(team, local, scoped)
        view = {
            "credits": credits,
            "allowance": allowance,
            "visible": readings,
            "reversed": reversed_loads,
            "offers": [
                {
                    "actor": own[b["agent"]],
                    "load": self.aliases[b["load"]],
                    "gain": b["gain"],
                    "gap": b["gap"],
                }
                for b in options
            ],
        }
        if isinstance(self.strategy, Coordinator):
            view["roster"] = list(own.values())
        return view, options

    def propose(
        self, team: Json, cfg: Json, obs: Json, credits: int, allowance: int
    ) -> tuple[Json, list[Json]]:
        """Run the shared policy on JSON alone and accept only authorized offer indices."""
        view, options = self.observe(team, cfg, obs, credits, allowance)
        if self.strategy is not None:
            record = self.strategy.choose(view)
            return record, [options[i] for i in record["decision"]["choices"]]
        try:
            response = json.loads(
                subprocess.check_output(
                    [sys.executable, "-I", "-S", str(Path(__file__).with_name("team_policy.py"))],
                    input=json.dumps(view, allow_nan=False),
                    text=True,
                    timeout=5,
                )
            )
        except (subprocess.SubprocessError, OSError, json.JSONDecodeError) as exc:
            raise ValueError("Team decision unavailable") from exc
        indices = response.get("choices") if isinstance(response, dict) else None
        if (
            not isinstance(indices, list)
            or len(indices) > min(credits, allowance)
            or any(type(i) is not int or not 0 <= i < len(options) for i in indices)
            or len(set(indices)) != len(indices)
        ):
            raise ValueError("Invalid team choice")
        selected = [options[i] for i in indices]
        return {"view": view, "decision": response}, selected
