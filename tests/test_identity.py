"""Real-service identity preconditions across restart and workspace replacement."""
from __future__ import annotations

import json
from pathlib import Path
import subprocess
import tempfile
import unittest
from urllib.error import HTTPError
from urllib.request import Request, build_opener, ProxyHandler
from typing import Any

from forma_client import Client, ServiceError
from test_http import BINARY, FIXTURE


class IdentityTests(unittest.TestCase):
    """Reuse the same socket address to expose stale-client identity bugs."""

    def setUp(self) -> None:
        """Allocate two independent durable workspaces."""
        self.temp = tempfile.TemporaryDirectory()
        self.root = Path(self.temp.name)
        self.port = 0
        self.start(self.root / 'a')

    def start(self, directory: Path) -> None:
        """Launch an owner, preserving the original port on subsequent starts."""
        self.process = subprocess.Popen(
            [str(BINARY), 'serve', '--port', str(self.port), '--data-dir', str(directory),
             '--allow-origin', 'http://localhost:5173'],
            stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True,
        )
        assert self.process.stdout
        line = self.process.stdout.readline()
        self.endpoint = json.loads(line)['endpoint']
        self.port = int(self.endpoint.rsplit(':', 1)[1])
        self.client = Client(self.endpoint)

    def stop(self) -> None:
        """Release the owned service and socket."""
        self.process.terminate()
        self.process.communicate(timeout=5)

    def tearDown(self) -> None:
        """Dispose of the process and test data."""
        self.stop()
        self.temp.cleanup()

    def raw(self, headers: dict[str, str]) -> tuple[int, dict[str, Any]]:
        """Attempt creation without the client's automatic handshake."""
        req = Request(self.endpoint + '/v1/scenes', data=json.dumps({
            'format': 'oi', 'scene_id': 'unauthorized', 'document': FIXTURE,
        }).encode(), headers={'Content-Type': 'application/json', **headers})
        try:
            response = build_opener(ProxyHandler({})).open(req)
        except HTTPError as error:
            response = error
        with response:
            return response.status, json.load(response)

    def test_restart_and_replacement_reject_stale_writes(self) -> None:
        """Even identical scene IDs/revisions at the same address require explicit reconnection."""
        before = self.client.health()['identity']
        self.client.load_oi('same', FIXTURE)
        self.client.save('same', 0)
        stale = self.client
        self.stop()
        self.start(self.root / 'a')
        after = self.client.health()['identity']
        self.assertEqual(before['workspace_id'], after['workspace_id'])
        self.assertNotEqual(before['session_id'], after['session_id'])
        self.client.open_saved('same')
        for action in (stale.health, lambda: stale.move('same', 'table-01', 0, (9, 0, 0), (0, 0, 0), command_id='old')):
            with self.assertRaises(ServiceError) as caught:
                action()
            self.assertEqual(caught.exception.code, 'IDENTITY_MISMATCH')
        self.assertEqual(self.client.snapshot('same')['revision'], 0)
        self.stop()
        self.start(self.root / 'b')
        self.client.load_oi('same', FIXTURE)
        with self.assertRaises(ServiceError):
            stale.save('same', 0)
        with self.assertRaises(ServiceError):
            Client(self.endpoint, expected_workspace_id=before['workspace_id']).health()
        self.client.move('same', 'table-01', 0, (2, 0, 0), (0, 0, 0), command_id='new')
        self.assertEqual(self.client.snapshot('same')['revision'], 1)

    def test_missing_partial_and_incorrect_identity_fail_before_creation(self) -> None:
        """Raw callers cannot bypass the handshake by omitting one or both headers."""
        identity = self.client.health()['identity']
        for headers, code in [({}, 'IDENTITY_REQUIRED'),
                              ({'X-Forma-Workspace': identity['workspace_id']}, 'IDENTITY_REQUIRED'),
                              ({'X-Forma-Workspace': 'wrong', 'X-Forma-Session': identity['session_id']}, 'IDENTITY_MISMATCH')]:
            status, body = self.raw(headers)
            self.assertEqual(status, 409)
            self.assertEqual(body['error']['code'], code)
            with self.assertRaises(ServiceError):
                self.client.snapshot('unauthorized')
        status, _ = self.raw({'X-Forma-Workspace': identity['workspace_id'], 'X-Forma-Session': identity['session_id']})
        self.assertEqual(status, 200)
