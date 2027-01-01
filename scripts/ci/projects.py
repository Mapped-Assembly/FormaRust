"""Check a completed build-tree or installed Linux project report against frozen outcomes."""

from __future__ import annotations

import argparse
import json
from collections import Counter
from pathlib import Path
from typing import Any

Record = dict[str, Any]
BASELINE = Path(__file__).with_name("projects.json")
PARITY = {
    "exact_commands": True, "exact_feedback": True, "exact_receipts": True,
    "exact_native_checkpoint": True, "exact_reopened_checkpoint": True,
    "headless_context_requests": 0, "external_requests": [],
}


def unique(pairs: list[tuple[str, Any]]) -> Record:
    """Reject duplicate case IDs before the JSON decoder can overwrite them."""
    result = {}
    for key, value in pairs:
        if key in result:
            raise ValueError(f"duplicate key {key}")
        result[key] = value
    return result


def require(path: str, actual: Record, expected: Record) -> None:
    """Match every pinned field, distinguishing booleans from integer counts."""
    for key, value in expected.items():
        observed = actual.get(key)
        if isinstance(value, dict) and isinstance(observed, dict):
            require(f"{path}.{key}", observed, value)
        elif type(observed) is not type(value) or observed != value:
            raise ValueError(f"{path}.{key} expected {value!r}, got {observed!r}")


def check(report: Record, revision: str | None = None) -> None:
    """Check exact project and negative-control membership independently of verifier filters."""
    baseline = json.loads(BASELINE.read_bytes(), object_pairs_hook=unique)
    require("report", report, {"schema_id": "forma.renderer-independence/1"})
    if revision is not None:
        require("runtime", report["runtime"], {"revision": revision})
    for key, kind in (("cases", dict), ("rejected_inputs", list)):
        if not isinstance(report.get(key), kind):
            raise ValueError(f"missing or malformed {key}")
        expected = Counter(iter(baseline[key]))
        actual = Counter(iter(report[key]))
        if expected != actual:
            raise ValueError(
                f"{key}: missing {list((expected - actual).elements())}, "
                f"unexpected or duplicate {list((actual - expected).elements())}"
            )
    for name, outcome in baseline["cases"].items():
        case = report["cases"][name]
        require(name, case, {**PARITY, **outcome, "webgl_draws": {"headless": 0}})
        if case["webgl_draws"].get("three", 0) <= 0:
            raise ValueError(f"{name}: no Three.js draws")


def main() -> None:
    """Validate the actual output of the existing, unmodified simulation suite."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("report", type=Path)
    parser.add_argument("--revision", help="expected live kit revision, normally GITHUB_SHA")
    args = parser.parse_args()
    try:
        report = json.loads(args.report.read_bytes(), object_pairs_hook=unique)
        check(report, args.revision)
    except (OSError, KeyError, ValueError, TypeError, AttributeError) as error:
        parser.error(f"{args.report}: {error}")
    print(f"{len(report['cases'])} cases and {len(report['rejected_inputs'])} rejections "
          f"matched for {report['runtime']['revision']}")


if __name__ == "__main__":
    main()
