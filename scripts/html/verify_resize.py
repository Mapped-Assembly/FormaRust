"""Replay the saved live Qwen housing and verify one manual stock revision."""
from __future__ import annotations

import argparse
import json
import math
import shutil
import tempfile
from pathlib import Path

from verify_cad import ROOT, Json, guided, verify


def measure(parts: Path, output: Path, chromium: str | None, step: bool) -> Json:
    """Reopen the exported STEP set and run native and offline physics."""
    verify(output, parts / "source.json", parts, chromium, step)
    proof = json.loads((output / "cad-roundtrip.json").read_bytes())
    cad = proof["cad"]
    return dict(
        frame_sha256=json.loads((parts / "frame.json").read_bytes())["sha256"],
        source_sha256=cad["source_sha256"], assembly_sha256=cad["assembly_sha256"],
        base_volume_mm3=cad["parts"][0]["volume_mm3"], mass_kg=cad["mass_kg"],
        **{key: proof[key] for key in (
            "engine_inertia_kg_m2", "step_inertia_kg_m2", "added_torque_nm",
            "yaw_difference_deg_at_20ms", "saved_ticks", "restored_tick", "final_tick",
            "new_model_calls", "exact_receipts_and_feedback", "offline", "mujoco", "chromium"
        )},
    )


def check(out: Path, chromium: str | None, step: bool) -> None:
    """Verify lineage, failed edits, regeneration, motion and rollback."""
    fixture = ROOT / "evidence/guided-constraints"
    live = json.loads((fixture / "rotation175.json").read_bytes())["runs"][0]
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        parent = shutil.copytree(fixture / "saved175", root / "parent")
        for path in fixture.glob("*.step"):
            shutil.copyfile(path, parent / path.name)
        source = parent / "source.json"
        before = {p.name: p.read_bytes() for p in parent.iterdir()}
        frame = json.loads(before["frame.json"])
        assert frame["state"]["source_sha256"] == live["source_sha256"]
        assert frame["state"]["assembly_sha256"] == live["assembly_sha256"]
        edited = root / "edited"
        guided("resize", source, parent, edited, "lid", "width", "20", reject="Invalid feature history")
        assert not edited.exists()
        result = guided("resize", source, parent, edited, "base", "width", "110")
        assert json.loads((edited / "source.json").read_bytes()) == json.loads(before["source.json"])
        assert result["state"]["attempts"] == frame["state"]["attempts"]
        assert result["state"]["edits"] == [dict(parent_frame_sha256=frame["sha256"],
                                                 component="base", axis="width", mm=110)]
        guided("resize", source, parent, edited, "base", "width", "115", reject="new machine")
        restored = root / "restored"
        reverted = guided("resize", edited / "source.json", edited, restored, "base", "width", "100")
        assert reverted["state"]["files"] == frame["state"]["files"]
        assert (restored / "assembly.step").read_bytes() == before["assembly.step"]
        assert {p.name: p.read_bytes() for p in parent.iterdir()} == before
        a = measure(parent, out / "before", chromium, step)
        b = measure(edited, out / "after", chromium, step)
        assert a["source_sha256"] == b["source_sha256"] == live["source_sha256"]
        assert a["assembly_sha256"] != b["assembly_sha256"]
        assert b["base_volume_mm3"] - a["base_volume_mm3"] == 48000
        assert math.isclose(b["mass_kg"] - a["mass_kg"], 0.1296)
        assert b["engine_inertia_kg_m2"] > a["engine_inertia_kg_m2"]
        assert 0 < b["yaw_difference_deg_at_20ms"] < a["yaw_difference_deg_at_20ms"]
        report = dict(before=a, after=b, edit=result["state"]["edits"][0],
                      parent_unchanged=True, invalid_edit_rejected=True, rollback_step_identical=True)
        (out / "resize175.json").write_text(json.dumps(report, indent=2) + "\n")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    parser.add_argument("--chromium")
    parser.add_argument("--step", action="store_true", help="Independently integrate STEP with OCP")
    args = parser.parse_args()
    check(args.output.resolve(), args.chromium, args.step)
