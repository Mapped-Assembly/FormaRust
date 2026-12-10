"""Policy derivation must preserve the physical model and source bytes."""
import hashlib
import importlib.util
import json
from pathlib import Path
import tempfile
import unittest

ROOT=Path(__file__).resolve().parents[1]
spec=importlib.util.spec_from_file_location("regulated",ROOT/"scripts/prepare-regulated-closure.py")
module=importlib.util.module_from_spec(spec)
spec.loader.exec_module(module)

class RegulatedFixtureTests(unittest.TestCase):
    def test_only_policy_and_pins_change(self):
        source=ROOT/"fixtures/grasp-gantry"
        original={f.relative_to(source):f.read_bytes() for f in source.rglob("*") if f.is_file()}
        with tempfile.TemporaryDirectory() as tmp:
            output=Path(tmp)/"derived"
            module.prepare(source,output,"close_gripper","open_gripper",15,.4,1,.65)
            for file,data in original.items():
                self.assertEqual((source/file).read_bytes(),data)
                if str(file) not in ["configuration.json","machine-package.json","observation.json"]:
                    self.assertEqual((output/file).read_bytes(),data)
            config=json.loads((output/"configuration.json").read_text())
            pin=hashlib.sha256(json.dumps(config,sort_keys=True,separators=(",",":")).encode()).hexdigest()
            self.assertEqual(json.loads((output/"observation.json").read_text())["identity"]["configuration_sha256"],pin)
            config.pop("contact_control")
            self.assertEqual(config,json.loads(original[Path("configuration.json")]))
            with self.assertRaises(ValueError):
                module.prepare(source,output,"close_gripper","open_gripper",15,.4,1,.65)
    def test_invalid_policy_does_not_create_output(self):
        with tempfile.TemporaryDirectory() as tmp:
            output=Path(tmp)/"derived"
            for force,rate in [(float("nan"),.4),(0,.4),(15,0),(15,2)]:
                with self.assertRaises(ValueError):
                    module.prepare(ROOT/"fixtures/grasp-gantry",output,"close_gripper","open_gripper",force,rate,1,.65)
                self.assertFalse(output.exists())
