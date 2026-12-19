"""Private plans over current offers, with bounded experience across episodes."""

from __future__ import annotations

import hashlib
import json
from pathlib import Path
from tempfile import TemporaryDirectory

from embodied_p8 import Json
from team_llm import Model, Strategy, instruction, observations, plans

HORIZON = 3
KEEP = 8
TACTICS = {
    "A": "advance with the largest offered batch",
    "B": "probe the highest gain",
    "C": "probe the shortest gap",
    "D": "hold this turn",
}


def validate(rows: list[Json]) -> None:
    """Reject untrusted text, identities, impossible counts and unexpected fields."""
    if not isinstance(rows, list) or len(rows) > KEEP:
        raise ValueError("Invalid memory size")
    for row in rows:
        if (
            not isinstance(row, dict)
            or set(row) != {"step", "requested", "completed", "reversed"}
            or not isinstance(row["step"], str)
            or (row["step"] not in TACTICS and row["step"] != "E")
            or any(type(row[k]) is not int for k in ("requested", "completed", "reversed"))
            or not 0 <= row["completed"] <= row["requested"] <= 25
            or not 0 <= row["reversed"] <= 25
            or (row["step"] == "D") != (row["requested"] == 0)
            or (row["step"] in "BC" and row["requested"] != 1)
        ):
            raise ValueError("Invalid memory entry")


def read_memory(path: Path, teams: set[str]) -> Json:
    """Start cold or resume exactly the named roster from a trusted local file."""
    if not path.exists():
        return {k: [] for k in sorted(teams)}
    data = json.loads(path.read_text())
    if (
        not isinstance(data, dict)
        or set(data) != {"version", "teams"}
        or type(data["version"]) is not int
        or data["version"] != 1
        or not isinstance(data["teams"], dict)
        or set(data["teams"]) != teams
    ):
        raise ValueError("Invalid memory roster or version")
    for rows in data["teams"].values():
        validate(rows)
    return data["teams"]


def save_memory(path: Path, teams: Json) -> None:
    """Atomically publish both histories only after successful replay and audit."""
    for rows in teams.values():
        validate(rows)
    with TemporaryDirectory(dir=path.parent) as folder:
        tmp = Path(folder) / "memory.json"
        with tmp.open("x") as stream:
            tmp.chmod(0o600)
            json.dump({"version": 1, "teams": teams}, stream)
        tmp.replace(path)


def resolve(step: str, view: Json) -> Json:
    """Bind intent to fresh local offers without retaining targets or drive values."""
    if step == "D":
        return {"strategy": "hold", "choices": []}
    if step == "A":
        return plans(view)[0]
    offers = view["offers"]
    best = min(range(len(offers)), key=lambda i: -offers[i]["gain"] if step == "B" else offers[i]["gap"])
    return {"strategy": "probe", "choices": [best]}


class Planner(Strategy):
    """Generate a private sequence and revise when observed assumptions break."""

    def __init__(self, model: Model, limit: int, memory: list[Json]) -> None:
        """Carry only anonymized experience into a fresh episode."""
        super().__init__(model, limit)
        validate(memory)
        self.memory = [row.copy() for row in memory]
        self.pending = ""
        self.seen: set[str] = set()
        self.current: Json | None = None
        self.reason = "start"

    def choose(self, view: Json) -> Json:
        """Pause on forced holds and invalidate obsolete steps before dispatch."""
        reversed_now = set(view["reversed"])
        if self.current and self.current["completed"] < self.current["requested"]:
            self.pending = ""
            self.reason = "incomplete"
        elif self.pending and reversed_now - self.seen:
            self.pending = ""
            self.reason = "new reversal"
        self.seen = reversed_now
        self.current = None
        if not plans(view):
            return super().choose(view)
        record = {"view": view}
        if not self.pending:
            if self.calls >= self.limit:
                raise ValueError("Team inference budget exhausted")
            labels = "".join(TACTICS)
            menu = [f"{k}: {v}" for k, v in TACTICS.items()]
            history = [
                f"{r['step']} completed {r['completed']}/{r['requested']} with {r['reversed']} reversed offers"
                for r in self.memory
            ]
            text = "\n".join(
                [
                    *menu,
                    "Prior outcomes, oldest first:",
                    *history,
                    "Current opportunities:",
                    *observations(view),
                    f"Replan reason: {self.reason}. Next {HORIZON} turns?",
                ]
            )
            self.calls += 1
            reply = self.model(text, labels, HORIZON)
            answer = reply.get("label")
            if not isinstance(answer, str) or len(answer) != HORIZON or any(c not in labels for c in answer):
                raise ValueError("Invalid model plan")
            self.pending = answer
            record["inference"] = reply | {
                "call": self.calls,
                "options": menu,
                "prompt_sha256": hashlib.sha256((instruction(HORIZON) + "\n" + text).encode()).hexdigest(),
            }
            record["trigger"] = self.reason
            self.reason = "exhausted"
        step, self.pending = self.pending[0], self.pending[1:]
        decision = resolve(step, view)
        self.current = {
            "step": step,
            "requested": len(decision["choices"]),
            "completed": 0,
            "reversed": sum(o["load"] in reversed_now for o in view["offers"]),
        }
        self.memory.append(self.current)
        del self.memory[:-KEEP]
        return record | {
            "decision": decision | {"reason": "model plan"},
            "plan": self.calls,
            "step": step,
            "pending": self.pending,
        }

    def confirm(self) -> None:
        """Count a physically verified release against this step exactly once."""
        if self.current is None or self.current["completed"] >= self.current["requested"]:
            raise ValueError("Unrequested release")
        self.current["completed"] += 1
