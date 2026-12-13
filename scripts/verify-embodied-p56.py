"""Run independent P5 reference attempts and replay all recordings, without inference."""
import argparse
import json
from pathlib import Path
import subprocess
import sys


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("binary", type=Path)
    p.add_argument("suite", type=Path)
    p.add_argument("output", type=Path)
    p.add_argument("--seed", type=int)
    p.add_argument("--align-yaw", type=float, default=0)
    p.add_argument("--min-seed", type=int)
    p.add_argument("--audit-only", action="store_true", help="Audit existing recordings after an interrupted wrapper")
    a = p.parse_args()
    scripts = Path(__file__).resolve().parent
    a.output.mkdir(parents=True, exist_ok=a.audit_only)
    suite = a.suite.resolve()
    if a.min_seed is not None:
        suite = a.output.resolve() / "input"
        suite.mkdir()
        for seed in range(a.min_seed, 5113):
            (suite / str(seed)).symlink_to((a.suite / str(seed)).resolve(), target_is_directory=True)
    command = [sys.executable, str(scripts / "verify-embodied-p5-feasibility.py"),
               str(a.binary.resolve()), str(suite), str(a.output / "attempt"),
               "--align-yaw", str(a.align_yaw)]
    if a.seed is not None:
        command += ["--seed", str(a.seed)]
    result = None
    if not a.audit_only:
        with (a.output / "reference.stdout").open("w") as out, (a.output / "reference.stderr").open("w") as err:
            result = subprocess.run(command, stdout=out, stderr=err, timeout=1800)
    rows = []
    for folder in sorted((a.output / "attempt").iterdir()):
        if not (folder / "session.json").exists():
            continue
        fixture = a.suite / folder.name / "fixture"
        # Re-evaluate through the CLI separately from the reference's in-process evaluator.
        for name, command in [
            ("evaluate", [sys.executable, str(scripts / "evaluate-embodied-session.py"),
                          str(folder / "session.json"), str(a.suite / folder.name / "goal.json"),
                          str(folder / "independent-evaluation.json")]),
            ("replay", [sys.executable, str(scripts / "replay-embodied-session.py"),
                        str(a.binary.resolve()), str(fixture.resolve()), str(folder / "session.json"),
                        str(folder / "replay.json")]),
        ]:
            with (folder / (name + ".stdout")).open("w") as out, (folder / (name + ".stderr")).open("w") as err:
                run = subprocess.run(command, stdout=out, stderr=err, timeout=300)
            (folder / (name + ".status.json")).write_text(json.dumps(dict(exit_code=run.returncode)))
        evaluation = json.loads((folder / "independent-evaluation.json").read_text())
        replay = json.loads((folder / "replay.json").read_text())
        rows.append(dict(seed=int(folder.name), physical_passed=evaluation["passed"], replay_passed=replay["passed"]))
    (a.output / "summary.json").write_text(json.dumps(dict(reference_exit_code=result.returncode if result else None,
        audit_only=a.audit_only, trials=rows), indent=2) + "\n")
    print(json.dumps(rows), flush=True)


if __name__ == "__main__":
    main()
