"""Mutation checks for migration coverage without running project commands."""

from __future__ import annotations

import csv
import unittest
from io import StringIO

from verify import BASELINE, FIELDS, INSTALLED, PROJECT_INPUTS, discover, verify


class InventoryTests(unittest.TestCase):
    """Exercise the CSV boundary against a synthetic Git index."""

    def setUp(self) -> None:
        """Construct distinct historical and installed projects."""
        self.files = {"scripts/show.py", "fixtures/model.xml"}
        self.rows = {
            name: [
                name,
                mode,
                "fixtures/model.xml",
                "unavailable"
                if mode in {"missing", "retired"}
                else "python scripts/show.py",
                "Rust",
                "motion",
                "no transfer",
                "test model",
                "#126 P3",
            ]
            for name, mode in BASELINE.items()
        }
        for name, (phase, mode) in INSTALLED.items():
            project = name.removeprefix("installed-")
            folder = f"fixtures/projects126/{project}"
            inputs = [f"{folder}/{path}" for path in PROJECT_INPUTS[mode]]
            self.files.update(inputs)
            self.rows[name] = [
                name,
                mode,
                " ".join(inputs),
                f'"$BUNDLE/bin/forma-service" live project "$BUNDLE/{folder}" '
                f'target/project-{project} --html "$BUNDLE/runtime/live-kit"',
                "Rust",
                "motion",
                "no fabrication",
                "data only",
                phase,
            ]

    def check(self) -> int:
        """Exercise the real parser and the project coverage check."""
        table = StringIO()
        csv.writer(table).writerows([FIELDS, *self.rows.values()])
        table.seek(0)
        return sum(verify(table, self.files).values())

    def test_catalog(self) -> None:
        """The historical rows and installed inputs each have their own entries."""
        self.assertEqual(self.check(), len(BASELINE) + len(INSTALLED))

    def test_installed_coverage(self) -> None:
        """The one-carton example cannot absorb the shipping yard's markers."""
        yard = self.rows.pop("installed-shipping-yard")
        self.rows["installed-yard"][2] += " " + yard[2]
        with self.assertRaisesRegex(ValueError, "missing installed projects"):
            self.check()

    def test_installed_command(self) -> None:
        """Reject custom drivers, fixture substitutions and missing exports."""
        line = self.rows["installed-transfer-line"]
        for command in (
            "python scripts/show.py",
            line[3].replace("projects126/transfer-line", "projects126/yard"),
            line[3].split(" --html")[0],
        ):
            with self.subTest(command=command), self.assertRaisesRegex(
                ValueError, "installed live project"
            ):
                line[3] = command
                self.check()

    def test_installed_evidence(self) -> None:
        """Require each project's own evidence, mode, live command and phase."""
        for name, wrong_mode in (
            ("installed-shipping-yard", "mixed"),
            ("installed-locator", "study"),
            ("installed-moisture", "physics"),
            ("installed-mill", "ledger"),
            ("installed-brackets", "ledger"),
            ("installed-gantry-brackets", "ledger"),
            ("installed-gantry-freight", "ledger"),
            ("installed-gantry-shelter", "ledger"),
            ("installed-microquad", "replay"),
            ("installed-lab", "ledger"),
            ("installed-warehouse", "ledger"),
            ("installed-contention", "ledger"),
        ):
            row = self.rows[name]
            sources = row[2].split()
            mutations = [
                (1, wrong_mode),
                (2, self.rows["installed-yard"][2]),
                (3, self.rows["installed-comparison"][3]),
                (8, "#126 P1"),
            ]
            for path in sources:
                mutations.append((2, " ".join(p for p in sources if p != path)))
            for column, value in mutations:
                previous = row[column]
                with self.subTest(name=name, column=column, value=value):
                    with self.assertRaisesRegex(ValueError, name):
                        row[column] = value
                        self.check()
                row[column] = previous

    def test_unregistered(self) -> None:
        """New host and project markers must have corresponding rows."""
        new = {
            "fixtures/unseen/project.json",
            "bindings/studio/new.html",
            "crates/b/examples/test.rs",
            "fixtures/arm/machine-package.json",
            "scripts/html/verify_new.py",
        }
        self.assertEqual(discover(new), new)
        self.files.update(new)
        with self.assertRaisesRegex(ValueError, "unregistered"):
            self.check()

    def test_missing_sources(self) -> None:
        """Deleting the source or driver must invalidate the recorded command."""
        for name in sorted(self.files):
            with self.subTest(name=name), self.assertRaises(ValueError):
                self.files.remove(name)
                self.check()
            self.files.add(name)

    def test_false_upgrade(self) -> None:
        """Keep historical mixed, replay and numerical classifications intact."""
        for name in (
            "transfer-123-archive",
            "mixed-transfer-123",
            "installed-comparison",
            "moisture-retention",
            "textile-mill",
            "mill-packaging",
            "mill-xy",
        ):
            with self.subTest(name=name), self.assertRaisesRegex(
                ValueError, f"expected {BASELINE[name]}"
            ):
                self.rows[name][1] = "physics"
                self.check()
            self.rows[name][1] = BASELINE[name]

    def test_unavailable(self) -> None:
        """A retired or missing demo cannot use the installed yard as a substitute."""
        for name in ("lab-process", "microquad-assembly", "shipping-yard-visit"):
            with self.subTest(name=name), self.assertRaisesRegex(
                ValueError, "unavailable"
            ):
                self.rows[name][3] = self.rows["installed-shipping-yard"][3]
                self.check()
            self.rows[name][3] = "unavailable"

    def test_incomplete(self) -> None:
        """The unsupported steps must be explicit."""
        self.rows["transfer-line-124"][6] = ""
        with self.assertRaisesRegex(ValueError, "incomplete"):
            self.check()
