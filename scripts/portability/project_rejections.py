"""Challenge the installed workcell entry point before accepting its evidence."""

from __future__ import annotations

import json
import subprocess
from copy import deepcopy
from pathlib import Path

from html_rejections import pin
from instance_motion import Json, write_package


def check_rejections(service: Path, project: Path, work: Path) -> list[str]:
    """Reject one change at a time to a qualified transfer without publishing results."""
    original = {
        p.name: json.loads(p.read_bytes()) if p.suffix == ".json" else p.read_text()
        for p in project.iterdir()
        if p.is_file()
    }
    source = work / "input"
    output = work / "result"
    rejected: list[str] = []

    def reject(case: str, cell: Json, diagnostic: str, *options: str) -> None:
        """Require a normal CLI error for this field and no partial output."""
        write_package(source, cell)
        result = subprocess.run(
            [service, "live", "project", source, output, *options],
            cwd=work,
            capture_output=True,
            text=True,
            timeout=60,
            check=False,
        )
        assert result.returncode == 1 and diagnostic.lower() in result.stderr.lower(), (
            case,
            result.stderr,
        )
        assert not result.stdout, case
        if case != "existing_output":
            assert not output.exists(), case
        rejected.append(case)

    for name, field, value in (
        ("schema", "schema_id", "forma.workcell-project/999"),
        ("unknown_instance", "instance", "absent"),
        ("wrong_owner", "instance", "east"),
        ("wrong_unit", "unit", "degree"),
        ("out_of_range", "position", 201),
        ("stale_configuration", "configuration_sha256", "0" * 64),
        ("missing_physics", "requires", ["inventory"]),
        ("missing_inventory", "requires", ["physics.interactive"]),
        ("unknown_capability", "requires", ["physics.interactive", "inventory", "xyz"]),
        ("unknown_predicate", "acceptance", "elapsed_time"),
        ("motion_only", "acceptance", "settled_motion"),
        ("forged_verdict", "delivered", True),
    ):
        cell = deepcopy(original)
        cell["project.json"][field] = value
        reject(name, cell, field)

    for name, shifts in (
        ("wrong_resource", {"east": [[0, 2000]]}),
        ("gap", {"west": [[0, 100], [101, 2100]]}),
        ("overlap", {"west": [[0, 1501], [1500, 2000]]}),
        ("short", {"west": [[0, 1500]]}),
    ):
        cell = deepcopy(original)
        cell["project.json"]["requires"].append("factory")
        cell["project.json"]["shifts"] = shifts
        reject(name, cell, "shifts")

    damaged = deepcopy(original)
    damaged["model.xml"] += " "
    reject("changed_asset", damaged, "Invalid artifact path or content hash")

    # Refresh every reference so these failures must come from semantic checks.
    for name, diagnostic in (
        ("missing_actuator", "Missing actuator binding"),
        ("invalid_model", "Expected MJCF root"),
        ("zero_support", "Expected distinct transfer stations"),
    ):
        cell = deepcopy(original)
        config = cell["configuration.json"]
        if name == "missing_actuator":
            del config["bindings"]["axis-west"]["actuator"]
        elif name == "invalid_model":
            cell["model.xml"] = "<invalid/>"
        else:
            config["live_transfer"]["minimum_support_n"] = 0
        pin(cell)
        cell["project.json"]["configuration_sha256"] = cell["machine-package.json"][
            "adapter"
        ]["configuration_sha256"]
        reject(name, cell, diagnostic)

    reject("missing_kit", original, "runtime.json", "--html", "absent")
    output.mkdir()
    previous = output / "result.json"
    previous.write_bytes(b"retained")
    reject("existing_output", original, "output")
    assert list(output.iterdir()) == [previous] and previous.read_bytes() == b"retained"
    return rejected
