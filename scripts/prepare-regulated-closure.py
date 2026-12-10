"""Create a separate regulated-closure experiment from an existing pinned fixture.

Never modifies the source or changes geometry, physical limits or actuator settings.
The action policy is experimental; the operator supplies all policy values.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import math
from pathlib import Path
import shutil
from typing import Any


def prepare(source: Path, output: Path, close_id: str, open_id: str,
            force_n: float, approach: float, unload: float,
            penetration_fraction: float, hold: dict[str, Any] | None = None) -> dict[str, Any]:
    """Copy a pinned fixture and add a configuration-pinned closure policy."""
    if source.resolve() == output.resolve() or output.exists():
        raise ValueError("Output must be a new directory")
    if source.resolve() in output.resolve().parents:
        raise ValueError("Output must not be inside the source fixture")
    if not all(math.isfinite(x) for x in (force_n, approach, unload, penetration_fraction)):
        raise ValueError("Policy must be finite")
    if not (0 < approach <= 1 and 0 < unload <= 1 and 0 < penetration_fraction < 1):
        raise ValueError("Invalid rate or penetration fraction")
    config = json.loads((source / "configuration.json").read_text())
    package = json.loads((source / "machine-package.json").read_text())
    observation = json.loads((source / "observation.json").read_text())
    actions = {a["action_id"]: a for a in package["actions"]}
    closing, opening = actions[close_id], actions[open_id]
    if close_id not in config["interactive_actions"] or open_id not in config["interactive_actions"]:
        raise ValueError("Actions must already be authorized")
    contract = closing["completion"]["bilateral"]
    if force_n <= contract["minimum_force_n"]:
        raise ValueError("Force threshold must exceed bilateral minimum")
    if opening["parameters"] or opening["handler"] != "move":
        raise ValueError("Experiment helper requires a fixed opening action")
    targets = dict(opening["targets"])
    close_axes = set(closing["targets"]) | set(closing["parameter_axes"].values())
    if set(targets) != close_axes or not close_axes <= set(observation["scope"]["gripper_axes"]):
        raise ValueError("Opening and closing must address the same authorized gripper axes")
    policy = dict(maximum_force_n=force_n, approach_rate_fraction=approach,
                  unload_rate_fraction=unload, penetration_stop_fraction=penetration_fraction,
                  opening_targets=targets)
    if hold is not None:
        keys = {"minimum_hold_force_n", "reference_body", "slip_warning_mm", "slip_loss_mm",
                "slip_warning_deg", "slip_loss_deg", "loss_dwell_s"}
        if set(hold) != keys or not all(
                isinstance(hold[k], (int, float)) and math.isfinite(hold[k])
                for k in keys - {"reference_body"}):
            raise ValueError("Invalid hold fields")
        if not (contract["minimum_force_n"] <= hold["minimum_hold_force_n"] < force_n
                and hold["reference_body"] in sum(contract["jaw_groups"], [])
                and 0 < hold["slip_warning_mm"] < hold["slip_loss_mm"]
                and 0 < hold["slip_warning_deg"] < hold["slip_loss_deg"] <= 180
                and 0 < hold["loss_dwell_s"] <= 2):
            raise ValueError("Invalid hold thresholds")
        policy["hold"] = dict(hold)
    if closing["completion"].get("contact_control") or config.get("contact_control"):
        raise ValueError("Source already has a regulated policy")
    config["contact_control"] = {close_id: policy}
    closing["completion"]["contact_control"] = policy
    pin = hashlib.sha256(json.dumps(config, sort_keys=True, separators=(",", ":"),
                                   allow_nan=False).encode()).hexdigest()
    old_pin = package["adapter"]["configuration_sha256"]
    package["adapter"]["configuration_sha256"] = pin
    observation["identity"]["configuration_sha256"] = pin
    shutil.copytree(source, output)
    for name, value in (("configuration.json", config), ("machine-package.json", package),
                        ("observation.json", observation)):
        (output / name).write_text(json.dumps(value, indent=2) + "\n")
    report = {"source_configuration_sha256": old_pin, "configuration_sha256": pin,
              "closing_action": close_id, "opening_action": open_id, "policy": policy,
              "source_unchanged": True, "physical_limits": config["physical_limits"],
              "note": "Experimental policy, not a validated default. Legacy task files retain original pins."}
    (output / "contact-control-experiment.json").write_text(json.dumps(report, indent=2) + "\n")
    return report


def main() -> None:
    """Parse explicit policy and fixture paths."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--close-action", required=True)
    parser.add_argument("--open-action", required=True)
    parser.add_argument("--maximum-force-n", type=float, required=True)
    parser.add_argument("--approach-rate-fraction", type=float, required=True)
    parser.add_argument("--unload-rate-fraction", type=float, required=True)
    parser.add_argument("--penetration-stop-fraction", type=float, required=True)
    parser.add_argument("--hold-policy", type=Path, help="Explicit persistent hold policy JSON")
    args = parser.parse_args()
    print(json.dumps(prepare(args.source, args.output, args.close_action, args.open_action,
                             args.maximum_force_n, args.approach_rate_fraction,
                             args.unload_rate_fraction, args.penetration_stop_fraction,
                             json.loads(args.hold_policy.read_text()) if args.hold_policy else None), indent=2))


if __name__ == "__main__":
    main()
