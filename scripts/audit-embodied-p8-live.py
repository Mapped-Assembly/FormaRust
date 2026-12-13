"""Audit frozen P8 inputs, recordings, usage and credential-free publication."""
from __future__ import annotations

import argparse
import gzip
import hashlib
import json
import os
from pathlib import Path
import re

from embodied_p8 import save


def digest(raw):
    return hashlib.sha256(raw).hexdigest()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path)
    args = parser.parse_args()
    root = args.root
    frozen = json.loads((root / "freeze.json").read_text())
    for name, expected in frozen["fixture_files"].items():
        assert digest((root / "frozen" / name).read_bytes()) == expected, name
        assert digest((root / "holdout" / name).read_bytes()) == expected, name
    for name, expected in {**frozen["sources"], **frozen["binaries"]}.items():
        assert digest(Path(name).read_bytes()) == expected, name
    summary = json.loads((root / "holdout/summary.json").read_text())
    reference = json.loads((root.parent / "reference.json").read_text())
    published = {(r["seed"], r["family"]): r["configuration_sha256"]
                 for r in reference["rows"] if r["split"] == "holdout"}
    assert len(summary["rows"]) == 20
    assert all(r["status"] in ("scored", "error") and r["replay"]["passed"] for r in summary["rows"])
    assert all("evaluation" in r for r in summary["rows"])
    interrupted = json.loads((root / "interrupted-summary.json").read_text())
    for before, after in zip(interrupted["rows"], summary["rows"], strict=True):
        if before["status"] != "pending":
            assert before == after, "Pre-interruption result was modified"
    usage_total = 0.0
    requests = 0
    for row in summary["rows"]:
        assert row["configuration_sha256"] == published[(row["seed"], row["family"])]
        path = root / "holdout" / f"{row['seed']}-{row['family']}" / (row["mode"] + ".json.gz")
        raw = gzip.decompress(path.read_bytes())
        assert digest(raw) == row["session_sha256"]
        if row["mode"] != "goose":
            continue
        session = json.loads(raw)
        journal = path.parent / "journal.jsonl"
        journal_raw = journal.read_bytes() if journal.exists() else gzip.decompress(journal.with_suffix(".jsonl.gz").read_bytes())
        events = [json.loads(line) for line in journal_raw.splitlines()]
        usage = [e["value"] for e in events if e["event"] == "usage"]
        assert usage == session["usage"], "Journal/session usage differs"
        assert len(usage) == session["trace"]["inference_requests"], "Missing reported usage"
        long = any(u["usage"]["input_tokens"] > 272000 for u in usage)
        estimated = 0.0
        for record in usage:
            u = record["usage"]
            cached = u.get("cache_read_input_tokens") or 0
            estimated += ((u["input_tokens"] - cached) * 5 + cached * .5) * (2 if long else 1) / 1e6
            estimated += u["output_tokens"] * 30 * (1.5 if long else 1) / 1e6
        assert abs(estimated - session["trace"]["inference_budget"]["estimated_cost_usd"]) < 1e-9
        usage_total += estimated
        requests += len(usage)
    # Fail without printing sensitive matches. The caller supplies the configured
    # credential only in this audit process's environment.
    secret = os.environ.get("OPENAI_API_KEY")
    assert secret, "Audit requires the configured credential for an exact-match scan"
    checked = 0
    for path in root.rglob("*"):
        if not path.is_file():
            continue
        raw = path.read_bytes()
        if path.suffix == ".gz":
            raw = gzip.decompress(raw)
        assert secret.encode() not in raw, "Configured credential detected; publication blocked"
        assert not re.search(rb"\bsk-(?:proj-|svcacct-)?[A-Za-z0-9_-]{24,}", raw), "Credential pattern detected; publication blocked"
        checked += 1
    archives = {}
    for path in list(root.rglob("*")):
        if path.suffix not in (".stdout", ".stderr", ".jsonl") or path.stat().st_size < 65536:
            continue
        raw = path.read_bytes()
        compressed = gzip.compress(raw, compresslevel=9, mtime=0)
        destination = path.with_suffix(path.suffix + ".gz")
        destination.write_bytes(compressed)
        assert gzip.decompress(destination.read_bytes()) == raw
        archives[str(destination.relative_to(root))] = {
            "uncompressed_sha256": digest(raw), "compressed_sha256": digest(compressed),
            "uncompressed_bytes": len(raw), "compressed_bytes": len(compressed),
        }
        path.unlink()
    archive_path = root / "recording-archive.json"
    if archive_path.exists():
        archives = {**json.loads(archive_path.read_text()), **archives}
    save(archive_path, archives)
    save(root / "audit.json", {
        "passed": True, "frozen_files": len(frozen["fixture_files"]),
        "completed_live_trials": 10, "completed_reference_trials": 10,
        "native_replays_passed": 20, "recording_hashes_verified": 20,
        "credential_scanned_files": checked, "configured_credential_absent": True,
        "credential_patterns_absent": True, "archives": len(archives),
        "journal_usage_matches_sessions": True, "reported_requests": requests,
        "independent_estimated_cost_usd": round(usage_total, 9),
        "pre_interruption_results_unchanged": True,
        "published_reference_configurations_match": True,
    })
    print("Audit passed: frozen inputs, 20 recording hashes/replays, credential scan and lossless archives.")


if __name__ == "__main__":
    main()
