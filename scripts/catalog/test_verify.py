"""Mutation checks for migration coverage without running project commands."""

from __future__ import annotations

import csv
import unittest
from io import StringIO

from verify import BASELINE, FIELDS, discover, verify


class InventoryTests(unittest.TestCase):
    """Exercise the CSV boundary against a synthetic Git index."""

    def setUp(self) -> None:
        """Construct one complete row per historical baseline."""
        self.files = {"scripts/show.py", "fixtures/model.xml"}
        self.rows = {
            name: [
                name,
                mode,
                "fixtures/model.xml",
                "unavailable" if mode == "missing" else "python scripts/show.py",
                "Rust",
                "motion",
                "no transfer",
                "test model",
                "#126 P3",
            ]
            for name, mode in BASELINE.items()
        }

    def check(self) -> int:
        """Exercise the real parser and the project coverage check."""
        table = StringIO()
        csv.writer(table).writerows([FIELDS, *self.rows.values()])
        table.seek(0)
        return sum(verify(table, self.files).values())

    def test_catalog(self) -> None:
        """A complete inventory has one row for every baseline."""
        self.assertEqual(self.check(), len(BASELINE))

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
        """Changing a playback claim requires a reviewed evidence boundary."""
        self.rows["transfer-123-archive"][1] = "physics"
        with self.assertRaisesRegex(ValueError, "expected replay"):
            self.check()

    def test_unavailable(self) -> None:
        """A missing project cannot be qualified by naming a different example."""
        self.rows["microquad-assembly"][3] = "python scripts/show.py"
        with self.assertRaisesRegex(ValueError, "unavailable"):
            self.check()

    def test_incomplete(self) -> None:
        """The unsupported steps must be explicit."""
        self.rows["transfer-line-124"][6] = ""
        with self.assertRaisesRegex(ValueError, "incomplete"):
            self.check()
