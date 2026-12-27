"""Check authoring compatibility independently of the optional CAD installation."""
from __future__ import annotations

import json
import os
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory
from types import SimpleNamespace
import unittest
from unittest.mock import patch

from forma_client.authoring import AdapterError, check_authoring, CLIENT_VERSION, SUPPORTED_OPENFORMA
from forma_client.portable import executable
from forma_client.workspace import start_workspace


class ClientCompatibilityTests(unittest.TestCase):
    """Reject a mixed installation before launching processes or mutating a project."""

    def test_conflicting_import(self) -> None:
        """Matching distribution metadata alone cannot authorize a shadowed module."""
        versions = {"openforma": SUPPORTED_OPENFORMA, "forma-rust-client": CLIENT_VERSION}
        with patch("forma_client.authoring.version", side_effect=versions.__getitem__), \
                patch.dict(sys.modules, {"forma_core": SimpleNamespace(__version__="0.0.0")}):
            with self.assertRaises(AdapterError) as error:
                check_authoring()
        self.assertEqual(error.exception.code, "DEPENDENCY_VERSION")
        self.assertIn("imported 0.0.0", str(error.exception))
        self.assertIn(SUPPORTED_OPENFORMA, str(error.exception))

    @unittest.skipUnless(sys.platform in {"linux", "win32"}, "workspace host required")
    @patch.dict(os.environ, FORMA_WORKSPACE_AUTHORING="legacy")
    def test_workspace_failure_is_non_mutating(self) -> None:
        """A failed isolated preflight is visible before workspace creation."""
        with TemporaryDirectory() as directory:
            root = Path(directory)
            (root / "manifest.json").write_text(json.dumps({"protocol": "1", "workspace_launcher": {"version": 1}}))
            (root / "bin").mkdir()
            (root / "bin" / executable("forma-service")).touch()
            (root / "ui").mkdir()
            (root / "ui/index.html").touch()
            failed = subprocess.CompletedProcess([], 1, stderr="DEPENDENCY_VERSION: use matching wheels")
            with patch("forma_client.workspace.subprocess.run", return_value=failed) as run:
                with self.assertRaisesRegex(ValueError, "DEPENDENCY_VERSION: use matching wheels"):
                    start_workspace(root / "project", root, open_browser=False)
            self.assertEqual(run.call_args.args[0], [sys.executable, "-I", "-m", "forma_client.authoring", "--check"])
            self.assertFalse((root / "project").exists())
