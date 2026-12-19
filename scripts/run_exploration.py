"""Cold-start discovery of physical actuator effects through reversible pulses."""

from __future__ import annotations

import argparse
import csv
import gzip
import io
import json
import math
import subprocess
import time
import xml.etree.ElementTree as ET
from collections.abc import Callable, Iterator
from concurrent.futures import ProcessPoolExecutor
from functools import lru_cache
from itertools import permutations
from pathlib import Path
from tempfile import TemporaryDirectory

from embodied_p8 import Json, digest, save
from exploration_policy import LIMIT, choose
from physical_sandboxes import HOST
from run_heldout import ROOT, Witness, fingerprint
from servo_assembly import prepare, validate
from team_llm import Local, Model, Recorded
from team_objectives import Coordinator

CELLS = ROOT / "fixtures/exploration"
FREEZE = json.loads((CELLS / "freeze.json").read_text())
ORDERS = list(permutations(range(3)))


def verify() -> Json:
    """Check policy and independently sealed physical cells before inference."""
    if FREEZE["actions"] != LIMIT or FREEZE["calls"] != 2 or FREEZE["permutations"] != len(ORDERS):
        raise ValueError("Changed experiment settings")
    for path, expected in FREEZE["policy"].items():
        if digest((ROOT / path).read_bytes()) != expected:
            raise ValueError(f"Changed policy: {path}")
    seals = json.loads((CELLS / "commitments.json").read_text())
    if len(seals) != 3 or any(fingerprint(CELLS / name) != seal for name, seal in seals.items()):
        raise ValueError("Changed environment")
    return seals


def package(cell: Path, folder: Path) -> Json:
    """Compile two controller ranges on each real axis. Both retract and check return."""
    spec = json.loads((cell / "cell.json").read_text())
    bodies = {
        b.get("name"): list(map(float, b.attrib["pos"].split()))
        for b in ET.parse(cell / "cell.xml").findall("worldbody/body")
    }
    ops = spec["capabilities"]
    if len(ops) != 3 or any(len({o[k] for o in ops}) != 3 for k in ("axis", "tip", "body")):
        raise ValueError("Expected three independent drives")
    variants = {}
    for op in ops:
        if not 0 < op["probe"] < op["stroke"] <= spec["axes"][op["axis"]][0]:
            raise ValueError("Invalid stroke range")
        body = op["body"]
        rest = [
            [f"body:{body}:{axis}_mm", 1000 * v - 0.3, 1000 * v + 0.3]
            for axis, v in zip("xyz", bodies[body], strict=True)
        ]
        for kind in ("probe", "work"):
            prefix = op["axis"] + "-" + kind
            variants[prefix] = op | {"action_prefix": prefix, "after": rest}
            if kind == "probe":
                variants[prefix].update(stroke=op["probe"], during=[[*op["contact"], 0.1]])
    prepare(cell, folder, spec | {"capabilities": list(variants.values())})
    return variants


def position(obs: Json, key: str) -> list[float]:
    """Read scene-frame observations in the MJCF millimeter basis."""
    x, y, z = obs["objects"][key]["body_origin_scene_m"]
    return [round(v * 1000, 5) for v in (x, -z, y)]


def opening(cell: Path, obs: Json, index: int, reverse: bool) -> tuple[Json, Json, Json]:
    """Separate public poses and ordered targets from private actuator bindings."""
    ops = json.loads((cell / "cell.json").read_text())["capabilities"]
    goals = json.loads((cell / "scenario.json").read_text())["goals"]
    if len(goals) != 3 or goals[0] != goals[2] or goals[0]["body"] == goals[1]["body"]:
        raise ValueError("Expected a repeated work target")
    bindings = {f"c{i}": ops[j] for i, j in enumerate(ORDERS[index])}
    names = sorted(o["body"] for o in ops)
    bodies = {f"r{i}": name for i, name in enumerate(names)}
    aliases = {v: k for k, v in bodies.items()}
    start = {k: position(obs, name) for k, name in bodies.items()}
    targets = [{"object": aliases[g["body"]], "at": g["at"]} for g in goals]
    if reverse:
        goal = targets[0]
        goal["at"] = [2 * x - y for x, y in zip(start[goal["object"]], goal["at"], strict=True)]
    view = {
        "positions": start,
        "controls": {k: position(obs, o["tip"]) for k, o in bindings.items()},
        "goals": targets,
    }
    return view, bindings, bodies


def stroke(
    call: Callable[[Json], Json],
    timeline: list[Json],
    obs: Json,
    sample: Json,
    bodies: Json,
    prefix: str,
    op: Json,
) -> Json:
    """Dispatch and record one guarded press and release in the current native session."""
    for phase, stage in (("during", "held"), ("after", "released")):
        ident = obs["identity"]
        command = {
            "op": "dispatch",
            "record_observations": True,
            "action": {
                "action_id": prefix + "-" + phase,
                "request_id": f"run-{len(timeline)}",
                "parameters": {},
                "epoch": ident["epoch"],
                "expected_revision": ident["runtime_revision"],
            },
        }
        result = call(command)
        validate(result, op, phase)
        timeline.append({"command": command, "result": result, "tool": "dispatch"})
        obs = result["observation"]
        sample[stage] = {k: position(obs, name) for k, name in bodies.items()}
    return obs


def execute(
    cell: Path,
    variants: Json,
    index: int,
    reverse: bool,
    model: Model,
    call: Callable[[Json], Json],
    recorded: list[Json] | None = None,
) -> Json:
    """Run the same decisions against live or archived receipts, with no physical shortcuts."""
    team = Coordinator(model, FREEZE["calls"], [], 0)
    initial = call({"op": "observe"})
    obs = initial["observation"]
    view, bindings, bodies = opening(cell, obs, index, reverse)
    timeline = []
    history = []
    decisions = []
    work = []
    for i in range(LIMIT + 1):
        if isinstance(model, Recorded):
            if not recorded or i >= len(recorded):
                raise ValueError("Missing decision")
            model.record = recorded[i]
        action = choose(view, history, team)
        decisions.append(action)
        if action["status"] != "proposed":
            break
        if i == LIMIT:
            raise ValueError("Exceeded experiment budget")
        control = action["control"]
        prefix = bindings[control]["axis"] + "-" + action["kind"]
        op = variants[prefix]
        sample = {
            "action": action,
            "before": {k: position(obs, name) for k, name in bodies.items()},
        }
        obs = stroke(call, timeline, obs, sample, bodies, prefix, op)
        history.append(sample)
        if any(math.dist(sample["released"][k], point) > 0.5 for k, point in view["positions"].items()):
            raise ValueError("Residual motion")
        if action["kind"] == "work":
            target = view["goals"][len(work)]
            work.append(
                all(
                    math.dist(
                        point,
                        target["at"] if k == target["object"] else view["positions"][k],
                    )
                    <= 0.5
                    for k, point in sample["held"].items()
                )
            )
    final = call({"op": "observe"})
    if (action["status"] == "complete") != (len(work) == len(view["goals"]) and all(work)):
        raise ValueError("Goal differs from measured work")
    if recorded is not None and recorded != decisions:
        raise ValueError("Decision drift")
    return {
        "initial": initial,
        "trace": {"timeline": timeline},
        "final_state": final,
        "view": view,
        "history": history,
        "decisions": decisions,
        "status": action["status"],
    }


def native(cell: Path, folder: Path, binary: Path, index: int, reverse: bool, model: Model) -> Json:
    """Drive one continuous native workcell and replay every command independently."""
    fixture = folder / "fixture"
    variants = package(cell, fixture)
    return run_native(
        folder,
        binary,
        lambda call: execute(cell, variants, index, reverse, model, call),
    )


def run_native(folder: Path, binary: Path, interact: Callable[[Callable[[Json], Json]], Json]) -> Json:
    """Run and independently replay a prepared machine package."""
    fixture = folder / "fixture"
    cmd = [
        str(binary),
        "interactive",
        str(fixture / "machine-package.json"),
        str(fixture / "observation.json"),
    ]
    with subprocess.Popen(cmd, stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True) as child:
        try:
            assert child.stdout and child.stdin
            if not json.loads(child.stdout.readline())["ready"]:
                raise RuntimeError("Native runtime not ready")

            def call(command: Json) -> Json:
                """Request fresh measured state at the current revision."""
                child.stdin.write(json.dumps(command) + "\n")
                child.stdin.flush()
                response = json.loads(child.stdout.readline())
                if not response["ok"]:
                    raise RuntimeError(response["error"])
                return response["result"]

            session = interact(call)
        finally:
            child.kill()
    session["replay"] = HOST["P8"]["REPLAY"](binary, fixture, session)
    if not session["replay"]["passed"]:
        raise ValueError("Native replay failed")
    with gzip.open(folder / "session.json.gz", "wt", compresslevel=1) as stream:
        json.dump(session, stream, allow_nan=False)
    return session


@lru_cache(maxsize=1)
def weights(path: Path) -> Local:
    """Keep only a weight mapping per worker. Each inference resets the model context."""
    model = Local(path)
    if model.model != FREEZE["weights"]:
        raise ValueError("Wrong model weights")
    return model


def cases(seals: Json) -> Iterator[tuple[str, int, bool]]:
    """Cross every control permutation with one task and add one reversed goal per cell."""
    for name in seals:
        for index in range(len(ORDERS)):
            yield name, index, False
        yield name, 0, True


def trial(root: Path, binary: Path, gguf: Path | None, name: str, index: int, reverse: bool) -> None:
    """Start a fresh session without any learned effects carried between cases."""
    dest = root / f"{name}-{index}-{int(reverse)}"
    start = time.monotonic()
    if gguf is None:
        model = Witness(["A"] * FREEZE["calls"])
    else:
        model = weights(gguf)
        model.net.reset()
    session = native(CELLS / name, dest, binary, index, reverse, model)
    save(dest / "wall.json", time.monotonic() - start)
    print(dest.name, session["status"], flush=True)


def reconstruct(
    cell: Path,
    dest: Path,
    index: int,
    reverse: bool,
    session: Json,
    first: bool = False,
) -> Json:
    """Regenerate the native package and replay model decisions from the measured trace."""
    with TemporaryDirectory() as tmp:
        folder = Path(tmp) / "fixture"
        variants = package(cell, folder)
        if any(p.read_bytes() != (dest / "fixture" / p.name).read_bytes() for p in folder.iterdir()):
            raise ValueError("Native fixture drift")
    provider = Witness(["A"] * FREEZE["calls"]) if first else Recorded({})
    return audit_session(
        session,
        lambda receive: execute(cell, variants, index, reverse, provider, receive, session["decisions"]),
    )


def audit_session(session: Json, interact: Callable[[Callable[[Json], Json]], Json]) -> Json:
    """Reconstruct the entire session command by command from archived receipts."""
    events = iter(
        [
            {"command": {"op": "observe"}, "result": session["initial"]},
            *session["trace"]["timeline"],
            {"command": {"op": "observe"}, "result": session["final_state"]},
        ]
    )

    def receive(command: Json) -> Json:
        """Match every command before exposing its recorded state."""
        row = next(events, None)
        if not row or row["command"] != command:
            raise ValueError("Unexpected native command")
        return row["result"]

    expected = interact(receive)
    replay = session["replay"]
    if (
        next(events, None)
        or not replay["passed"]
        or replay["provider_calls"] != 0
        or replay["commands_replayed"] != 2 + len(expected["trace"]["timeline"])
        or expected | {"replay": replay} != session
    ):
        raise ValueError("Invalid replay or changed evidence")
    return expected


def evaluate(root: Path, name: str, index: int, reverse: bool, first: bool = False) -> Json:
    """Score experimental evidence and reuse separately from task success."""
    dest = root / f"{name}-{index}-{int(reverse)}"
    with gzip.open(dest / "session.json.gz", "rt") as stream:
        session = json.load(stream)
    expected = reconstruct(CELLS / name, dest, index, reverse, session, first)
    probes = []
    work = []
    tokens = 0
    calls = 0
    for sample in expected["history"]:
        action = sample["action"]
        key = action["control"]
        if "inference" in action and not first:
            reply = action["inference"]
            if reply["provider"] != "gguf" or reply["model"] != FREEZE["weights"]:
                raise ValueError("Wrong inference provider")
            calls += 1
            tokens += reply["prompt_tokens"] + reply["completion_tokens"]
        if action["kind"] == "probe":
            if key in probes:
                raise ValueError("Repeated experiment")
            probes.append(key)
        else:
            if key not in probes:
                raise ValueError("Work without evidence")
            work.append(key)
    if reverse:
        passed = expected["status"] == "unresolved" and not work and len(probes) == 3
    else:
        passed = expected["status"] == "complete" and len(work) == 3 and work[0] == work[2] != work[1]
    return {
        "cell": name,
        "permutation": index,
        "reverse": reverse,
        "passed": passed,
        "status": expected["status"],
        "probes": " ".join(probes),
        "work": " ".join(work),
        "first_hit": bool(work and probes[0] == work[0]),
        "calls": calls,
        "tokens": tokens,
        "commands": session["replay"]["commands_replayed"],
        "sim_seconds": round(expected["final_state"]["observation"]["time_s"], 6),
        "wall_seconds": round(json.loads((dest / "wall.json").read_text()), 3),
    }


def preflight(root: Path, binary: Path, seals: Json) -> None:
    """Use fixed probe order to exercise every tool without model weights."""
    for name in seals:
        for reverse in (False, True):
            session = native(
                CELLS / name,
                root / f"{name}-{int(reverse)}",
                binary,
                0,
                reverse,
                Witness(["A"] * FREEZE["calls"]),
            )
            if session["status"] != ("unresolved" if reverse else "complete"):
                raise ValueError("Physical witness failed")


def measurements(rows: list[Json]) -> str:
    """Keep probe and work sequences in separate columns for direct comparisons."""
    stream = io.StringIO()
    writer = csv.DictWriter(stream, fieldnames=list(rows[0]), lineterminator="\n")
    writer.writeheader()
    writer.writerows(rows)
    return stream.getvalue()


def summarize(root: Path, seals: Json, audit: bool, first: bool = False) -> None:
    """Reconstruct all scores and compare the full stored table in audit mode."""
    rows = [evaluate(root, *case, first=first) for case in cases(seals)]
    summary = {
        "selection": "first" if first else "gguf",
        "freeze": FREEZE,
        "commitments": seals,
        "trials": rows,
    }
    if audit:
        if json.loads((root / "summary.json").read_text()) != summary or (
            root / "results.csv"
        ).read_text() != measurements(rows):
            raise ValueError("Changed results")
    else:
        save(root / "summary.json", summary)
        (root / "results.csv").write_text(measurements(rows))
    for name in seals:
        for reverse in (False, True):
            group = [r for r in rows if r["cell"] == name and r["reverse"] == reverse]
            print(
                name,
                "control" if reverse else "work",
                sum(r["passed"] for r in group),
                "/",
                len(group),
            )


def main() -> None:
    """Run native discovery or audit previously archived measurements."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    parser.add_argument("--binary", type=Path, default=Path("target/release/forma-service"))
    parser.add_argument("--jobs", type=int, default=1)
    group = parser.add_mutually_exclusive_group(required=True)
    group.add_argument("--preflight", action="store_true")
    group.add_argument("--gguf", type=Path)
    group.add_argument("--first", action="store_true", help="Always try the first untested control")
    group.add_argument("--audit", action="store_true")
    args = parser.parse_args()
    root = args.output.resolve()
    seals = verify()
    if not args.audit:
        root.mkdir(parents=True, exist_ok=False)
        binary = args.binary.resolve()
        if args.preflight:
            preflight(root, binary, seals)
            return
        with ProcessPoolExecutor(max_workers=args.jobs) as pool:
            tasks = [
                pool.submit(
                    trial,
                    root,
                    binary,
                    args.gguf.resolve() if args.gguf else None,
                    *case,
                )
                for case in cases(seals)
            ]
            for task in tasks:
                task.result()
    first = (
        json.loads((root / "summary.json").read_text())["selection"] == "first" if args.audit else args.first
    )
    summarize(root, seals, args.audit, first)


if __name__ == "__main__":
    main()
