"""Persistent passive workspace lifecycle; Rust remains the sole scene authority."""
from __future__ import annotations

from .portable import lock_file, executable
import time
from functools import partial
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
import json
import os
from pathlib import Path
import signal
import subprocess
import sys
import threading
from typing import Any
from urllib.parse import urlsplit
from uuid import uuid4
import webbrowser

from . import Client, ServiceError
from .processes import DemoProcesses


class WorkspaceHandler(SimpleHTTPRequestHandler):
    """The installed dashboard discovers its own launcher, without URL plumbing."""

    def __init__(self, *args: Any, connection: dict[str, Any], **kwargs: Any) -> None:
        self.launcher_connection = connection
        super().__init__(*args, **kwargs)

    def workspace_connection(self, *, head: bool = False) -> bool:
        if urlsplit(self.path).path != '/.well-known/forma-workspace':
            return False
        body = json.dumps(self.launcher_connection, allow_nan=False).encode()
        self.send_response(200)
        self.send_header('Content-Type', 'application/json')
        self.send_header('Cache-Control', 'no-store')
        self.send_header('Content-Length', str(len(body)))
        self.end_headers()
        if not head:
            self.wfile.write(body)
        return True

    def do_GET(self) -> None:
        if not self.workspace_connection():
            super().do_GET()

    def do_HEAD(self) -> None:
        if not self.workspace_connection(head=True):
            super().do_HEAD()


def previous_ui_port(metadata: Path) -> int:
    """Reuse the existing workspace URL on restart; explicit CLI ports override it."""
    try:
        value = json.loads((metadata / 'services.json').read_text())
        url = urlsplit(value['url'])
        if url.scheme == 'http' and url.hostname == '127.0.0.1' and not url.username and not url.password:
            return url.port or 0
    except (OSError, ValueError, KeyError, TypeError):
        pass
    return 0


def write_json(path: Path, value: dict[str, Any]) -> None:
    """Atomically replace launcher metadata, never scene or runtime state."""
    temporary = path.with_suffix('.tmp')
    with temporary.open('w') as stream:
        json.dump(value, stream, indent=2, allow_nan=False)
        stream.write('\n')
        stream.flush()
        os.fsync(stream.fileno())
    temporary.replace(path)


def read_config(path: Path) -> dict[str, Any]:
    """Reject unsupported/corrupt workspace configuration without resetting it."""
    value = json.loads(path.read_text())
    if (not isinstance(value, dict) or set(value) != {'version', 'scene_id', 'service_workspace_id'}
            or type(value['version']) is not int or value['version'] != 1 or value['scene_id'] != 'workspace'
            or value['service_workspace_id'] is not None and not isinstance(value['service_workspace_id'], str)):
        raise ValueError('Unsupported workspace.json; preserve it and use the matching launcher version')
    return value


def workspace_status(workspace: Path) -> dict[str, Any]:
    """Check the workspace lock and exact live Rust identity; stale URLs are never reused."""
    metadata = workspace / '.forma'
    if not (metadata / 'launcher.lock').exists():
        return {'status': 'not_started', 'workspace': str(workspace)}
    with (metadata / 'launcher.lock').open('r+') as lock:
        try:
            lock_file(lock, blocking=False)
        except BlockingIOError:
            pass
        else:
            return {'status': 'stopped', 'workspace': str(workspace)}
        try:
            value = json.loads((metadata / 'services.json').read_text())
            if value.get('status') != 'ready':
                return {'status': value.get('status', 'starting'), 'workspace': str(workspace)}
            client = Client(value['endpoint'], timeout=1, expected_workspace_id=value['identity']['workspace_id'])
            if client.health()['identity'] != value['identity']:
                raise ValueError('Service identity changed')
            return value
        except (OSError, ValueError, KeyError, ServiceError):
            return {'status': 'unavailable', 'workspace': str(workspace)}


def checkpoint(client: Client, scene_id: str) -> None:
    """Save the current revision on graceful shutdown, without replaying any edits."""
    for _ in range(3):
        scene = client.snapshot(scene_id)
        try:
            client.save(scene_id, scene['revision'])
            return
        except ServiceError as error:
            if error.code != 'REVISION_CONFLICT':
                raise
    raise RuntimeError('Concurrent writes prevented shutdown checkpoint; explicitly saved work remains intact')


def start_workspace(workspace: Path, bundle: Path, *, port: int = 0, ui_port: int = 0, open_browser: bool = True) -> None:
    """Start/open one workspace, report readiness, and stop only this invocation's services."""
    if sys.platform not in {'linux', 'win32'}:
        raise ValueError('This workspace launcher currently supports Linux/WSL2 and Windows')
    if not all(0 <= number <= 65535 for number in (port, ui_port)):
        raise ValueError('Ports must be between 0 and 65535; zero selects an available port')
    manifest = json.loads((bundle / 'manifest.json').read_text())
    if manifest.get('workspace_launcher', {}).get('version') != 1 or manifest.get('protocol') != '1':
        raise ValueError('Select a compatible workspace bundle; a demonstration-only archive is not sufficient')
    for name in ('bin/' + executable('forma-service'), 'ui/index.html'):
        if not (bundle / name).is_file():
            raise ValueError('Incomplete workspace bundle: missing ' + name)
    backend = os.environ.get('FORMA_WORKSPACE_AUTHORING', 'rust')
    if backend not in ('rust', 'legacy'):
        raise ValueError('FORMA_WORKSPACE_AUTHORING must be rust or legacy')
    adapter_args: list[str] = []
    if backend == 'legacy':
        check = subprocess.run([sys.executable, '-I', '-m', 'forma_client.authoring', '--check'],
                               capture_output=True, text=True, timeout=30)
        if check.returncode:
            raise ValueError('Legacy authoring is unavailable. ' + check.stderr.strip()[-2000:])
        adapter_args = ['--openforma-python', sys.executable]
    metadata = workspace / '.forma'
    metadata.mkdir(parents=True, exist_ok=True)
    with (metadata / 'launcher.lock').open('a+') as lock:
        try:
            lock_file(lock, blocking=False)
        except BlockingIOError:
            existing = workspace_status(workspace)
            if existing['status'] != 'ready':
                raise RuntimeError('Workspace is already starting or unavailable; inspect its .forma/logs directory')
            if existing.get('authoring_backend') != backend:
                raise RuntimeError('Authoring backend differs. Stop the running workspace before switching.')
            print(json.dumps({**existing, 'status': 'already_running'}), flush=True)
            if open_browser:
                webbrowser.open(existing['url'])
            return
        config_path = metadata / 'workspace.json'
        config = read_config(config_path) if config_path.exists() else {'version': 1, 'scene_id': 'workspace', 'service_workspace_id': None}
        write_json(config_path, config)
        launch_id = uuid4().hex
        logs = metadata / 'logs' / launch_id
        logs.mkdir(parents=True)
        processes = DemoProcesses(logs)
        ui: ThreadingHTTPServer | None = None
        ui_started = False
        client: Client | None = None
        ready = False
        failure: BaseException | None = None
        ui_port = ui_port or previous_ui_port(metadata)
        info: dict[str, Any] = {'version': 1, 'status': 'starting', 'workspace': str(workspace), 'launch_id': launch_id, 'logs': str(logs)}
        if ui_port:
            info['url'] = f'http://127.0.0.1:{ui_port}/'
        write_json(metadata / 'services.json', info)
        previous = {sig: signal.signal(sig, lambda *_: processes.stopped.set()) for sig in (signal.SIGTERM, signal.SIGINT)}
        try:
            connection: dict[str, Any] = {}
            ui = ThreadingHTTPServer(('127.0.0.1', ui_port), partial(
                WorkspaceHandler, directory=str(bundle / 'ui'), connection=connection))
            origin = f'http://127.0.0.1:{ui.server_port}'
            env = {**os.environ, 'PYTHONPATH': '', 'PYTHONUNBUFFERED': '1'}
            env.pop('FORMA_RUNTIME_ADAPTER_TOKEN', None)
            env.pop('FORMA_SCENE_ENDPOINT', None)
            env['FORMA_AGENT_HISTORY'] = str((metadata / 'agent-history').resolve())
            if manifest.get('embodied_agent', {}).get('version') == 1:
                env.update(FORMA_AGENT_RUNNER=str(bundle.resolve() / 'bin' / executable('live_reasoning')),
                           FORMA_AGENT_TRIAL=str(bundle.resolve() / 'agent'),
                           FORMA_AGENT_PYTHON=sys.executable,
                           FORMA_AGENT_EVALUATOR=str(bundle.resolve() / 'agent/evaluate.py'))
            child, messages = processes.start('rust', [str(bundle / 'bin' / executable('forma-service')), 'serve', '--port', str(port),
                '--data-dir', str(metadata / 'scenes'), '--asset-workspace', str(workspace / 'forma-workspace'),
                *adapter_args, '--allow-origin', origin], env)
            endpoint = processes.message(child, messages)['endpoint']
            processes.healthy(endpoint, '/health')
            client = Client(endpoint, expected_workspace_id=config['service_workspace_id'])
            health = client.health()
            if health['protocol_version'] != '1' or not health['durable']:
                raise RuntimeError('Incompatible or nonpersistent Rust service')
            if client.capabilities()['asset_jobs'].get('authoring_backend') != backend:
                raise RuntimeError('Service did not confirm the requested authoring backend')
            identity = health['identity']
            scene_id = config['scene_id']
            saved = metadata / 'scenes' / (scene_id.encode().hex() + '.json')
            if saved.exists():
                client.open_saved(scene_id)
            elif config['service_workspace_id'] is not None:
                raise RuntimeError('Saved workspace scene is missing; refusing to replace it with an empty scene')
            else:
                client.load_snapshot({'schema_version': '0.1.0', 'id': scene_id, 'revision': 0,
                    'coordinates': {'units': 'm', 'up_axis': 'Y', 'handedness': 'right'},
                    'room_width_depth_height_m': [6, 5, 3], 'assets': [], 'instances': [], 'regions': [], 'source_oi': None})
                client.save(scene_id, 0)
            config['service_workspace_id'] = identity['workspace_id']
            write_json(config_path, config)
            connection.update(version=1, endpoint=endpoint, scene_id=scene_id,
                              workspace_id=identity['workspace_id'])
            threading.Thread(target=ui.serve_forever, daemon=True).start()
            ui_started = True
            processes.healthy(origin, '/')
            info.update(status='ready', endpoint=endpoint, identity=identity, scene_id=scene_id,
                        url=origin + '/',
                        authoring=True, authoring_backend=backend, machine_runtime=None, bundle=str(bundle))
            write_json(metadata / 'services.json', info)
            ready = True
            print(json.dumps(info), flush=True)
            if open_browser:
                webbrowser.open(info['url'])
            while not processes.stopped.wait(.2):
                request = metadata / 'stop.json'
                if request.exists() and json.loads(request.read_text()).get('launch_id') == launch_id:
                    processes.stopped.set()
                    break
                if child.poll() is not None:
                    raise RuntimeError('Rust service exited; reopen explicitly after inspecting the preserved logs')
        except BaseException as error:
            failure = error
            raise
        finally:
            try:
                if ui_started and ui:
                    ui.shutdown()
                if ui:
                    ui.server_close()
                if ready and client and failure is None:
                    checkpoint(client, config['scene_id'])
            except BaseException as error:
                failure = error
                raise
            finally:
                processes.close()
                write_json(metadata / 'services.json', {**info, 'status': 'failed' if failure else 'stopped'})
                for sig, handler in previous.items():
                    signal.signal(sig, handler)


def stop_workspace(workspace: Path) -> dict[str, Any]:
    """Request a checkpoint and owned-process shutdown from the verified launcher."""
    state = workspace_status(workspace)
    if state['status'] in {'stopped', 'not_started'}:
        return state
    if state['status'] != 'ready':
        raise RuntimeError('Workspace is not ready; inspect logs before stopping any process')
    write_json(workspace / '.forma/stop.json', {'launch_id': state['launch_id']})
    deadline = time.monotonic() + 45
    while time.monotonic() < deadline:
        if workspace_status(workspace)['status'] == 'stopped':
            result = json.loads((workspace / '.forma/services.json').read_text())
            if result.get('status') == 'failed':
                raise RuntimeError('Shutdown checkpoint failed; inspect workspace logs')
            return {'status': 'stopped', 'workspace': str(workspace)}
        time.sleep(.1)
    raise RuntimeError('Workspace shutdown timed out; inspect logs')
