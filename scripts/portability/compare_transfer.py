"""Compare ten-carton outcomes from verify_physical and verify_projects."""

from __future__ import annotations

import argparse
import json
from pathlib import Path
from typing import Any

Json = dict[str, Any]
PAIRS = (
    ("open-1", "clear", None),
    ("clear-2", "recovered", None),
    ("jam-2", "blocked", "carton2"),
    ("miss-9", "miss", "carton9"),
)
CARTONS = {f"carton{i}" for i in range(1, 11)}
STEP_S = 0.002


def compare(before: Json, after: Json, variant: str, held: str | None) -> Json:
    """Compare each carton at the dock, independently of downstream dispatch."""
    errors: list[str] = []
    stock = after["inventory"]
    batch = stock["batch"]
    expected = [] if held is None else [held]
    baseline = before["transfer_evidence"]["jobs"]
    loads = {row["lot"]: row for row in batch["loads"]}
    if set(loads) != CARTONS or len(batch["loads"]) != 10 or len(baseline) != 10:
        raise ValueError(f"{variant} requires ten distinct cartons in each run")

    deltas = {}
    verified = []
    for i in range(1, 11):
        lot = f"carton{i}"
        old, new = baseline[f"move{i}"], loads[lot]
        if old["entity"] != lot or new["payload"] != lot:
            errors.append(f"{lot} changed physical identity")
        if (
            new["driver_contact"]
            and new["separation_mm"] > 23
            and new["support_n"] >= 0.7
            and not new["lost_support"]
            and (new["stable_samples"] - 1) * STEP_S >= 0.18
        ):
            verified.append(lot)
        verdict = "failed" if lot == held else "verified"
        if old["verdict"] != verdict or (lot in verified) != (lot != held):
            errors.append(f"{lot} expected {verdict}, #124 {old['verdict']}, P2 {new['status']}")
        key = f"body:{lot}:x_mm"
        x0 = before["feedback"]["observations"][key]
        x1 = after["feedback"]["observations"][key]
        deltas[lot] = round(x1 - x0, 9)
        if not abs(x1 - x0) <= 1 or x1 != new["position_mm"][0]:
            errors.append(f"{lot} inconsistent final X, #124 {x0:g} mm, P2 {x1:g} mm")
        if lot == held == "carton9" and (
            new["driver_contact"] or max(abs(x - 28) for x in (x0, x1)) > 0.0001
        ):
            errors.append("The missed carton advanced or made driver contact")

    ledger = before["factory"]["ledger"]
    for host, history in (("#124", ledger["history"]), ("P2", stock["history"])):
        shipments = [
            e["action"]["id"]
            for e in history["events"]
            if e["action"]["kind"] == "dispatch"
        ]
        if sorted(shipments) != sorted(verified):
            errors.append(f"{host} dispatches differ from measured deliveries {shipments}")
    reserved = sorted(r["lot"] for r in stock["reservations"].values())
    if sorted(ledger["active"]) != expected or reserved != expected:
        errors.append("Unverified stock was not retained exactly once")

    result: Json = {
        "project": f"transfer-line-{variant}",
        "verified": len(verified),
        "reserved": reserved,
        "delta_x_mm": deltas,
        "max_abs_delta_x_mm": max(map(abs, deltas.values())),
        "errors": errors,
    }
    if variant in ("recovered", "blocked"):
        recovery = before["machines"]["move2"]["recovery"]
        prior = recovery["feedback"]
        trace = batch["trace"]
        first = trace[0]
        lane = next(row for row in first["measurements"] if row["lot"] == "carton2")
        result["obstruction"] = {
            "#124": dict(
                time_s=prior["time_s"],
                x_mm=prior["observations"]["body:carton2:x_mm"],
                force_n=recovery["force_n"],
            ),
            "P2": dict(
                time_s=first["tick"] * STEP_S,
                x_mm=lane["position_mm"][0],
                force_n=first["obstruction_n"].get("lift2", 0),
            ),
        }
        for host, sample in result["obstruction"].items():
            if not (3.49 <= sample["time_s"] <= 3.51
                    and 64 < sample["x_mm"] < 66 and sample["force_n"] > 0):
                errors.append(f"{host} invalid first obstruction {sample}")
        if not lane["driver_contact"] or [s["clearance"] for s in trace] != [False, True]:
            errors.append("Expected one clearance attempt after measured contact")
    return result


def main() -> None:
    """Write signed P2 minus #124 position deltas and fail CI on any regression."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("physical", type=Path)
    parser.add_argument("projects", type=Path)
    args = parser.parse_args()
    cases: Json = {}
    print("## Ten-carton migration\n")
    print("| #124 | P2 | Verified | Held | Max absolute ΔX (mm) |")
    print("| --- | --- | ---: | --- | ---: |")
    for name, variant, held in PAIRS:
        source = args.projects / f"transfer-line-{variant}" / "native/result.json"
        old = json.loads((args.physical / name / "report.json").read_bytes())
        row = cases[name] = compare(old, json.loads(source.read_bytes()), variant, held)
        reserved = ", ".join(row["reserved"]) or "—"
        print(
            f"| {name} | {variant} | {row['verified']} | {reserved} | "
            f"{row['max_abs_delta_x_mm']:.8f} |"
        )
    (args.projects / "migration.json").write_text(json.dumps(cases, indent=2) + "\n")
    errors = [f"{name} — {e}" for name, row in cases.items() for e in row["errors"]]
    if errors:
        raise SystemExit("\n".join(errors))


if __name__ == "__main__":
    main()
