"""Installed demo supervision keeps its own process tree bounded on failure/shutdown."""
from __future__ import annotations

import os
from pathlib import Path
import sys
import tempfile
import time
import unittest
from forma_client.processes import DemoProcesses


@unittest.skipUnless(sys.platform == 'linux', 'Linux process-group lifecycle')
class DemoLifecycleTests(unittest.TestCase):
    """Exercise real children rather than mocking termination signals."""

    def test_shutdown_terminates_native_descendant(self) -> None:
        """A child native author cannot survive its supervised service's shutdown."""
        with tempfile.TemporaryDirectory() as root:
            supervisor = DemoProcesses(Path(root))
            program = "import subprocess,sys,json,time; p=subprocess.Popen([sys.executable,'-c','import time;time.sleep(60)']);print(json.dumps({'pid':p.pid}),flush=True);time.sleep(60)"
            child, messages = supervisor.start('fixture', [sys.executable, '-c', program], dict(os.environ))
            pid = supervisor.message(child, messages)['pid']
            supervisor.close()
            stat = Path(f'/proc/{pid}/stat')
            for _ in range(50):
                try:
                    state = stat.read_text().rsplit(')', 1)[1].split()[0]
                except (FileNotFoundError, ProcessLookupError):
                    # Linux may reap the process after open but before read.
                    break
                if state == 'Z':
                    break
                time.sleep(.02)
            else:
                self.fail('Native descendant is still running')
            self.assertIsNotNone(child.poll())

    def test_early_exit_fails_startup_and_keeps_log(self) -> None:
        """A failed dependency cannot leave startup waiting indefinitely."""
        with tempfile.TemporaryDirectory() as root:
            supervisor = DemoProcesses(Path(root))
            child, messages = supervisor.start('failed', [sys.executable, '-c', 'raise RuntimeError("fixture")'], dict(os.environ))
            try:
                with self.assertRaisesRegex(RuntimeError, 'exited'):
                    supervisor.message(child, messages, timeout=2)
            finally:
                supervisor.close()
            self.assertIn('fixture', (Path(root) / 'failed.log').read_text())
