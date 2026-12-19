"""Decompose private placement objectives into actor-bound waves of work."""

from __future__ import annotations

import hashlib

from embodied_p8 import Json
from team_llm import Model, Strategy, instruction
from team_plans import KEEP, Planner

WAVES = "ABC"
LABELS = WAVES + "D"


class Coordinator(Planner):
    """Use an independent model context to select effects, executors and dependencies."""

    def __init__(self, model: Model, limit: int, memory: list[Json], goal: float) -> None:
        """Keep only the owner's target and episode-local capability handles."""
        super().__init__(model, limit, memory)
        self.mission = ""
        self.goal = goal
        self.queue: list[list[tuple[str, str]]] = []
        self.catalog: set[tuple[str, str]] = set()
        self.subscribed: set[str] = set()
        self.roster: list[str] = []

    def request(self, text: str, menu: list[str], labels: str, size: int, purpose: str) -> Json:
        """Charge discovery and scheduling against the same private budget."""
        if self.calls >= self.limit:
            raise ValueError("Team inference budget exhausted")
        self.calls += 1
        reply = self.model(text, labels, size, purpose=purpose)
        answer = reply.get("label")
        if not isinstance(answer, str) or len(answer) != size or any(c not in labels for c in answer):
            raise ValueError("Invalid model response")
        return reply | {
            "options": menu,
            "call": self.calls,
            "prompt_sha256": hashlib.sha256((instruction(size, purpose) + "\n" + text).encode()).hexdigest(),
        }

    def discover(self, view: Json) -> Json:
        """Subscribe to live affordances by alias before showing the model any offers."""
        actors = view["roster"]
        if not 1 <= len(actors) <= 25 or len(set(actors)) != len(actors):
            raise ValueError("Invalid roster")
        labels = "ABCDEFGHIJKLMNOPQRSTUVWXYZ"[: len(actors) + 1]
        menu = ["A: inspect all robots"] + [
            f"{letter}: inspect only {a}" for letter, a in zip(labels[1:], actors, strict=True)
        ]
        text = "\n".join(
            [
                self.mission
                + f"Maximize items at x={self.goal} mm. {len(view['visible'])} visible items, {view['credits']} credits.",
                "Choose which robots to query for current and future capabilities. Each query costs one call.",
                *menu,
            ]
        )
        receipt = self.request(text, menu, labels, 1, "discovery")
        idx = labels.index(receipt["label"])
        self.roster = list(actors)
        self.subscribed = set(actors if idx == 0 else [actors[idx - 1]])
        return receipt

    def decompose(self, view: Json, keys: list[tuple[str, str]]) -> Json:
        """Solicit one scheduling decision per capability with no precomputed bundles."""
        if len(keys) > 8 or len(set(keys)) != len(keys):
            raise ValueError("Invalid capability catalog")
        history = [
            f"{r['step']} {r['completed']}/{r['requested']} completed, {r['reversed']} reversed"
            for r in self.memory
        ]
        menu = [
            f"{i}: {actor} can move {load} to target, gain {o['gain']:.1f} mm, gap {o['gap']:.1f} mm"
            for i, ((actor, load), o) in enumerate(zip(keys, view["offers"], strict=True))
        ]
        text = "\n".join(
            [
                self.mission + f"Objective: maximize visible items at x={self.goal} mm and keep them there.",
                f"Credits {view['credits']}, concurrent limit {view['allowance']}. One credit per move.",
                "Prior outcomes (E means assigned work, D wait):",
                *history,
                f"Planning trigger: {self.reason}.",
                *[
                    f"{k} x={pos[0]:.1f} mm" + (" reversed" if k in view["reversed"] else "")
                    for k, pos in view["visible"].items()
                ],
                "Available capabilities:",
                *menu,
                "Assign one letter per capability in listed order. A first wave, B second, C third, D omit.",
                "Parallel work shares a letter. Use each item once and each actor once per wave. Prioritize progress now.",
            ]
        )
        receipt = self.request(text, menu, LABELS, len(keys), "assignment")
        labels = receipt["label"]
        used = set()
        queue = []
        for wave in WAVES:
            batch = [key for key, c in zip(keys, labels, strict=True) if c == wave]
            for _, item in batch:
                if item in used:
                    raise ValueError("Duplicate item assignment")
                used.add(item)
            if len({a for a, _ in batch}) != len(batch):
                raise ValueError("Concurrent actor conflict")
            if batch:
                queue.append(batch)
        self.queue = queue
        self.catalog = set(keys)
        return receipt

    def choose(self, view: Json) -> Json:
        """Query private capabilities, then map the selected work back to live offer indices."""
        discovery = {}
        if (
            view["credits"]
            and view["allowance"]
            and view["offers"]
            and (
                self.roster != view["roster"]
                or not any(o["actor"] in self.subscribed for o in view["offers"])
            )
        ):
            discovery["discovery"] = self.discover(view)
        indices = [i for i, o in enumerate(view["offers"]) if o["actor"] in self.subscribed]
        scoped = view | {"offers": [view["offers"][i] for i in indices]}
        record = self.schedule(scoped)
        decision = record["decision"]
        decision["choices"] = [indices[i] for i in decision["choices"]]
        return record | discovery | {"view": view, "subscribed": sorted(self.subscribed)}

    def schedule(self, view: Json) -> Json:
        """Rebind private handles each turn and advance only after full physical confirmation."""
        keys = [(o["actor"], o["load"]) for o in view["offers"]]
        reversed_now = set(view["reversed"])
        if self.current and self.current["completed"] < self.current["requested"]:
            self.queue = []
            self.reason = "incomplete"
        elif self.queue and reversed_now - self.seen:
            self.queue = []
            self.reason = "new reversal"
        elif self.queue and (
            set(keys) - self.catalog or any(k not in keys for wave in self.queue for k in wave)
        ):
            self.queue = []
            self.reason = "capabilities changed"
        self.seen = reversed_now
        self.current = None
        record = {"view": view, "objective": {"target_x_mm": self.goal}}
        capacity = min(view["credits"], view["allowance"])
        if not capacity or not keys:
            return record | {"decision": {"strategy": "hold", "choices": [], "reason": "no legal move"}}
        if not self.queue:
            record["trigger"] = self.reason
            record["inference"] = self.decompose(view, keys)
            self.reason = "exhausted"
        record["waves"] = [[{"actor": a, "load": m} for a, m in batch] for batch in self.queue]
        choices = []
        if self.queue:
            choices = [keys.index(k) for k in self.queue[0][:capacity]]
            del self.queue[0][:capacity]
            if not self.queue[0]:
                self.queue.pop(0)
        step = "E" if choices else "D"
        self.current = {
            "step": step,
            "requested": len(choices),
            "completed": 0,
            "reversed": sum(m in reversed_now for _, m in keys),
        }
        self.memory.append(self.current)
        del self.memory[:-KEEP]
        return record | {
            "plan": self.calls,
            "step": step,
            "decision": {
                "strategy": "assign" if choices else "hold",
                "choices": choices,
                "reason": "model assignment",
            },
        }


def strategy_for(
    team: Json, model: Model, limit: int, memory: Json | None, objectives: bool, producer: str | None = None
) -> Strategy:
    """Build the same private policy for live execution and receipt reconstruction."""
    if objectives:
        if memory is None:
            raise ValueError("Missing objective history")
        coordinator = Coordinator(model, limit, memory[team["id"]], team["goal_x_mm"])
        if producer is not None:
            coordinator.mission = (
                "Complete production by clearing travel lanes. "
                if team["id"] == producer
                else "Prevent production by obstructing travel lanes. "
            )
        return coordinator
    if memory is not None:
        return Planner(model, limit, memory[team["id"]])
    return Strategy(model, limit)
