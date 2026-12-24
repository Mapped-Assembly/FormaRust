"""Stateless language-model scoring over private, physically bounded team options."""

from __future__ import annotations

import hashlib
import json
import math
import os
import urllib.request
from pathlib import Path
from typing import Protocol

from embodied_p8 import Json

SYSTEM = "Pick one plan. Maximize durable progress while conserving credits under opposition. Answer only with the plan letter."


def instruction(steps: int, purpose: str = "inference") -> str:
    """Keep the original single-turn protocol for existing sessions."""
    if purpose == "production":
        return "Choose a production assignment from public capabilities. Return only its letter."
    if purpose == "assignment":
        return f"Schedule work toward your objective. Output exactly {steps} letters, one per capability in order, without separators."
    if purpose == "discovery":
        return "Select one capability query to help reach the objective. Return only its letter."
    if steps == 1:
        return SYSTEM
    return (
        "Plan durable progress under opposition while conserving credits. "
        f"Return exactly {steps} consecutive letters, one per actionable turn, no separators."
    )


def plans(view: Json) -> list[Json]:
    """Offer compatible parallel work, individual probes and the option to conserve credits."""
    capacity = min(view["credits"], view["allowance"])
    offers = view["offers"]
    if not capacity or not offers:
        return []
    used = set()
    batch = []
    for i, item in enumerate(offers):
        pair = {item["actor"], item["load"]}
        if not pair & used:
            batch.append(i)
            used.update(pair)
        if len(batch) == capacity:
            break
    result = []
    if len(batch) > 1:
        result.append({"strategy": "advance", "choices": batch})
    result.extend({"strategy": "probe", "choices": [i]} for i in range(len(offers)))
    result.append({"strategy": "hold", "choices": []})
    if len(result) > 26:
        raise ValueError("Too many model options")
    return result


def observations(view: Json, previous: Json | None = None) -> list[str]:
    """Describe only local opportunities and the last verified private outcome."""
    lines = [f"Credits remaining: {view['credits']}. Move limit now: {view['allowance']}."]
    if previous:
        lines.append(f"Previous plan: {previous['strategy']}. Successful moves: {previous['completed']}.")
    for i, item in enumerate(view["offers"]):
        state = "reversed" if item["load"] in view["reversed"] else "fresh"
        lines.append(
            f"Move {i}: {item['actor']} on {item['load']}, gain {item['gain']:.1f}, gap {item['gap']:.1f}, {state}."
        )
    return lines


def prompt(view: Json, previous: Json | None, options: list[Json]) -> str:
    """Present the current single-turn menu."""
    lines = observations(view, previous)
    for letter, option in enumerate(options):
        moves = ", ".join(map(str, option["choices"]))
        description = {
            "advance": "Advance moves " + moves + " for maximum progress",
            "probe": "Try only move " + moves + " to limit losses",
            "hold": "Wait and forfeit this turn",
        }[option["strategy"]]
        lines.append(f"{chr(65 + letter)}. {description}")
    return "\n".join([*lines, "Best plan?"])


class Model(Protocol):
    """One bounded, stateless strategic inference."""

    def __call__(self, text: str, labels: str, steps: int = 1, *, purpose: str = "inference") -> Json:
        """Return the selected label and usage."""
        ...


class Local:
    """Constrained decoding for a local ChatML instruction model."""

    def __init__(self, path: Path) -> None:
        """Load GGUF weights once and fingerprint them for the trace."""
        from llama_cpp import Llama

        with path.open("rb") as f:
            self.model = hashlib.file_digest(f, "sha256").hexdigest()
        self.net = Llama(model_path=str(path), n_ctx=2048, n_threads=3, n_threads_batch=3, verbose=False)

    def __call__(self, text: str, labels: str, steps: int = 1, *, purpose: str = "inference") -> Json:
        """Score only permitted replies, with a fresh context on every invocation."""
        import numpy as np
        from llama_cpp import LogitsProcessorList

        message = f"<|im_start|>system\n{instruction(steps, purpose)}<|im_end|>\n<|im_start|>user\n{text}<|im_end|>\n<|im_start|>assistant\n"
        allowed = {}
        for letter in labels:
            (token,) = self.net.tokenize(letter.encode(), add_bos=False)
            allowed[letter] = token
        scores = []

        def restrict(_ids: np.ndarray, raw: np.ndarray) -> np.ndarray:
            """Mask tokens outside the action menu before greedy sampling."""
            masked = np.full_like(raw, -np.inf)
            scores.append({})
            for letter, token in allowed.items():
                scores[-1][letter] = float(raw[token])
                masked[token] = raw[token]
            return masked

        self.net.reset()
        response = self.net.create_completion(
            prompt=message,
            temperature=0,
            repeat_penalty=1.0,
            max_tokens=steps,
            logits_processor=LogitsProcessorList([restrict]),
        )
        if len(scores) != steps or not all(math.isfinite(v) for row in scores for v in row.values()):
            raise ValueError("Invalid model logits")
        return {
            "provider": "gguf",
            "model": self.model,
            "label": response["choices"][0]["text"],
            "scores": scores[0] if steps == 1 else scores,
            "prompt_tokens": response["usage"]["prompt_tokens"],
            "completion_tokens": steps,
        }


class Fireworks:
    """Use the repository's Fireworks provider with a fresh context per request."""

    def __init__(self, model: str) -> None:
        """Keep the credential outside the trace."""
        self.model = model
        self.key = os.getenv("FIREWORKS_API_KEY")
        if not self.key or not model.strip():
            raise ValueError("Fireworks model and FIREWORKS_API_KEY required")

    def __call__(self, text: str, labels: str, steps: int = 1, *, purpose: str = "inference") -> Json:
        """Accept only valid labels and retain only token counts from provider metadata."""
        data = {
            "model": self.model,
            "temperature": 0,
            "max_tokens": 8,
            "messages": [
                {"role": "system", "content": instruction(steps, purpose)},
                {"role": "user", "content": text},
            ],
        }
        req = urllib.request.Request(
            "https://api.fireworks.ai/inference/v1/chat/completions",
            data=json.dumps(data).encode(),
            headers={"Content-Type": "application/json", "Authorization": "Bearer " + self.key},
        )
        try:
            with urllib.request.urlopen(req, timeout=30) as f:
                reply = json.loads(f.read(65536))
            label = reply["choices"][0]["message"]["content"].strip()
            usage = reply["usage"]
            counts = {k: usage[k] for k in ("prompt_tokens", "completion_tokens")}
            if (
                len(label) != steps
                or any(c not in labels for c in label)
                or any(type(n) is not int or n < 0 for n in counts.values())
            ):
                raise ValueError
        except (OSError, KeyError, IndexError, AttributeError, TypeError, ValueError) as exc:
            raise ValueError("Invalid or unavailable Fireworks decision") from exc
        return {"provider": "fireworks", "model": self.model, "label": label, **counts}


class Strategy:
    """Keep a bounded decision history for exactly one team."""

    def __init__(self, model: Model, limit: int) -> None:
        """Reserve an independent call budget for this team."""
        if type(limit) is not int or not 1 <= limit <= 32:
            raise ValueError("Expected 1 to 32 calls per team")
        self.model = model
        self.limit = limit
        self.calls = 0
        self.previous: Json | None = None

    def choose(self, view: Json) -> Json:
        """Never substitute a baseline policy for a missing or invalid response."""
        options = plans(view)
        if not options:
            return {"view": view, "decision": {"strategy": "hold", "choices": [], "reason": "no legal move"}}
        if self.calls >= self.limit:
            raise ValueError("Team inference budget exhausted")
        text = prompt(view, self.previous, options)
        labels = "ABCDEFGHIJKLMNOPQRSTUVWXYZ"[: len(options)]
        self.calls += 1
        reply = self.model(text, labels)
        label = reply.get("label")
        if not isinstance(label, str) or len(label) != 1 or label not in labels:
            raise ValueError("Invalid model label")
        decision = options[labels.index(label)] | {"reason": "model selection"}
        self.previous = {"strategy": decision["strategy"], "completed": 0}
        return {
            "view": view,
            "decision": decision,
            "inference": reply
            | {
                "call": self.calls,
                "options": options,
                "prompt_sha256": hashlib.sha256((SYSTEM + "\n" + text).encode()).hexdigest(),
            },
        }

    def confirm(self) -> None:
        """Credit only a validated physical release from the preceding choice."""
        if self.previous is None:
            raise ValueError("Unrequested release")
        self.previous["completed"] += 1


class Recorded:
    """Accept a single recorded label and verify score consistency without an API call."""

    def __init__(self, record: Json) -> None:
        """Supply the evaluator's current receipt for offline replay."""
        self.record = record

    def __call__(self, text: str, labels: str, steps: int = 1, *, purpose: str = "inference") -> Json:
        """Return only the model response fields so replay must reconstruct the request."""
        reply = self.record.get("discovery" if purpose == "discovery" else "inference", {})
        if reply.get("provider") == "gguf":
            scores = reply.get("scores")
            rows = [scores] if steps == 1 else scores
            answer = reply.get("label")
            if (
                not isinstance(rows, list)
                or len(rows) != steps
                or not isinstance(answer, str)
                or len(answer) != steps
                or any(
                    not isinstance(row, dict)
                    or set(row) != set(labels)
                    or any(type(v) not in (int, float) or not math.isfinite(v) for v in row.values())
                    or row.get(letter) != max(row.values())
                    for row, letter in zip(rows, answer, strict=True)
                )
            ):
                raise ValueError("Inconsistent model scores")
        elif reply.get("provider") != "fireworks":
            raise ValueError("Missing provider receipt")
        return {k: v for k, v in reply.items() if k not in {"prompt_sha256", "options", "call"}}
