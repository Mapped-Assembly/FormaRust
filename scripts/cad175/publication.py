"""Measure P0 durable publication in the real service with the existing lifecycle tests."""
import json
import resource
import sys
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path[:0] = [str(ROOT / "python"), str(ROOT / "tests")]


def main() -> int:
    """Include the maximal child process RSS and reject skipped or empty suites."""
    suite = unittest.defaultTestLoader.loadTestsFromNames([
        "test_native_authoring.NativeAuthoringTests.test_plate_publication",
        "test_native_authoring.NativeAuthoringTests.test_edit_older_pending_pin",
    ])
    result = unittest.TextTestRunner(verbosity=2).run(suite)
    print(json.dumps({"tests": result.testsRun,
                      "peak_kib": resource.getrusage(resource.RUSAGE_CHILDREN).ru_maxrss}))
    return int(not result.wasSuccessful() or bool(result.skipped) or result.testsRun != 2)


if __name__ == "__main__":
    sys.exit(main())
