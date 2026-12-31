"""Offline negative tests for the portability evidence collector."""
from __future__ import annotations

from copy import deepcopy
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest

from evidence import body_force, compare, digest, matrix, verify
from run import BASELINE, inputs


class EvidenceTests(unittest.TestCase):
    """Keep missing evidence and false parity from turning into successful checks."""

    def test_pins(self) -> None:
        """A matching filename or size alone must never qualify a consumer."""
        with TemporaryDirectory() as directory:
            path = Path(directory) / "test.tgz"
            path.write_bytes(b"abc")
            pin = {"url": "https://example.invalid/test.tgz", "version": "1",
                   "bytes": 3, "sha256": digest(path)}
            verify(path, pin)
            for key in pin:
                with self.subTest(missing=key), self.assertRaisesRegex(ValueError, "Incomplete"):
                    verify(path, {k: v for k, v in pin.items() if k != key})
            path.write_bytes(b"xyz")
            with self.assertRaisesRegex(ValueError, "SHA-256"):
                verify(path, pin)

    def test_sparse_contact(self) -> None:
        """Require complete contact coverage before interpreting an absent force as zero."""
        obs = {"body_contact_pairs_complete": 1, "contact_pairs_complete": 1,
               'body_contact:["gate","pallet"]': 9.0}
        feedback = {"observations": obs}
        self.assertEqual(body_force(feedback, "pallet", "gate"), 9.0)
        self.assertEqual(body_force(feedback, "pallet", "fork"), 0)
        for key in ("body_contact_pairs_complete", "contact_pairs_complete"):
            with self.subTest(key=key), self.assertRaises(AssertionError):
                body_force({"observations": {**obs, key: 0}}, "pallet", "fork")

    def test_scope(self) -> None:
        """Count gaps and never infer standalone Python or SDK coverage."""
        passed = {"scene-edit-reopen": [h for h in BASELINE["hosts"] if h != "python-local"],
                  "advisory-planning": ["native"], "eco-water-tracer": ["native", "python-http"]}
        result = matrix(BASELINE, passed)
        self.assertEqual((result["verified"], result["declared"]), (3, 49))
        self.assertEqual(result["rows"]["scene-edit-reopen"]["node-npm"], "experimental")
        self.assertEqual(result["rows"]["scene-edit-reopen"]["python-http"], "remote-only")
        with self.assertRaisesRegex(ValueError, "Incomplete"):
            passed["scene-edit-reopen"].remove("node-npm")
            matrix(BASELINE, passed)

    def test_rejection_drift(self) -> None:
        """Localize intermediate changes even when both final snapshots agree."""
        commands = inputs()["commands"]
        self.assertEqual(commands[0], commands[5])
        self.assertEqual(commands[0]["command_id"], commands[6]["command_id"])
        self.assertNotEqual(commands[0], commands[6])
        steps = [{"state": {"revision": n}, "receipt": n} for n in range(1, 6)]
        steps.append({"state": {"revision": 5}, "receipt": 1})
        for code in ("COMMAND_ID_REUSED", "REVISION_CONFLICT"):
            steps.append({"state": {"revision": 5}, "error": code})
        reference = {"steps": steps, "reopened": {"revision": 5}}
        bad = deepcopy(reference)
        bad["steps"][6]["state"]["revision"] = 6
        with self.assertRaisesRegex(ValueError, r"node-npm: .*steps\[6\].state.revision"):
            compare(reference, {"node-npm": bad}, "")
        with self.assertRaisesRegex(ValueError, "frozen v1"):
            compare(reference, {"node-npm": reference}, "0" * 64)


if __name__ == "__main__":
    unittest.main()
