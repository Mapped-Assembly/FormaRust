"""Gate and run the two frozen P5.6 cohorts through the existing P5 runner."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys


def save(path, value):
    path.write_text(json.dumps(value, indent=2) + "\n")


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("root", type=Path)
    p.add_argument("binary", type=Path)
    p.add_argument("agent", type=Path)
    p.add_argument("--freeze-only", action="store_true")
    p.add_argument("--allow-live-inference", action="store_true")
    p.add_argument("--approved-total-usd", type=float)
    a = p.parse_args()
    a.root, a.binary, a.agent = (x.resolve() for x in (a.root, a.binary, a.agent))
    scripts = Path(__file__).resolve().parent
    freeze = a.root / "freeze.json"
    if a.freeze_only:
        if freeze.exists():
            p.error("Freeze already exists; do not overwrite")
        accepted = {}
        for experiment in ("A", "B"):
            accepted[experiment] = {}
            prepared = json.loads((a.root / "prepared" / experiment / "summary.json").read_text())
            hashes = {row["seed"]: row["fixture_sha256"] for row in prepared["trials"]}
            for seed in range(5101, 5113):
                candidates = sorted((a.root / "references").glob(f"{experiment}-*/attempt/{seed}"))
                for candidate in candidates:
                    if not all((candidate / name).is_file() for name in
                               ("independent-evaluation.json", "replay.json", "provenance.json")):
                        continue  # Retain interrupted attempts, but never accept them as proof.
                    evaluation = json.loads((candidate / "independent-evaluation.json").read_text())
                    replay = json.loads((candidate / "replay.json").read_text())
                    provenance = json.loads((candidate / "provenance.json").read_text())
                    if evaluation["passed"] and replay["passed"] and provenance["fixture_sha256"] == hashes[seed]:
                        accepted[experiment][str(seed)] = candidate.relative_to(a.root).as_posix()
                        break
                if str(seed) not in accepted[experiment]:
                    p.error(f"No independently evaluated and replayed feasibility for {experiment}/{seed}")
        for experiment in accepted:
            dest = a.root / "feasibility" / experiment
            dest.mkdir(parents=True, exist_ok=False)
            for seed, source in accepted[experiment].items():
                (dest / seed).mkdir()
                for name in ("evaluation.json", "provenance.json"):
                    shutil.copyfile(a.root / source / name, dest / seed / name)
        save(freeze, dict(accepted_references=accepted, binary_sha256=sha(a.binary),
             agent_sha256=sha(a.agent), source_commit=subprocess.check_output(
                 ["git", "rev-parse", "HEAD"], text=True).strip(),
             prepared_summaries={e: sha(a.root / "prepared" / e / "summary.json") for e in ("A", "B")},
             model="gpt-5.5", approved_total_usd=15))
        return
    if not a.allow_live_inference or a.approved_total_usd != 15:
        p.error("Requires explicit approved USD 15 combined live allocation")
    frozen = json.loads(freeze.read_text())
    assert frozen["binary_sha256"] == sha(a.binary)
    assert frozen["agent_sha256"] == sha(a.agent)
    assert os.environ.get("OPENAI_API_KEY")
    os.environ["FORMA_REASONING_MODEL"] = "gpt-5.5"
    spent = 0
    runs = []
    # Never resume by rerunning an existing output or guessing unreported spend.
    assert not any((a.root / f"live-{e}").exists() for e in ("A", "B"))
    for experiment in ("A", "B"):
        assert frozen["prepared_summaries"][experiment] == sha(a.root / "prepared" / experiment / "summary.json")
        allocation = 7.5 if experiment == "A" else 15 - spent
        command = [sys.executable, str(scripts / "run-embodied-p5.py"),
                   str(a.root / "prepared" / experiment), str(a.binary), str(a.agent),
                   str(a.root / f"live-{experiment}"), "--allow-live-inference",
                   "--allocation-usd", str(allocation),
                   "--prepared-suite", str(a.root / "prepared" / experiment),
                   "--feasibility", str(a.root / "feasibility" / experiment)]
        with (a.root / f"live-{experiment}.stdout").open("x") as out, (a.root / f"live-{experiment}.stderr").open("x") as err:
            result = subprocess.run(command, stdout=out, stderr=err)
        summary = json.loads((a.root / f"live-{experiment}" / "summary.json").read_text())
        spent += summary["estimated_cost_usd"]
        runs.append(dict(experiment=experiment, exit_code=result.returncode,
                         allocated_usd=allocation, estimated_cost_usd=summary["estimated_cost_usd"]))
        uncertain = any(r.get("spending_uncertain") for r in summary["trials"])
        save(a.root / "live-status.json", dict(runs=runs, estimated_total_usd=spent,
             approved_total_usd=15, spending_uncertain=uncertain))
        if uncertain or spent >= 14:
            break


if __name__ == "__main__":
    main()
