"""Audit a native blend exchange in isolated OpenCascade processes."""
from __future__ import annotations

import argparse
from hashlib import sha256
import json
from pathlib import Path
import runpy
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
FOLDED = HERE / "check-folded-junctions.py"
BASIC = HERE / "check-blends.py"


REORDERED = {
    "uneven-tree", "curved-tree", "oblique-tree", "oblique-double-exit",
    "oblique-loop", "mixed-forks", "repeat-four", "repeat-inward",
    "repeat-chain", "repeat-oblique",
}


def plan(directory: Path, shard: int, count: int) -> list[tuple[Path, bool]]:
    """Require a complete, disjoint manifest and distribute the largest files first."""
    basic = runpy.run_path(str(BASIC))["CASES"]
    folded = runpy.run_path(str(FOLDED))["CASES"]
    names = set(basic) | set(folded)
    if len(names) != 119 or len(names) != len(basic) + len(folded):
        raise ValueError("Expected 119 distinct checker entries")
    paths = list(directory.glob("*.step"))
    if {p.stem for p in paths} != names or {p.stem for p in directory.glob("*.json")} != names:
        raise ValueError("STEP and design manifests must match both independent checkers")
    if not 0 <= shard < count:
        raise ValueError("Invalid shard")
    reordered = directory / "reordered"
    for extension in ("step", "json"):
        if {p.stem for p in reordered.glob(f"*.{extension}")} != REORDERED:
            raise ValueError("Expected all ten reordered junction references")
    paths.extend(reordered.glob("*.step"))
    paths.sort(key=lambda p: (-p.stat().st_size, p.relative_to(directory)))
    return [(p, p.stem in basic) for p in paths[shard::count]]


def audit(path: Path, basic: bool, output: Path) -> bool:
    """Keep measurements and the exact STEP digest even when a later fixture fails."""
    name = path.stem
    command = [sys.executable, "-I"]
    if basic:
        command.extend([str(BASIC), str(path.parent), name])
    else:
        command.extend([str(FOLDED), str(path.parent), name])
        if path.stat().st_size > 2_200_000:
            command.extend(["--batch-size", "32"])
    with tempfile.TemporaryFile(mode="w+") as log:
        result = subprocess.run(command, stdout=log, stderr=subprocess.STDOUT, check=False)
        log.seek(0)
        details = log.read()
    if path.parent.name == "reordered":
        name = f"reordered-{name}"
    record = dict(case=name, sha256=sha256(path.read_bytes()).hexdigest(),
                  checker=Path(command[2]).name, command=command[3:], exit_code=result.returncode,
                  details=details)
    (output / f"{name}.json").write_text(json.dumps(record, indent=2))
    print(name, "passed" if result.returncode == 0 else details[-1500:], flush=True)
    return result.returncode == 0


def main() -> None:
    """Run every assigned case, returning failure if any child failed."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--shard", type=int, default=0)
    parser.add_argument("--count", type=int, default=1)
    args = parser.parse_args()
    jobs = plan(args.directory, args.shard, args.count)
    args.output.mkdir(parents=True, exist_ok=True)
    passed = sum(audit(path, basic, args.output) for path, basic in jobs)
    print(f"Verified {passed}/{len(jobs)}")
    if not jobs or passed != len(jobs):
        raise SystemExit(1)


if __name__ == "__main__":
    main()
