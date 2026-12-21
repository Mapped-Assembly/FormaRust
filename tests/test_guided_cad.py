"""Exercise Rust STEP generation and recovery with real local-model journals."""
from __future__ import annotations

import hashlib
import importlib.util
import json
import math
import os
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path
from typing import Any

ROOT = Path(__file__).resolve().parents[1]
BINARY = Path(os.environ.get("FORMA_SERVICE_BIN", ROOT / "target/debug/forma-service"))
EXAMPLE = ROOT / "evidence/guided-cad"
PHONE = ROOT / "evidence/guided-refinement/fresh.json"


def identity(path: Path) -> tuple[int, int, bytes]:
    """Distinguish rewriting identical geometry from actually skipping the task."""
    info = path.stat()
    return info.st_ino, info.st_mtime_ns, path.read_bytes()


class GuidedCad(unittest.TestCase):
    """Each invocation runs a separate native process without an inference provider."""

    def setUp(self) -> None:
        """Keep generated files and fault injection in a temporary project."""
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.dir = Path(tmp.name) / "out"
        self.source = Path(tmp.name) / "stand.json"
        shutil.copyfile(EXAMPLE / "source.json", self.source)
        self.manifest = self.dir / "cad.json"
        self.events: list[list[dict[str, Any]]] = []

    def export(self, *args: str, source: Path | None = None, error: str = "") -> dict[str, Any]:
        """Capture actual dispatches and the durable checkpoint across a restart."""
        result = subprocess.run([str(BINARY), "guided", "cad", str(source or self.source),
                                 str(self.dir), *args], text=True, capture_output=True)
        self.events.append([json.loads(line) for line in result.stderr.splitlines()
                            if line.startswith("{")])
        if error:
            self.assertNotEqual(result.returncode, 0)
            self.assertIn(error, result.stderr)
            return {}
        self.assertEqual(result.returncode, 0, result.stderr)
        saved = json.loads(self.manifest.read_bytes())
        self.assertEqual(saved, json.loads(result.stdout))
        return saved

    def test_failed_middle_component(self) -> None:
        """A blocked post cannot release the sign or spend a second base attempt."""
        source = identity(self.source)
        first = self.export("1")
        base, post, sign = (self.dir / t["file"] for t in first["job"]["tasks"])
        accepted = identity(base)
        post.mkdir()
        self.export(error="CAD failed for aluminum_post")
        failed = json.loads(self.manifest.read_bytes())
        self.assertFalse(failed["complete"])
        self.assertIn("failed", failed["job"]["tasks"][1]["attempts"][0])
        self.assertFalse(sign.exists())
        post.rmdir()
        retried = self.export("1")
        self.assertEqual(identity(base), accepted)
        self.assertFalse(sign.exists())
        self.assertFalse(retried["complete"])
        final = self.export()
        self.assertTrue(final["complete"])
        self.assertEqual(self.export(), final)
        self.assertEqual(identity(base), accepted)
        self.assertEqual(identity(self.source), source)
        self.assertEqual([[e["component"] for e in call] for call in self.events],
                         [["base"], ["aluminum_post"], ["aluminum_post"], ["brass_sign"], []])
        self.assertEqual([len(t["attempts"]) for t in final["job"]["tasks"]], [1, 2, 1])
        for task in final["job"]["tasks"]:
            data = (self.dir / task["file"]).read_bytes()
            receipt = task["attempts"][-1]["accepted"]
            self.assertEqual(hashlib.sha256(data).hexdigest(), receipt["sha256"])
            self.assertEqual(receipt["checks"]["extents_mm"], task["specification"]["dimensions_mm"])
            self.assertEqual(receipt["checks"]["volume_mm3"], math.prod(task["specification"]["dimensions_mm"]))
            self.assertEqual(data, (EXAMPLE / task["file"]).read_bytes())
            self.assertEqual(data.count(b"ADVANCED_FACE("), 6)
            self.assertEqual(data.count(b"EDGE_CURVE("), 12)
        if output := os.environ.get("FORMA_CAD_EVIDENCE"):
            dest = Path(output)
            dest.mkdir(parents=True, exist_ok=True)
            for name, value in (("failed", failed), ("dispatches", self.events)):
                (dest / f"{name}.json").write_text(json.dumps(value, indent=2) + "\n", encoding="utf-8")
            for path in [base, post, sign, self.manifest]:
                shutil.copyfile(path, dest / path.name)

    def test_corrupt_solid(self) -> None:
        """Replace a solid with another valid part and verify isolated regeneration."""
        job = self.export()
        base, post, sign = (self.dir / t["file"] for t in job["job"]["tasks"])
        unchanged = identity(base), identity(sign)
        expected = post.read_bytes()
        post.write_bytes(base.read_bytes())
        repaired = self.export()
        self.assertEqual(self.events[-1], [{"component": "aluminum_post", "attempt": 2,
                                          "dispatch": "generate_step"}])
        self.assertIn("damaged", repaired["job"]["tasks"][1]["attempts"][0])
        self.assertEqual(post.read_bytes(), expected)
        self.assertEqual((identity(base), identity(sign)), unchanged)
        base.unlink()
        sign.unlink()
        self.assertFalse(self.export("1")["complete"])
        self.assertTrue(self.export()["complete"])

    def test_proposals_and_provenance(self) -> None:
        """Only the replayed answers supply geometry and provisional labels."""
        phone = json.loads(PHONE.read_bytes())
        phone["result"]["artifact"]["parts"][0]["dimensions_mm"]["width"] = 999
        copy = self.source.with_name("phone.json")
        copy.write_text(json.dumps(phone), encoding="utf-8")
        job = self.export(source=copy)
        for task in job["job"]["tasks"]:
            spec = task["specification"]
            self.assertTrue(spec["assumptions"]["requires_review"])
            self.assertEqual(spec["dimensions_mm"], [100, 100, 5])
        self.export(error="different source")
        data = identity(self.manifest)
        phone["continuation"]["state"]["brief"] = "different project"
        copy.write_text(json.dumps(phone), encoding="utf-8")
        self.export(source=copy, error="Damaged continuation")
        self.export(source=PHONE.with_name("failed.json"), error="completed guided")
        self.assertEqual(identity(self.manifest), data)
        job["job"]["tasks"][0]["file"] = "../other.step"
        self.manifest.write_text(json.dumps(job), encoding="utf-8")
        self.export(source=PHONE, error="Damaged CAD checkpoint")
        self.assertFalse((self.dir.parent / "other.step").exists())

    @unittest.skipUnless(importlib.util.find_spec("OCP"), "optional Open Cascade reader")
    def test_step_round_trip(self) -> None:
        """Check translated solids independently against the original MechanicalIR."""
        from OCP.Bnd import Bnd_Box
        from OCP.BRepBndLib import BRepBndLib
        from OCP.BRepCheck import BRepCheck_Analyzer
        from OCP.BRepGProp import BRepGProp
        from OCP.GProp import GProp_GProps
        from OCP.IFSelect import IFSelect_RetDone
        from OCP.STEPControl import STEPControl_Reader
        from OCP.TopAbs import TopAbs_SOLID

        for source in (self.source, PHONE):
            self.dir = self.dir.parent / source.stem
            self.manifest = self.dir / "cad.json"
            parts = json.loads(source.read_bytes())["result"]["artifact"]["parts"]
            expected = {p["part_definition_id"]: p["dimensions_mm"] for p in parts}
            for task in self.export(source=source)["job"]["tasks"]:
                axes = expected.pop(task["specification"]["id"] + ".part")
                dims = [axes[k] for k in ("width", "height", "thickness")]
                reader = STEPControl_Reader()
                self.assertEqual(reader.ReadFile(str(self.dir / task["file"])), IFSelect_RetDone)
                self.assertEqual(reader.TransferRoots(), 1)
                solid = reader.OneShape()
                self.assertEqual(solid.ShapeType(), TopAbs_SOLID)
                self.assertTrue(BRepCheck_Analyzer(solid).IsValid())
                bounds = Bnd_Box()
                BRepBndLib.AddOptimal_s(solid, bounds, False, False)
                for value, target in zip(bounds.Get(), [0, 0, 0, *dims], strict=True):
                    self.assertAlmostEqual(value, target, places=6)
                props = GProp_GProps()
                BRepGProp.VolumeProperties_s(solid, props)
                self.assertAlmostEqual(props.Mass(), math.prod(dims), places=6)
            self.assertFalse(expected)


if __name__ == "__main__":
    unittest.main()
