"""Exercise the release matrix join without starting a physics engine."""

import json
import unittest
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest.mock import Mock, patch

import verify_projects as projects


def sample_trial(browser: Mock, service: Path, kit: Path, source: Path,
                 out: Path, variant: str) -> projects.Json:
    """Create distinct, deterministic seed and return files for each variant."""
    native = out / "native"
    native.mkdir(parents=True)
    start, end = native / "start.forma.zip", native / "final.forma.zip"
    start.write_text(out.name)
    end.write_text(out.name + "-final")
    return {"tick": 1, "seed_sha256": projects.digest(start),
            "checkpoint_sha256": projects.digest(end)}


class PartitionTests(unittest.TestCase):
    """Ensure a partial or mixed matrix cannot qualify the release."""

    def setUp(self) -> None:
        """Simulate each worker writing its installed evidence."""
        tmp = TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = root = Path(tmp.name)
        self.service = root / "service"
        self.service.write_bytes(b"native")
        (root / "runtime.json").write_text('{}')
        (root / "joined").mkdir()
        browser = Mock(version="test")
        with patch.object(projects, "trial", sample_trial), patch("builtins.print"):
            for group in projects.GROUPS:
                projects.write_shard(browser, self.service, root, root,
                                     root / f"projects-{group}", group)
            self.serial = projects.run_cases(browser, self.service, root, root, root, None)

    def collect(self) -> projects.Json:
        """Use the same collector as the release job."""
        return projects.collect_cases(self.root, self.root / "joined", self.service,
                                      self.root, "test")

    def test_serial_equivalence(self) -> None:
        """Every case must survive partitioning exactly once."""
        self.assertEqual(self.collect(), self.serial)

    def test_missing_case(self) -> None:
        """Reject an omitted adverse case."""
        path = self.root / "projects-production/shard.json"
        report = json.loads(path.read_bytes())
        del report["cases"]["gantry-freight-low-stack"]
        path.write_text(json.dumps(report))
        with self.assertRaisesRegex(ValueError, "coverage"):
            self.collect()

    def test_wrong_build(self) -> None:
        """Reject evidence for another binary."""
        self.service.write_bytes(b"different")
        with self.assertRaisesRegex(ValueError, "Incompatible"):
            self.collect()

    def test_corrupt_return(self) -> None:
        """Reject changed checkpoint bytes."""
        (self.root / "projects-routing/warehouse-clear/native/final.forma.zip").write_bytes(b"x")
        with self.assertRaisesRegex(ValueError, "Checkpoint mismatch"):
            self.collect()


if __name__ == "__main__":
    unittest.main()
