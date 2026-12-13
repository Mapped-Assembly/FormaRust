"""Join independent SO-101 trial evidence and measured tool timing without inference."""

from __future__ import annotations

import gzip
import hashlib
import importlib.util
import json
from pathlib import Path
from types import ModuleType
from typing import Any

Json = dict[str, Any]


def module(filename: str) -> ModuleType:
    """Load a sibling script with a hyphenated name."""
    spec = importlib.util.spec_from_file_location(filename, Path(__file__).with_name(filename))
    if not spec or not spec.loader:
        raise ImportError(filename)
    result = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(result)
    return result


evaluator = module("evaluate-embodied-session.py")
report = module("report-embodied-p56.py")
runner = module("run-embodied-p5.py")


def digest(data: bytes) -> str:
    """Identify exact bytes, including uncompressed session data."""
    return hashlib.sha256(data).hexdigest()


def events(session: Json) -> list[Json]:
    """Keep every call in recorded order, including reads sharing an instant."""
    cursor = session["initial"]["observation"]["time_s"]
    rows = []
    for index, entry in enumerate(session["trace"]["timeline"]):
        result = entry.get("result")
        value = result if isinstance(result, dict) else {}
        command = entry.get("command") or {}
        receipt = value.get("receipt") or {}
        samples = list(value.get("recorded_observations") or [])
        if isinstance(value.get("observation"), dict):
            samples.append(value["observation"])
        end = samples[-1]["time_s"] if samples else cursor
        status = "error" if entry.get("error") else receipt.get("status") or value.get("status")
        rows.append(
            dict(
                index=index,
                tool=entry.get("tool", "protocol"),
                action=(command.get("action") or {}).get("action_id"),
                status=status or ("returned" if result is not None else "unknown"),
                start=cursor,
                end=end,
                samples=len(samples),
            )
        )
        cursor = end
    return rows


def trial(folder: Path, fixture: Path) -> tuple[Json, list[Json]]:
    """Re-score a completed recording, checking fixture bytes and provenance first."""
    seed = int(folder.name)
    suite = folder.parent
    root = suite.parent
    archive = root / "recording-archive.json"
    raw = folder / "session.stdout"
    data = (
        raw.read_bytes()
        if raw.exists()
        else gzip.decompress((folder / "session.stdout.gz").read_bytes())
    )
    session = json.loads(data)
    spec = report.load(folder / "scenario.json")
    goal = report.load(folder / "goal.json")
    if (
        spec != runner.scenario(seed)
        or goal != runner.goal(spec)
        or session["objective"].strip() != spec["objective"].strip()
    ):
        raise ValueError("Scenario, objective or scoring goal changed")
    if archive.exists():
        key = f"{suite.name}/{seed}/session.stdout.gz"
        if digest(data) != report.load(archive)[key]["uncompressed_sha256"]:
            raise ValueError("Session digest mismatch")
        arm = suite.name.removeprefix("live-")
        prepared = root / "prepared" / arm / "summary.json"
        frozen = report.load(root / "freeze.json")
        if digest(prepared.read_bytes()) != frozen["prepared_summaries"][arm]:
            raise ValueError("Prepared suite changed")
        rows = report.load(prepared)["trials"]
        if session["trace"].get("inference_budget"):
            frozen = report.load(root / "budget-agent-freeze.json")
    else:
        frozen = report.load(suite / "manifest.json")
        rows = report.load(suite / "summary.json")["trials"]
    row = next(r for r in rows if r["seed"] == seed)
    if not archive.exists() and row["session_sha256"] != digest(data):
        raise ValueError("Session digest mismatch")
    expected = row["fixture_sha256"]
    actual = {
        p.relative_to(fixture).as_posix(): digest(p.read_bytes())
        for p in fixture.rglob("*")
        if p.is_file()
    }
    if actual != expected:
        raise ValueError("Fixture does not match recorded hashes")
    observation = session["initial"]["observation"]
    if observation["identity"] != report.load(fixture / "observation.json")["identity"]:
        raise ValueError("Session identity differs from fixture")
    evaluation = evaluator.evaluate(session, goal)
    saved = folder / "post-interrupt-evaluation.json"
    if evaluation != report.load(saved if saved.exists() else folder / "evaluation.json"):
        raise ValueError("Independent evaluation differs from saved result")
    if archive.exists():
        # The monitor includes interrupted attempts omitted from individual status files.
        archived = report.load(suite / "cohort-summary.json")["trials"]
        row = next(r for r in archived if r["seed"] == seed)
    summary = report.measure(folder, row, evaluator)
    summary["recorded_replay_passed"] = summary.pop("replay_passed")
    summary["usage_complete"] = summary["reported_responses"] == summary["inference_requests"]
    if not session.get("usage"):
        summary["tokens"] = None
        summary["estimated_cost_usd"] = None
    summary.update(
        schema="forma.embodied-playback/v1",
        session_sha256=digest(data),
        scene_id=observation["scene_id"],
        identity=observation["identity"],
        objective=session["objective"].strip(),
        model=session["model"],
        reported_models=sorted({u["model"] for u in session.get("usage", [])}),
        source={k: frozen.get(k) for k in ("source_commit", "agent_sha256", "binary_sha256")},
        model_sha256=actual["model.xml"],
        evaluation=evaluation,
        final_state_available=session.get("final_state") is not None,
        timeline=events(session),
    )
    return summary, evaluator.samples(session)
