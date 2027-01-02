"""Regression controls for the installed project coverage check."""

import json
import unittest

import inventory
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
        self.assertEqual(len(self.report["cases"]), 55)
        self.assertEqual(len(set(self.report["rejected_inputs"])), 129)
        projects.check(self.report, "new")

    def test_installed_report_gate(self) -> None:
        """Exercise validator-only changes and preserve evidence on a failed check."""
        workflow = inventory.read(inventory.ROOT / ".github/workflows/release-wheel.yml")
        paths = workflow["on"]["pull_request"]["paths"]
        for name in ("projects.py", "projects.json"):
            self.assertIn(f"scripts/ci/{name}", paths)
        steps = workflow["jobs"]["clean"]["steps"]
        check, = (i for i, step in enumerate(steps) if "scripts/ci/projects.py" in step.get("run", ""))
        stage, = (i for i, step in enumerate(steps) if "scripts/stage_release.py" in step.get("run", ""))
        self.assertLess(check, stage)
        self.assertEqual(steps[check]["if"], "runner.os == 'Linux'")
        self.assertEqual(steps[stage].get("if", "success()"), "success()")
        for prefix in ("offline-html-", "asset-slide-"):
            upload, = (s for s in steps if s.get("with", {}).get("name", "").startswith(prefix))
            self.assertEqual(upload["if"], "always()")
            self.assertEqual(upload["with"]["if-no-files-found"], "error")

    def test_production_evidence(self) -> None:
        """Both interrupted production trials must survive the installed join."""
        cases = self.report["cases"]
        for name in ("brackets-clear", "gantry-freight-clear"):
            with self.subTest(case=name):
                resume = cases[name].pop("production_resume")
                with self.assertRaisesRegex(ValueError, "production_resume"):
                    projects.check(self.report)
                cases[name]["production_resume"] = resume
        cases["brackets-weak-press"]["motion"] = "completed"
        with self.assertRaisesRegex(ValueError, "brackets-weak-press.motion"):
            projects.check(self.report)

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

    def test_product_ancestry_controls(self) -> None:
        """Require independent input and ancestry challenges on each product."""
        ids = self.report["rejected_inputs"]
        for product in ("mill", "microquad"):
            for field in ("input_ids", "lineage"):
                name = f"{product}_forged_{field}"
                with self.subTest(name=name):
                    ids.remove(name)
                    with self.assertRaisesRegex(ValueError, name):
                        projects.check(self.report)
                    ids.append(name)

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
