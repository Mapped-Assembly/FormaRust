"""Check the #126 inventory against the Git index, even in a sparse CI checkout."""

from __future__ import annotations

import csv
import re
import shlex
import subprocess
from collections import Counter
from fnmatch import fnmatchcase
from pathlib import Path
from typing import TextIO

ROOT = Path(__file__).resolve().parents[2]
CATALOG = ROOT / "docs/demo-catalog.csv"
FIELDS = [
    "project",
    "mode",
    "sources",
    "command",
    "writers",
    "coverage",
    "unsupported",
    "custom",
    "migration",
]
MODES = {
    "physics",
    "mixed",
    "ledger",
    "study",
    "design",
    "replay",
    "retired",
    "missing",
}

# These historical cases cannot all be discovered by filename.
BASELINE = {
    "shipping-yard-ds01": "missing",
    "shipping-yard-visit": "retired",
    "mixed-transfer-123": "mixed",
    "transfer-123-archive": "replay",
    "transfer-line-124": "mixed",
    "carton-recovery": "physics",
    "textile-mill": "ledger",
    "mill-packaging": "ledger",
    "mill-xy": "mixed",
    "microquad-assembly": "retired",
    "lab-process": "retired",
    "warehouse": "ledger",
    "inventory-contention": "ledger",
    "lab-workbench": "design",
    "moisture-retention": "study",
    "locator-assembly": "physics",
    "locator-proof": "physics",
    "installed-comparison": "replay",
}

# A previous demo or a row covering multiple directories cannot stand in for
# a migrated project. Each one needs a command using its own installed data.
INSTALLED = {
    "installed-yard": ("#126 P1", "physics"),
    "installed-rotary": ("#126 P1", "physics"),
    "installed-transfer-line": ("#126 P2", "physics"),
    "installed-shipping-yard": ("#126 P2", "physics"),
    "installed-locator": ("#126 P3", "physics"),
    "installed-moisture": ("#126 P3", "study"),
    "installed-mill": ("#126 P3", "physics"),
    "installed-brackets": ("#126 P3", "physics"),
    "installed-gantry-brackets": ("#126 P3", "physics"),
    "installed-gantry-freight": ("#126 P3", "physics"),
    "installed-gantry-shelter": ("#126 P3", "physics"),
    "installed-microquad": ("#126 P3", "physics"),
    "installed-lab": ("#126 P3", "physics"),
    "installed-warehouse": ("#126 P3", "physics"),
    "installed-contention": ("#126 P3", "physics"),
}
PROJECT_INPUTS = {
    "physics": (
        "project.json",
        "machine-package.json",
        "configuration.json",
        "observation.json",
        "model.xml",
    ),
    "study": ("project.json", "retention.json", "scene.json"),
}


def discover(files: set[str]) -> set[str]:
    """Find project markers, viewer templates, Rust examples and offline checks."""
    markers = (
        "*.html",
        "*.htm",
        "*/examples/*.rs",
        "scripts/html/verify*.py",
        "fixtures/factory/*.json",
        "fixtures/*/cell.json",
        "fixtures/*/freeze.json",
        "fixtures/*/machine-package.json",
        "fixtures/*/project.json",
    )
    return {name for name in files if any(fnmatchcase(name, pat) for pat in markers)}


def check_command(command: str, files: set[str]) -> None:
    """Check invocation structure and source paths without executing catalog text."""
    tokens = shlex.split(command)
    if tokens and re.fullmatch(r"[A-Z_]+=\S+", tokens[0]):
        tokens.pop(0)
    if len(tokens) < 2 or tokens[0] not in {
        "python",
        "cargo",
        "node",
        "bash",
        "$BUNDLE/bin/forma-service",
    }:
        raise ValueError(f"unrecognized invocation {command!r}")
    if tokens[0] in {"python", "bash", "node"}:
        script = next((token for token in tokens[1:] if not token.startswith("-")), "")
        if tokens[:3] != ["python", "-m", "webbrowser"] and script not in files:
            raise ValueError(f"missing script {script!r}")
    for token in tokens:
        if (
            token.startswith(("fixtures/", "scripts/", "bindings/", "crates/"))
            and token not in files
            and not any(p.startswith(token + "/") for p in files)
        ):
            raise ValueError(f"command refers to missing path {token!r}")
    if tokens[0] == "cargo":
        for flag in ("--example", "--test"):
            if flag in tokens:
                index = tokens.index(flag) + 1
                if index >= len(tokens):
                    raise ValueError(f"missing {flag} target")
                target = f"crates/forma-core/{flag[2:]}s/{tokens[index]}"
                if not {target + ".rs", target + "/main.rs"} & files:
                    raise ValueError(f"missing Cargo target {target}")


def check_installed(row: dict[str, str], sources: set[str]) -> None:
    """Bind each project to its own inputs, evidence type and installed command."""
    name = row["project"]
    project = name.removeprefix("installed-")
    folder = f"fixtures/projects126/{project}"
    phase, mode = INSTALLED[name]
    if row["mode"] != mode or row["migration"] != phase:
        raise ValueError(f"{name}: expected {mode} under {phase}")
    for filename in PROJECT_INPUTS[mode]:
        if f"{folder}/{filename}" not in sources:
            raise ValueError(f"{name}: missing project source {filename}")
    if shlex.split(row["command"]) != [
        "$BUNDLE/bin/forma-service",
        "live",
        "project",
        f"$BUNDLE/{folder}",
        f"target/project-{project}",
        "--html",
        "$BUNDLE/runtime/live-kit",
    ]:
        raise ValueError(f"{name}: expected installed live project command")


def verify(stream: TextIO, files: set[str]) -> Counter[str]:
    """Require a complete inventory and a declared boundary for each physical claim."""
    rows = csv.DictReader(stream, strict=True)
    if rows.fieldnames != FIELDS:
        raise ValueError(f"expected columns {FIELDS}")
    projects: dict[str, str] = {}
    covered: set[str] = set()
    for row in rows:
        if None in row or not all(value and value.strip() for value in row.values()):
            raise ValueError(f"line {rows.line_num}: incomplete row")
        name, mode = row["project"], row["mode"]
        if not re.fullmatch(r"[a-z0-9]+(-[a-z0-9]+)*", name) or name in projects:
            raise ValueError(
                f"line {rows.line_num}: invalid or duplicate project {name!r}"
            )
        if mode not in MODES or not re.fullmatch(r"#126 P[1-5]", row["migration"]):
            raise ValueError(f"{name}: invalid mode or migration")
        sources = set(row["sources"].split())
        if sources - files:
            raise ValueError(f"{name}: unknown sources {sorted(sources - files)}")
        if name in INSTALLED:
            check_installed(row, sources)
        if mode in {"retired", "missing"}:
            if row["command"] != "unavailable":
                raise ValueError(
                    f"{name}: unavailable source cannot have a run command"
                )
        else:
            check_command(row["command"], files)
            covered.update(sources)
        projects[name] = mode

    missing = INSTALLED.keys() - projects.keys()
    if missing:
        raise ValueError(f"missing installed projects: {sorted(missing)}")
    for name, expected in BASELINE.items():
        if projects.get(name) != expected:
            raise ValueError(
                f"{name}: expected {expected} baseline, review the evidence"
            )
    uncovered = discover(files) - covered
    if uncovered:
        raise ValueError(f"unregistered examples: {sorted(uncovered)}")
    return Counter(projects.values())


def main() -> None:
    """Read tracked paths including files absent from a sparse work tree."""
    names = subprocess.check_output(
        ["git", "ls-files", "-z"],
        cwd=ROOT,
    )
    files = set(names.decode().split("\0")) - {""}
    with CATALOG.open(encoding="utf-8", newline="") as stream:
        counts = verify(stream, files)
    print(f"{sum(counts.values())} entries covering {len(discover(files))} markers")
    print(" ".join(f"{mode}={count}" for mode, count in sorted(counts.items())))


if __name__ == "__main__":
    main()
