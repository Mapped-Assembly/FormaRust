"""Red until the coupled runtime supplies independently measured evidence."""
import json
import os
import unittest
from pathlib import Path
from reference import targets
from score import score


class RuntimeAcceptance(unittest.TestCase):
    """Check the runtime channels separately so one gap cannot mask another."""

    @classmethod
    def setUpClass(cls) -> None:
        """Read only candidate measurements, never fall back to reference data."""
        path = Path(os.getenv("FORMA_WINCH_REPORT", "target/winch433.json"))
        cls.actual = json.loads(path.read_text()) if path.exists() else {}
        cls.expected = targets()

    def check_channels(self, *names: str) -> None:
        """Run the frozen scorer over each requested experiment."""
        for name in names:
            with self.subTest(name=name):
                if name not in self.actual:
                    self.fail(f"missing runtime evidence: {name}")
                score(self.actual[name], self.expected[name], name)

    def test_steady(self) -> None:
        """Require measured load, ratio and source responses."""
        self.check_channels("nominal", "light", "heavy", "weak", "fast", "slow")

    def test_motion(self) -> None:
        """Require coupled work and unplug transients."""
        self.check_channels("lift", "unplug")

    def test_protection(self) -> None:
        """Require fuse characterization and temperature measurements."""
        self.check_channels("short", "sustained", "limited", "warm", "cooled", "fuse_s", "thermal_s")


if __name__ == "__main__":
    unittest.main()
