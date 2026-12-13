"""Run P9 transfer cases with native replay and optional budgeted Goose inference."""

from __future__ import annotations

import argparse
import gzip
import json
import math
import os
import runpy
import shutil
import subprocess
import sys
import xml.etree.ElementTree as ET
from pathlib import Path

from embodied_p8 import EVAL, FAMILIES, HERE, Json, digest, prepare, save, score
from p8_baseline import reference

P8 = runpy.run_path(str(HERE / "run-embodied-p8.py"))
ARM = {9301: (5101, (0.209, 0.022), (0.212, -0.095)), 9302: (5102, (0.224, 0.031), (0.197, -0.101))}


def prepare_arm(source: Path, folder: Path, seed: int) -> None:
    """Relocate the free part and bin in a pinned SO-101 package before startup."""
    original, start, end = ARM[seed]
    shutil.copytree(source / str(original), folder)
    scene = json.loads((folder / "scenario.json").read_text())
    scene.update(seed=seed, object_xy=start, target_xy=end)
    save(folder / "scenario.json", scene)
    shutil.copyfile(folder / "objective.txt", folder / "role-0.txt")
    fixture = folder / "fixture"
    model = fixture / "model.xml"
    tree = ET.parse(model)
    for name, xy in [(scene["object_id"], start), ("target_zone", end)]:
        body = tree.find(f".//body[@name='{name}']")
        if body is None:
            raise ValueError(name)
        body.set("pos", " ".join([*map(str, xy), body.attrib["pos"].split()[2]]))
    tree.write(model, encoding="unicode")
    config, package, obs = [
        json.loads((fixture / f"{key}.json").read_text())
        for key in ("configuration", "machine-package", "observation")
    ]
    next(a for a in config["artifacts"] if a["path"] == "model.xml")["sha256"] = digest(model.read_bytes())
    pin = digest(json.dumps(config, sort_keys=True, separators=(",", ":")).encode())
    obs["identity"]["configuration_sha256"] = package["adapter"]["configuration_sha256"] = pin
    for asset in obs["scene"]["assets"]:
        asset["source_digest"] = digest((asset["id"].removesuffix("-asset") + pin).encode())
    for key, data in zip(
        ("configuration", "machine-package", "observation"), (config, package, obs), strict=True
    ):
        save(fixture / f"{key}.json", data)


def record(binary: Path, folder: Path, session: Json, row: Json) -> None:
    """Archive before scoring, including terminal trials with withheld final feedback."""
    raw = json.dumps(session, allow_nan=False).encode()
    (folder / (row["mode"] + ".json.gz")).write_bytes(gzip.compress(raw, compresslevel=1, mtime=0))
    row["session_sha256"] = digest(raw)
    row["final_state_available"] = bool((session.get("final_state") or {}).get("observation"))
    row["inference_budget"] = session["trace"].get("inference_budget")
    row["reported_tokens"] = session["trace"].get("reported_tokens")
    row["last_sample_s"] = EVAL["samples"](session)[-1]["time_s"]
    row["replay"] = P8["REPLAY"](binary, folder / "fixture", session)
    if row["family"] == "so101":
        result = EVAL["evaluate"](session, json.loads((folder / "goal.json").read_text()))
    else:
        result = score(session, json.loads((folder / "rubric.json").read_text()))
    row.update(evaluation=result, status="scored", passed=result["passed"] and row["replay"]["passed"])


def main() -> None:
    """Freeze all inputs before any inference and keep failed attempts in the denominator."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--agent", type=Path)
    parser.add_argument("--usd-per-case", type=float)
    args = parser.parse_args()
    if (args.agent or args.usd_per_case is not None) and not (
        args.agent
        and args.agent.is_file()
        and args.usd_per_case
        and math.isfinite(args.usd_per_case)
        and args.usd_per_case > 0
        and os.environ.get("OPENAI_API_KEY")
        and os.environ.get("FORMA_REASONING_MODEL") == "gpt-5.5"
    ):
        parser.error("Live mode requires a Goose binary, gpt-5.5, a credential and a positive allocation")
    root = args.output.resolve()
    root.mkdir(parents=True, exist_ok=False)
    subprocess.run(
        [sys.executable, str(HERE / "prepare-embodied-p56.py"), str(root / "source")], check=True
    )
    for seed in ARM:
        prepare_arm(root / "source/A", root / "so101" / str(seed), seed)
    cases = {f"so101/{seed}": (seed, "so101") for seed in ARM}
    for seed in (9201, 9202):
        for family in (*FAMILIES, "team_stack"):
            key = f"{seed}-{family}"
            prepare(root / key, seed, family)
            cases[key] = (seed, family)
    modes = ["reference", "goose"] if args.agent else ["reference"]
    rows = [
        {"case": key, "seed": seed, "family": family, "mode": mode, "status": "pending", "passed": False}
        for mode in modes
        for key, (seed, family) in cases.items()
    ]
    pins = {
        key: {
            str(p.relative_to(root / key)): digest(p.read_bytes())
            for p in sorted((root / key).rglob("*"))
            if p.is_file()
        }
        for key in cases
    }
    save(
        root / "freeze.json",
        {
            "files": pins,
            "native": digest(args.binary.read_bytes()),
            "agent": digest(args.agent.read_bytes()) if args.agent else None,
            "usd_per_case": args.usd_per_case,
        },
    )
    save(root / "summary.json", rows)
    subprocess.run(
        [
            sys.executable,
            str(HERE / "verify-embodied-p5-feasibility.py"),
            str(args.binary),
            str(root / "so101"),
            str(root / "arm-reference"),
        ],
        check=True,
        timeout=300,
    )
    for row in rows:
        folder = root / row["case"]
        row["status"] = "running"
        save(root / "summary.json", rows)
        for name, pin in pins[row["case"]].items():
            if digest((folder / name).read_bytes()) != pin:
                raise ValueError(f"Changed input {name}")
        try:
            arm = row["family"] == "so101"
            spec = {"team": False} if arm else json.loads((folder / "rubric.json").read_text())
            if row["mode"] == "goose":
                session = P8["live"](args, folder, spec)
            elif arm:
                session = json.loads(
                    (root / "arm-reference" / str(row["seed"]) / "session.json").read_text()
                )
            else:
                session = reference(args.binary, folder / "fixture", spec)
            record(args.binary, folder, session, row)
        except (ValueError, KeyError, TypeError, RuntimeError, OSError) as exc:
            row.update(status="error", error=str(exc))
        save(root / "summary.json", rows)
        print(row["case"], row["mode"], row["passed"], row.get("error", ""), flush=True)
        if row["status"] == "error" or not row["replay"]["passed"]:
            raise SystemExit("Harness failure. Remaining cases preserved as pending.")
    if any(not r["passed"] and r["mode"] == "reference" for r in rows):
        raise SystemExit("Reference failures recorded")


if __name__ == "__main__":
    main()
