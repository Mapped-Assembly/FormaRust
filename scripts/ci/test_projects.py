"""Regression controls for the installed project coverage check."""

import json
import unittest

import projects


class ProjectCoverage(unittest.TestCase):
    """Exercise report drift without running a second physics suite."""

    def setUp(self) -> None:
        """Assemble minimal positive evidence from the frozen case list."""
        self.report = json.loads(projects.BASELINE.read_bytes(), object_pairs_hook=projects.unique)
        self.report.update(schema_id="forma.renderer-independence/1", runtime={"revision": "new"})
        for case in self.report["cases"].values():
            case.update(projects.PARITY, webgl_draws={"headless": 0, "three": 1})

    def test_complete(self) -> None:
        """Either producer may report the full inventory in any order."""
        self.report["rejected_inputs"].reverse()
        self.assertEqual(len(self.report["cases"]), 44)
        self.assertEqual(len(set(self.report["rejected_inputs"])), 107)
        projects.check(self.report, "new")

    def test_case_ids(self) -> None:
        """Reject duplicate JSON keys and substitutions even at unchanged counts."""
        with self.assertRaisesRegex(ValueError, "duplicate key yard-clear"):
            json.loads('{"yard-clear": {}, "yard-clear": {}}', object_pairs_hook=projects.unique)
        cases = self.report["cases"]
        cases["unreviewed"] = cases.pop("rotary-blocked")
        with self.assertRaisesRegex(ValueError, "rotary-blocked.*unreviewed"):
            projects.check(self.report)

    def test_negative_controls(self) -> None:
        """A repeated rejection cannot fill the place of another negative test."""
        ids = self.report["rejected_inputs"]
        ids[ids.index("wrong_owner")] = "wrong_unit"
        with self.assertRaisesRegex(ValueError, "wrong_owner.*wrong_unit"):
            projects.check(self.report)

    def test_outcomes(self) -> None:
        """Catch changed decisions, missing resume evidence and stale candidate kits."""
        with self.assertRaisesRegex(ValueError, "revision"):
            projects.check(self.report, "old")
        case = self.report["cases"]["warehouse-recovered"]
        for field, wrong in (("accepted", 1), ("exact_native_checkpoint", False),
                             ("motion", "timed_out"), ("jam_resume", None)):
            with self.subTest(field=field), self.assertRaisesRegex(ValueError, field):
                original = case[field]
                case[field] = wrong
                projects.check(self.report)
            case[field] = original


if __name__ == "__main__":
    unittest.main()
