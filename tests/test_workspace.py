"""Real passive workspace startup, persistence and failure boundaries."""
from __future__ import annotations

import importlib.util
import json
import os
from pathlib import Path
import queue
import shutil
import socket
import subprocess
import sys
import tempfile
import threading
import unittest
from forma_client import Client, ServiceError
from forma_client.workspace import read_config, workspace_status
from test_http import BINARY


@unittest.skipUnless(importlib.util.find_spec('cadquery') and importlib.util.find_spec('forma_core'), 'Installed native workspace dependencies required')
class WorkspaceTests(unittest.TestCase):
    """Run the real installed client and Rust service with a minimal static UI."""

    def setUp(self) -> None:
        """Prepare isolated bundle/workspace locations without source-specific scene fixtures."""
        self.temp = tempfile.TemporaryDirectory()
        self.root = Path(self.temp.name)
        self.bundle = self.root / 'bundle'
        (self.bundle / 'bin').mkdir(parents=True)
        (self.bundle / 'ui').mkdir()
        shutil.copy2(BINARY, self.bundle / 'bin/forma-service')
        (self.bundle / 'ui/index.html').write_text('<!doctype html><title>Fixture UI</title>')
        (self.bundle / 'manifest.json').write_text(json.dumps({'protocol':'1','workspace_launcher':{'version':1}}))
        self.workspace = self.root / 'project'
        self.processes: list[subprocess.Popen[str]] = []

    def tearDown(self) -> None:
        """Release only test-owned launchers and temporary files."""
        for process in self.processes:
            if process.poll() is None:
                process.terminate()
            process.communicate(timeout=20)
        self.temp.cleanup()

    def command(self, ui_port: int = 0) -> list[str]:
        """Use the installed lifecycle implementation without requiring a CLI source import."""
        return [sys.executable, '-c', 'import sys;from pathlib import Path;from forma_client.workspace import start_workspace;start_workspace(Path(sys.argv[1]),Path(sys.argv[2]),ui_port=int(sys.argv[3]),open_browser=False)', str(self.workspace), str(self.bundle), str(ui_port)]

    def start(self) -> tuple[subprocess.Popen[str], dict]:
        """Wait for actual readiness and retain the process for explicit shutdown."""
        process = subprocess.Popen(self.command(), cwd=self.root, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
        self.processes.append(process)
        lines: queue.Queue[str] = queue.Queue()
        assert process.stdout
        threading.Thread(target=lambda: lines.put(process.stdout.readline()), daemon=True).start()
        line = lines.get(timeout=35)
        if not line:
            self.fail(process.communicate(timeout=5)[1])
        return process, json.loads(line)

    def stop(self, process: subprocess.Popen[str]) -> None:
        """Verify graceful shutdown succeeds and closes its child processes."""
        process.terminate()
        _, error = process.communicate(timeout=20)
        self.assertEqual(process.returncode, 0, error)

    def test_empty_duplicate_checkpoint_restart_and_missing_scene(self) -> None:
        """Startup is passive, duplicate invocations reuse identity, and shutdown preserves edits."""
        process, first = self.start()
        client = Client(first['endpoint'])
        scene = client.snapshot('workspace')
        self.assertEqual(scene['instances'], [])
        self.assertIsNone(first['machine_runtime'])
        self.assertEqual(workspace_status(self.workspace)['status'], 'ready')
        duplicate = subprocess.run(self.command(), capture_output=True, text=True, timeout=35)
        self.assertEqual(duplicate.returncode, 0, duplicate.stderr)
        self.assertEqual(json.loads(duplicate.stdout)['status'], 'already_running')
        self.assertEqual(json.loads(duplicate.stdout)['identity'], first['identity'])
        region = {'id':'zone','name':'Work zone','parent_id':None,'transform':{'translation_m':[1,0,1],'rotation_xyz_deg':[0,0,0]},'size_xz_m':[1,1]}
        client.command('workspace',0,{'operation':'create_region','region':region},command_id='create-zone')
        before = client.snapshot('workspace')
        self.stop(process)
        self.assertEqual(workspace_status(self.workspace)['status'],'stopped')
        with self.assertRaises(ServiceError): Client(first['endpoint']).health()
        restarted, second = self.start()
        self.assertEqual(Client(second['endpoint']).snapshot('workspace'),before)
        self.assertEqual(second['identity']['workspace_id'],first['identity']['workspace_id'])
        self.assertNotEqual(second['identity']['session_id'],first['identity']['session_id'])
        self.stop(restarted)
        saved = self.workspace / '.forma/scenes' / ('workspace'.encode().hex()+'.json')
        saved.unlink()
        failed = subprocess.run(self.command(),capture_output=True,text=True,timeout=35)
        self.assertNotEqual(failed.returncode,0)
        self.assertIn('refusing to replace',failed.stderr)
        self.assertFalse(saved.exists())

    def test_occupied_ui_and_corrupt_configuration_preserve_other_state(self) -> None:
        """Requested port conflicts never kill another listener or reset bad config."""
        with socket.socket() as listener:
            listener.bind(('127.0.0.1',0));listener.listen()
            failed = subprocess.run(self.command(listener.getsockname()[1]),capture_output=True,text=True,timeout=35)
            self.assertNotEqual(failed.returncode,0)
            self.assertGreater(listener.fileno(),0)
        config = self.workspace / '.forma/workspace.json'
        config.write_text('{bad json')
        with self.assertRaises(ValueError):read_config(config)
        failed = subprocess.run(self.command(),capture_output=True,text=True,timeout=35)
        self.assertNotEqual(failed.returncode,0)
        self.assertEqual(config.read_text(),'{bad json')
