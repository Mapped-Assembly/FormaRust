"""Compare every observation and report only the evidence obtained by this run."""
from __future__ import annotations

import hashlib
import json
from pathlib import Path
from typing import Any

Record = dict[str, Any]


def body_force(feedback: Record, a: str, b: str) -> float:
    """Read one contact from a complete report with sparse pairs."""
    obs = feedback["observations"]
    assert obs["body_contact_pairs_complete"] == obs["contact_pairs_complete"] == 1
    pair = json.dumps(sorted([a, b]), separators=(",", ":"))
    return obs.get(f"body_contact:{pair}", 0)


def digest(path: Path) -> str:
    """Hash large distributions without loading the archive into memory."""
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def verify(path: Path, pin: Record) -> None:
    """Reject incomplete evidence or changed artifacts before running any payload."""
    if not all(pin.get(k) for k in ("version", "url", "bytes", "sha256")):
        raise ValueError(f"Incomplete artifact metadata for {path.name}")
    if path.stat().st_size != pin["bytes"] or digest(path) != pin["sha256"]:
        raise ValueError(f"Artifact size or SHA-256 mismatch for {path.name}")


def difference(expected: Any, actual: Any, path: str = "$") -> str | None:
    """Return the first divergent JSON path. Numbers compare exactly, without tolerance."""
    if isinstance(expected, dict) and isinstance(actual, dict):
        if expected.keys() != actual.keys():
            return f"{path} keys differ: {sorted(expected.keys() ^ actual.keys())}"
        for key in sorted(expected):
            if diff := difference(expected[key], actual[key], f"{path}.{key}"):
                return diff
    elif isinstance(expected, list) and isinstance(actual, list):
        if len(expected) != len(actual):
            return f"{path} length {len(expected)} != {len(actual)}"
        for index, (left, right) in enumerate(zip(expected, actual)):
            if diff := difference(left, right, f"{path}[{index}]"):
                return diff
    elif expected != actual or isinstance(expected, bool) != isinstance(actual, bool):
        return f"{path} expected {repr(expected)[:120]}, got {repr(actual)[:120]}"
    return None


def compare(reference: Record, traces: Record, golden: str) -> None:
    """Check the native contract independently, then all host traces and the release digest."""
    steps = reference["steps"]
    if len(steps) != 8 or [s["state"]["revision"] for s in steps] != [1, 2, 3, 4, 5, 5, 5, 5]:
        raise ValueError("Native revision sequence changed")
    expected = [
        {"receipt": steps[0]["receipt"], "state": steps[4]["state"]},
        {"error": "COMMAND_ID_REUSED", "state": steps[4]["state"]},
        {"error": "REVISION_CONFLICT", "state": steps[4]["state"]},
    ]
    if diff := difference(expected, steps[5:]):
        raise ValueError(f"Retry/duplicate/stale contract: {diff}")
    if diff := difference(steps[4]["state"], reference["reopened"]):
        raise ValueError(f"Reopen: {diff}")
    for host, trace in traces.items():
        if diff := difference(reference, trace):
            raise ValueError(f"{host}: {diff}")
    encoded = json.dumps(reference, sort_keys=True, separators=(",", ":")).encode()
    if hashlib.sha256(encoded).hexdigest() != golden:
        raise ValueError("Canonical trace differs from frozen v1 baseline")


def matrix(baseline: Record, passed: dict[str, list[str]]) -> Record:
    """Use a fixed per-platform denominator. Never promote internal or HTTP-only probes."""
    required = {
        "scene-edit-reopen": set(baseline["hosts"]) - {"python-local"},
        "advisory-planning": {"native"},
        "eco-water-tracer": {"native", "python-http"},
    }
    if {key: set(value) for key, value in passed.items()} != required:
        raise ValueError("Incomplete host evidence")
    rows = {}
    for capability in baseline["capabilities"]:
        row = dict.fromkeys(baseline["hosts"], "blocked")
        if capability == "scene-edit-reopen":
            row["python-local"] = "unsupported"
        elif capability in ("advisory-planning", "eco-water-tracer"):
            for host in row:
                if host.startswith(("node-", "chromium-")):
                    row[host] = "unsupported"
        for host in passed.get(capability, []):
            row[host] = {"native": "verified", "python-http": "remote-only"}.get(host, "experimental")
        rows[capability] = row
    statuses = [status for row in rows.values() for status in row.values()]
    return {"verified": statuses.count("verified"), "declared": len(statuses), "rows": rows}


def markdown(report: Record) -> str:
    """Render the same run as a concise CI summary."""
    m = report["matrix"]
    hosts = m.get("hosts", report["baseline"]["hosts"])
    lines = [
        f"## Scene replay on {report['platform']}",
        (f"Verified local pairs: {m['verified']}/{m['declared']}. "
        "Installed Python passed via HTTP. Private WASM checks are experimental."),
        "", "| Capability | " + " | ".join(hosts) + " |",
        "| --- |" + " --- |" * len(hosts),
    ]
    for name, row in m["rows"].items():
        lines.append(f"| {name} | " + " | ".join(row[h] for h in hosts) + " |")
    if "inventory" in report:
        lines.extend(["", "### Candidate inventory replay", "",
                      (f"Commit `{report['candidate']}`. Frozen v1 coverage remains "
                      f"{report['baseline_matrix']['verified']}/{report['baseline_matrix']['declared']}."),
                      "The CLI and offline Studio use documented interfaces. Node uses private WASM."])
        for name, case in report["inventory"]["cases"].items():
            lines.append(f"- {name} matched on all three hosts across {case['steps']} steps "
                         f"through revision {case['revision']}. Trace `{case['trace_sha256']}`")
    lines.extend(["", "Blocked includes checks outside this replay. Untested targets: "
                  + ", ".join(report["baseline"]["other_targets"]) + ".",
                  "", f"Run command: `{report['command']}`", "", f"Evidence: {report['evidence_url']}"])
    return "\n".join(lines) + "\n"
