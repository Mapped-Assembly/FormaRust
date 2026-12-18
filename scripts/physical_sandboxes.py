"""Exercise declarative production orders as physical material-handling tasks."""

from __future__ import annotations

import argparse
import collections
import gzip
import itertools
import json
import math
import os
import random
import runpy
import subprocess
import sys
import urllib.request
import xml.etree.ElementTree as ET
from collections.abc import Callable
from pathlib import Path

from embodied_p8 import EVAL, HERE, Json, digest, save

HOST = runpy.run_path(str(HERE / "run-production.py"))
CELLS = [(x / 1000, z / 1000) for z in (-150, -50, 50, 150) for x in (100, 200, 300)]
LIMIT = 8


def public_order(raw: Json, seed: int) -> Json:
    """Match P0 opaque IDs, keeping the host's fixture name outside the policy."""

    def handle(kind: str, name: str) -> str:
        """Derive a stable typed handle."""
        return digest(f"{seed}:{kind}:{name}".encode())

    def stock(items: Json) -> Json:
        """Rename every resource consistently."""
        return {handle("resource", k): v for k, v in items.items()}

    ops = [
        {
            "id": handle("op", o["id"]),
            "machine": handle("machine", o["machine"]),
            "inputs": stock(o["inputs"]),
            "outputs": stock(o["outputs"]),
            "tools": stock(o.get("tools", {})),
        }
        for o in raw["operations"]
    ]
    return {
        "stock": stock(raw["stock"]),
        "goal": stock(raw["goal"]),
        "state_limit": 256,
        "machines": [handle("machine", k) for k in raw["machines"]],
        "operations": ops[::-1] if seed % 2 else ops,
    }


def build(folder: Path, resources: list[str], seed: int) -> Json:
    """Bind one free body per initial resource unit to the shared XYZ manipulator."""
    if not 0 < len(resources) < len(CELLS):
        raise ValueError("Need one empty staging cell")
    path = folder / "fixture"
    subprocess.run([sys.executable, str(HERE / "prepare-gantry-manipulation.py"), str(path)], check=True)
    names = ["configuration", "machine-package", "observation"]
    config, package, request = [json.loads((path / f"{k}.json").read_text()) for k in names]
    xml = ET.parse(path / "model.xml")
    world = xml.find("worldbody")
    assert world is not None
    for key in ("payload", "destination"):
        world.remove(world.find(f"body[@name='{key}']"))
    scope, scene = request["scope"], request["scene"]
    scope["geoms"] = ["floor", "pad_a", "pad_b"]
    scope["bodies"] = {k: v for k, v in scope["bodies"].items() if k.endswith("jaw")}
    scene["instances"] = [i for i in scene["instances"] if i["id"].endswith("jaw")]
    scene["assets"] = [a for a in scene["assets"] if a["id"].endswith("jaw-asset")]
    parts = {}
    cells = random.Random(seed).sample(CELLS, len(resources))
    for index, ((x, z), resource) in enumerate(zip(cells, resources, strict=True)):
        key = f"unit{index}"
        geom = key + "_geom"
        body = ET.SubElement(world, "body", name=key, pos=f"{x} {-z} .015")
        ET.SubElement(body, "freejoint", name=key + "_joint")
        ET.SubElement(body, "geom", name=geom, type="box", mass=".025", size=".015 .015 .015")
        scope["geoms"].append(geom)
        scope["bodies"][key] = key
        parts[key] = {"geom": geom, "resource": resource, "cell": [x, z]}
        scene["assets"].append(
            {
                "id": key + "-asset",
                "project_revision": None,
                "source_digest": digest(ET.tostring(body)),
                "dimensions_xyz_m": [0.03] * 3,
            }
        )
        scene["instances"].append(
            {
                "id": key,
                "name": key,
                "asset_id": key + "-asset",
                "cloud_version_id": None,
                "parent_id": None,
                "visible": True,
                "transform": {"translation_m": [x, 0.015, z], "rotation_xyz_deg": [0] * 3},
            }
        )
    xml.write(path / "model.xml")
    config["artifacts"][0]["sha256"] = digest((path / "model.xml").read_bytes())
    config["gripper_contact"]["objects"] = list(parts)
    package["actions"][-1]["completion"]["bilateral"]["objects"] = list(parts)
    pin = digest(json.dumps(config, sort_keys=True, separators=(",", ":")).encode())
    request["identity"]["configuration_sha256"] = package["adapter"]["configuration_sha256"] = pin
    for name, obj in zip(names, [config, package, request], strict=True):
        save(path / f"{name}.json", obj)
    return {"parts": parts, "lift_clearance_m": 0.055, "transit_height_m": 0.19, "pin": pin}


def verify(obs: Json, parts: Json, stacks: dict[tuple, list[str]]) -> None:
    """Require an intact, released support chain at every expected location."""
    if collections.Counter(k for stack in stacks.values() for k in stack) != collections.Counter(
        parts.keys()
    ):
        raise ValueError("Body lost or duplicated")
    pairs = {frozenset(p): f for p, f in zip(obs["contact_pairs"], obs["contact_pair_force_n"], strict=True)}
    for (x, z), stack in stacks.items():
        support = "floor"
        for i, key in enumerate(stack):
            obj = obs["objects"][key]
            geom = parts[key]["geom"]
            if not (
                math.dist(HOST["position"](obs, key), [x, 0.015 + 0.03 * i, z]) < 0.005
                and obj["linear_speed_m_s"] < 0.01
                and obj["angular_speed_rad_s"] < 0.1
                and max(obs["gripper_contact_force_n"][key]) < 0.01
                and abs(pairs.get(frozenset((geom, support)), 0) - 0.025 * 9.81 * (len(stack) - i)) < 0.02
            ):
                raise ValueError(f"Unverified placement of {key} on {support}")
            support = geom


class Cell:
    """Generic one-output batches. Combine supported lots or relocate a single lot."""

    def __init__(self, order: Json, job: Json) -> None:
        """Keep provenance and physical cell occupancy outside the agent."""
        self.order = order
        self.parts = job["parts"]
        self.lots = {tuple(v["cell"]): v["resource"] for v in self.parts.values()}
        self.stacks = {tuple(v["cell"]): [k] for k, v in self.parts.items()}
        self.target: tuple = ()

    def measure(self, obs: Json, job: Json) -> tuple[Json, list]:
        """Expose only reconciled resource counts."""
        verify(obs, self.parts, self.stacks)
        if self.stacks.keys() != self.lots.keys():
            raise ValueError("Unaccounted lot")
        return dict(collections.Counter(self.lots.values())), []

    def catalog(self, job: Json, stock: Json) -> Json:
        """Offer the entire unordered capability set on every decision."""
        return dict(self.order, stock=stock)

    def destination(self, obs: Json, job: Json, key: str, occupied: list) -> tuple[str, list, str]:
        """Resolve the measured top of the receiving stack."""
        x, z = self.target
        stack = self.stacks.get(self.target, [])
        if not stack:
            return key, [x, 0.015, z], "floor"
        top = stack[-1]
        p = HOST["position"](obs, top)
        return key, [p[0], p[1] + 0.03, p[2]], self.parts[top]["geom"]

    def batch(self, action: str, transfer: Callable, observe: Callable, session: Json) -> None:
        """Commit output identity only after all constituent moves have receipts."""
        op = next(o for o in self.order["operations"] if o["id"] == action)
        required = collections.Counter(op["inputs"]) + collections.Counter(op["tools"])
        if (
            op["machine"] not in self.order["machines"]
            or sum(op["outputs"].values()) != 1
            or required - collections.Counter(self.lots.values())
        ):
            raise ValueError("Ineligible batch")
        cells = [
            c
            for resource, n in op["inputs"].items()
            for c in [q for q, r in self.lots.items() if r == resource][:n]
        ]
        cells.sort(key=lambda c: -len(self.stacks[c]))
        self.target = cells.pop(0) if len(cells) > 1 else next(c for c in CELLS if c not in self.stacks)
        for source in cells:
            while self.stacks[source]:
                key = self.stacks[source][-1]
                start = len(session["trace"]["timeline"])
                print(f"Transferring {key} to {self.target}", flush=True)
                transfer(key, [])
                self.stacks[source].pop()
                self.stacks.setdefault(self.target, []).append(key)
                samples = [
                    s
                    for e in session["trace"]["timeline"][start:]
                    for s in e["result"].get("recorded_observations", [])
                ]
                check_motion(samples, key, self.parts, self.stacks)
                verify(observe(), self.parts, self.stacks)
                session.setdefault("moves", []).append(
                    {
                        "action": action,
                        "body": key,
                        "source": source,
                        "target": self.target,
                        "revision": observe()["identity"]["runtime_revision"],
                    }
                )
            del self.stacks[source], self.lots[source]
        self.lots[self.target] = next(iter(op["outputs"]))


def check_motion(samples: list[Json], key: str, parts: Json, stacks: dict) -> None:
    """Demand retained lift and continuous released settling evidence per move."""
    if not samples:
        raise ValueError("Missing transfer samples")
    start = HOST["position"](samples[0], key)[1]
    last = None
    retained = best = 0.0
    for s in samples:
        t = s["time_s"]
        if min(s["gripper_contact_force_n"][key]) >= 0.01 and HOST["position"](s, key)[1] >= start + 0.035:
            retained = retained + t - last if last is not None and 0 <= t - last <= 0.021 else 0.0
            last = t
            best = max(best, retained)
        else:
            last = None
    tail = [s for s in samples if s["time_s"] >= samples[-1]["time_s"] - 0.525]
    if best < 0.5 or tail[-1]["time_s"] - tail[0]["time_s"] < 0.499:
        raise ValueError("Insufficient lift or settling")
    if any(not 0 < b["time_s"] - a["time_s"] <= 0.021 for a, b in itertools.pairwise(tail)):
        raise ValueError("Incomplete settling trace")
    for s in tail:
        verify(s, parts, stacks)


def audit_transfers(session: Json, job: Json) -> None:
    """Reconstruct the entire stack ledger from receipts, without the live Cell."""
    parts = job["parts"]
    stacks = {tuple(v["cell"]): [key] for key, v in parts.items()}
    moves = iter(session.get("moves", []))
    initialized = False
    samples: list[Json] = []
    for entry in session["trace"]["timeline"]:
        samples.extend(entry["result"].get("recorded_observations") or [])
        if entry["tool"] != "wait":
            continue
        if not initialized:
            if not samples:
                raise ValueError("Missing initial observation")
            verify(samples[-1], parts, stacks)
            initialized = True
        else:
            move = next(moves, None)
            if not move:
                raise ValueError("Unattributed transfer")
            source, target = tuple(move["source"]), tuple(move["target"])
            if source == target or not stacks.get(source) or stacks[source][-1] != move["body"]:
                raise ValueError("Invalid transfer provenance")
            key = stacks[source].pop()
            stacks.setdefault(target, []).append(key)
            check_motion(samples, key, parts, stacks)
        samples = []
    if not initialized or next(moves, None) or samples:
        raise ValueError("Incomplete evidence ledger")
    verify(session["final_state"]["observation"], parts, stacks)


class ModelPolicy:
    """One optional chat policy. No scene-specific prompt or fallback to a reference route."""

    def __init__(self, model: str, key: str) -> None:
        """Start a cold, bounded session with no cross-world history."""
        self.model = model
        self.key = key
        self.calls = 0

    def __call__(self, order: Json) -> Json:
        """Ask for one operation index, checking applicability again in the physical host."""
        stock = collections.Counter(order["stock"])
        if all(stock[k] == n for k, n in order["goal"].items()):
            return {"status": "complete"}
        if self.calls >= LIMIT:
            return {"status": "action_limit"}
        self.calls += 1
        prompt = (
            "Choose one next batch toward the exact goal quantities. Inputs are consumed, "
            "tools must be reserved separately and remain available. Use only listed machines. "
            "Return only the zero-based integer index into operations. No explanation."
        )
        data = {
            "model": self.model,
            "temperature": 0,
            "max_tokens": 32,
            "messages": [
                {"role": "system", "content": prompt},
                {"role": "user", "content": json.dumps(order, separators=(",", ":"))},
            ],
        }
        request = urllib.request.Request(
            "https://api.fireworks.ai/inference/v1/chat/completions",
            data=json.dumps(data).encode(),
            headers={"Content-Type": "application/json", "Authorization": f"Bearer {self.key}"},
        )
        try:
            with urllib.request.urlopen(request, timeout=30) as response:
                reply = json.load(response)
            index = int(reply["choices"][0]["message"]["content"].strip())
            if not 0 <= index < len(order["operations"]):
                raise ValueError("Invalid index")
        except (OSError, IndexError, KeyError, ValueError, TypeError, AttributeError) as error:
            raise RuntimeError("Model call failed or returned an invalid action") from error
        op = order["operations"][index]
        if (
            op["machine"] not in order["machines"]
            or collections.Counter(op["inputs"]) + collections.Counter(op["tools"]) - stock
        ):
            raise RuntimeError("Model selected unavailable capability")
        expected = stock - collections.Counter(op["inputs"]) + collections.Counter(op["outputs"])
        return {
            "status": "proposed",
            "route": [op["id"]],
            "expected": dict(expected),
            "usage": reply.get("usage"),
        }


def trial(binary: Path, folder: Path, raw: Json, seed: int, model: str | None = None) -> Json:
    """Run a cold episode and replay it against a new native process."""
    if not raw["goal"] or any(
        not op["inputs"] or list(op["outputs"].values()) != [1] for op in raw["operations"]
    ):
        raise ValueError("Only nonempty lots and single-unit outputs are supported")
    if any(type(n) is not int or n <= 0 for n in raw["stock"].values()) or sum(raw["stock"].values()) >= len(
        CELLS
    ):
        raise ValueError("Stock must fit with a free staging cell")
    folder.mkdir(parents=True)
    order = public_order(raw, seed)
    job = build(folder, list(collections.Counter(order["stock"]).elements()), seed)
    cell = Cell(order, job)
    policy = ModelPolicy(model, os.environ["FIREWORKS_API_KEY"]) if model else None
    session = HOST["run"](
        binary,
        folder,
        job,
        measure=cell.measure,
        catalog=cell.catalog,
        destination=cell.destination,
        batch=cell.batch,
        action_limit=LIMIT,
        policy=policy,
    )
    replay = HOST["P8"]["REPLAY"](binary, folder / "fixture", session)
    stock = {}
    end = None
    try:
        samples = EVAL["samples"](session)
        end = samples[-1]["time_s"]
        audit_transfers(session, job)
        stock, _ = cell.measure(samples[-1], job)
    except (ValueError, KeyError, TypeError) as exc:
        session.setdefault("failure", str(exc))
    passed = (
        session["protocol_completed"]
        and not session.get("failure")
        and not session.get("final_error")
        and replay["passed"]
        and all(stock.get(k) == v for k, v in order["goal"].items())
    )
    with gzip.open(folder / "session.json.gz", "wt", compresslevel=1) as stream:
        json.dump(session, stream, allow_nan=False)
    report = {
        "seed": seed,
        "policy": model or "plan-production",
        "calls": policy.calls if policy else 0,
        "passed": passed,
        "failure": session.get("failure"),
        "replay": replay,
        "job": job,
        "transfers": session.get("moves", []),
        "time_s": end,
        "order_sha256": digest(json.dumps(raw, sort_keys=True).encode()),
        "policy_host_sha256": digest(binary.read_bytes()),
        "runner_sha256": digest(Path(__file__).read_bytes()),
        "evidence_sha256": digest((folder / "session.json.gz").read_bytes()),
        "actions": sum(d["decision"]["status"] == "proposed" for d in session["decisions"][:LIMIT]),
        "final": [{"cell": c, "resource": r, "bodies": cell.stacks.get(c, [])} for c, r in cell.lots.items()],
    }
    save(folder / "report.json", report)
    print(
        json.dumps(
            {
                "path": str(folder),
                "passed": passed,
                "moves": len(report["transfers"]),
                "failure": report["failure"],
                "replay": replay["passed"],
            }
        ),
        flush=True,
    )
    return report


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("orders", nargs="+", type=Path)
    parser.add_argument("--seed", type=int, default=0)
    parser.add_argument("--fireworks-model", help="Opt in to paid inference, up to 8 calls per order")
    args = parser.parse_args()
    if args.fireworks_model and not os.getenv("FIREWORKS_API_KEY"):
        parser.error("--fireworks-model requires FIREWORKS_API_KEY")
    results = [
        trial(
            args.binary.resolve(),
            args.output / path.stem,
            json.loads(path.read_text()),
            args.seed,
            args.fireworks_model,
        )
        for path in args.orders
    ]
    if not all(r["passed"] for r in results):
        sys.exit(1)
