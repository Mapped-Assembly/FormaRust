"""Restore frozen P5 bytes and derive the preselected V3 policy without inference."""
import argparse
import gzip
import hashlib
import importlib.util
import json
from pathlib import Path
import shutil
import tempfile


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def save(path, data):
    path.write_text(json.dumps(data, indent=2) + "\n")


def restore(source: Path, blobs: Path, fa: Path, hashes: dict[str, str]) -> None:
    """Restore a single verified scene, including its licensed meshes."""
    fa.mkdir(parents=True)
    for name, expected in hashes.items():
        dest = fa / name
        dest.parent.mkdir(parents=True, exist_ok=True)
        if (source / name).is_file():
            data = (source / name).read_bytes()
        else:
            data = gzip.decompress((blobs / (expected + ".gz")).read_bytes())
        if hashlib.sha256(data).hexdigest() != expected:
            raise ValueError(f"Invalid frozen fixture {name}")
        dest.write_bytes(data)


def regulate(fa: Path, fb: Path) -> None:
    """Apply the same pinned contact policy to the workspace and cohort B."""
    root = Path(__file__).resolve().parents[1]
    spec = importlib.util.spec_from_file_location("regulated", root / "scripts/prepare-regulated-closure.py")
    regulated = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(regulated)
    package = json.loads((fa / "machine-package.json").read_text())
    close = next(v for v in package["actions"] if v["handler"] == "grip")
    hold = dict(minimum_hold_force_n=2, reference_body=close["completion"]["bilateral"]["jaw_groups"][0][0],
                slip_warning_mm=2, slip_loss_mm=8, slip_warning_deg=10, slip_loss_deg=30, loss_dwell_s=.1)
    regulated.prepare(fa, fb, close["action_id"], "open_gripper", 15, .4, 1, .65, hold)


def main() -> None:
    """Restore one workspace example or both benchmark cohorts."""
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("output", type=Path)
    p.add_argument("--workspace-example", action="store_true")
    a = p.parse_args()
    root = Path(__file__).resolve().parents[1]
    original = root / "evidence/embodied-p5"
    blobs = root / "evidence/embodied-p5.3/input-blobs"
    frozen = json.loads((original / "frozen-suite.json").read_text())
    if a.workspace_example:
        entry = next(row for row in frozen["fixtures"] if str(row["seed"]) == "5108")
        source = original / "fixtures/5108"
        a.output.mkdir(parents=True, exist_ok=False)
        with tempfile.TemporaryDirectory() as tmp:
            baseline = Path(tmp) / "legacy"
            restore(source, blobs, baseline, entry["fixture_sha256"])
            regulate(baseline, a.output / "fixture")
        for name in ("goal.json", "objective.txt"):
            shutil.copyfile(source / name, a.output / name)
        return
    a.output.mkdir(parents=True, exist_ok=False)
    rows = {"A": [], "B": []}
    for entry in frozen["fixtures"]:
        seed = str(entry["seed"])
        source = original / "fixtures" / seed
        fa = a.output / "A" / seed / "fixture"
        restore(source, blobs, fa, entry["fixture_sha256"])
        fb = a.output / "B" / seed / "fixture"
        regulate(fa, fb)
        # Prove that the helper changed only policy and configuration pins.
        for name in ("configuration.json", "machine-package.json", "observation.json"):
            old, new = (json.loads((f / name).read_text()) for f in (fa, fb))
            if name == "configuration.json":
                del new["contact_control"]
            elif name == "machine-package.json":
                new["adapter"]["configuration_sha256"] = old["adapter"]["configuration_sha256"]
                next(v for v in new["actions"] if v["handler"] == "grip")["completion"].pop("contact_control")
            else:
                new["identity"]["configuration_sha256"] = old["identity"]["configuration_sha256"]
            assert old == new, (seed, name)
        for name in entry["fixture_sha256"]:
            if name not in ("configuration.json", "machine-package.json", "observation.json"):
                assert digest(fa / name) == digest(fb / name), (seed, name)
        for experiment, fixture in (("A", fa), ("B", fb)):
            for name in ("scenario.json", "goal.json", "objective.txt"):
                shutil.copyfile(source / name, fixture.parent / name)
            rows[experiment].append(dict(seed=int(seed), fixture_sha256={
                path.relative_to(fixture).as_posix(): digest(path)
                for path in sorted(fixture.rglob("*")) if path.is_file()}))
    for experiment in rows:
        save(a.output / experiment / "summary.json", dict(trials=rows[experiment]))
    save(a.output / "integrity.json", dict(original_hashes_verified=True,
         policy_only_diff_verified=True, seeds=frozen["seeds"], policy="hold-2n"))


if __name__ == "__main__":
    main()
