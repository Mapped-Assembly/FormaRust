"""Supervise an installed, virtual articulated-agent demo and retain its evidence."""
from __future__ import annotations

import argparse
import json
import os
from pathlib import Path
import queue
import secrets
import signal
import subprocess
import sys
import threading
import time
from typing import Any, IO
from urllib.parse import urlencode, urlsplit
from urllib.request import build_opener, ProxyHandler
from uuid import uuid4
import webbrowser


class DemoProcesses:
    """Own only this invocation's child processes, pipes and private log files."""

    def __init__(self, directory: Path) -> None:
        """Keep a fresh run directory and cooperative cancellation event."""
        self.directory = directory
        self.children: list[subprocess.Popen[str]] = []
        self.logs: list[IO[str]] = []
        self.stopped = threading.Event()

    def start(self, name: str, command: list[str], env: dict[str, str]) -> tuple[subprocess.Popen[str], queue.Queue[dict[str, Any]]]:
        """Start a process and continuously drain structured stdout without blocking."""
        log = (self.directory / (name + '.log')).open('a')
        self.logs.append(log)
        child = subprocess.Popen(command, cwd=self.directory, env=env, stdin=subprocess.PIPE,
                                 stdout=subprocess.PIPE, stderr=log, text=True, start_new_session=os.name != 'nt',
                                 creationflags=subprocess.CREATE_NEW_PROCESS_GROUP if os.name == 'nt' else 0)
        if os.name == 'nt':
            from .windows_job import Job
            try:
                child._forma_job = Job(child)
            except BaseException:
                child.kill()
                child.wait()
                raise
        self.children.append(child)
        messages: queue.Queue[dict[str, Any]] = queue.Queue()

        def drain() -> None:
            """Retain only structured child messages; EOF is observed through poll()."""
            assert child.stdout is not None
            for line in child.stdout:
                try:
                    value = json.loads(line)
                    if isinstance(value, dict):
                        messages.put(value)
                except ValueError:
                    pass

        threading.Thread(target=drain, daemon=True).start()
        return child, messages

    def message(self, child: subprocess.Popen[str], messages: queue.Queue[dict[str, Any]], timeout: float = 30) -> dict[str, Any]:
        """Wait for startup while observing cancellation and early child failure."""
        deadline = time.monotonic() + timeout
        while time.monotonic() < deadline and not self.stopped.is_set():
            try:
                return messages.get(timeout=.1)
            except queue.Empty:
                if child.poll() is not None:
                    raise RuntimeError('Demo child exited; inspect logs in ' + str(self.directory))
        raise RuntimeError('Demo startup interrupted or timed out')

    def healthy(self, endpoint: str, route: str) -> None:
        """Wait for an actual HTTP response, not just the printed readiness address."""
        opener = build_opener(ProxyHandler({}))
        deadline = time.monotonic() + 30
        while time.monotonic() < deadline and not self.stopped.is_set():
            try:
                with opener.open(endpoint + route, timeout=1) as response:
                    if response.status == 200:
                        return
            except OSError:
                pass
            self.stopped.wait(.1)
        raise RuntimeError('Demo service did not become healthy')

    @staticmethod
    def send(child: subprocess.Popen[str], value: dict[str, Any]) -> None:
        """Send a local, non-secret service handoff to the SDK agent."""
        assert child.stdin is not None
        child.stdin.write(json.dumps(value) + '\n')
        child.stdin.flush()

    @staticmethod
    def stop(child: subprocess.Popen[str]) -> None:
        """Request shutdown, then reap an unresponsive test-owned process."""
        if os.name == 'nt':
            child._forma_job.close()
            child.wait(timeout=10)
            return
        try:
            os.killpg(child.pid, signal.SIGTERM)
        except ProcessLookupError:
            pass
        if child.poll() is None:
            try:
                child.wait(timeout=8)
            except subprocess.TimeoutExpired:
                os.killpg(child.pid, signal.SIGKILL)
                child.wait(timeout=5)
        # Native authoring may outlive a crashed service parent; reap its owned group too.
        try:
            os.killpg(child.pid, signal.SIGKILL)
        except ProcessLookupError:
            pass

    def close(self) -> None:
        """Stop the agent first so it may release before the service hosts disappear."""
        for child in self.children:
            self.stop(child)
            for stream in (child.stdin, child.stdout):
                if stream is not None:
                    stream.close()
        for log in self.logs:
            log.close()


def main() -> None:
    """Launch one fresh virtual run, open its passive dashboard, and retain artifacts."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--bundle', type=Path, required=True)
    parser.add_argument('--data-dir', type=Path, default=Path.home() / '.local/share/forma-agent-demo')
    parser.add_argument('--ui-port', type=int, default=0)
    parser.add_argument('--no-browser', action='store_true')
    parser.add_argument('--once', action='store_true', help='Exit after the two-action demonstration completes')
    parser.add_argument('--author-python', default=sys.executable, help='Installed native author interpreter; defaults to this environment')
    args = parser.parse_args()
    bundle = args.bundle.resolve()
    for name in ('bin/forma-service', 'bin/node', 'ui/index.html', 'scripts/agent-demo.mjs', 'samples/articulated-agent/machine.json'):
        if not (bundle / name).is_file():
            parser.error('Incomplete agent bundle: ' + name)
    manifest = json.loads((bundle / 'manifest.json').read_text())
    if not manifest.get('agent_demo'):
        parser.error('This bundle contains only the static scene demo')
    run_dir = args.data_dir.resolve() / ('run-' + uuid4().hex)
    run_dir.mkdir(parents=True, mode=0o700)
    processes = DemoProcesses(run_dir)
    old_handlers = {sig: signal.signal(sig, lambda *_: processes.stopped.set()) for sig in (signal.SIGTERM, signal.SIGINT)}
    env = {**os.environ, 'PYTHONPATH': '', 'PYTHONUNBUFFERED': '1'}
    env.pop('FORMA_RUNTIME_ADAPTER_TOKEN', None)
    env.pop('FORMA_SCENE_ENDPOINT', None)
    secret = secrets.token_hex(32)
    try:
        agent, events = processes.start('agent', [str(bundle / 'bin/node'), str(bundle / 'scripts/agent-demo.mjs'), str(run_dir), str(args.ui_port)], env)
        listening = processes.message(agent, events)
        if listening.get('event') != 'listening':
            raise RuntimeError('Agent did not expose its observer server')
        origin = listening['origin']
        rust, messages = processes.start('rust', [str(bundle / 'bin/forma-service'), 'serve', '--port', '0', '--data-dir', str(run_dir / 'scenes'),
            '--asset-workspace', str(run_dir / 'forma-workspace'), '--openforma-python', str(Path(args.author_python).absolute()), '--allow-origin', origin],
            {**env, 'FORMA_RUNTIME_ADAPTER_TOKEN': secret})
        endpoint = processes.message(rust, messages)['endpoint']
        processes.healthy(endpoint, '/health')
        host_env = {**env, 'FORMA_RUNTIME_ADAPTER_TOKEN': secret, 'FORMA_SCENE_ENDPOINT': endpoint}

        def control(port: int) -> tuple[subprocess.Popen[str], str]:
            """Start the pinned package's existing control CLI on a fresh runtime epoch."""
            child, replies = processes.start('control', [sys.executable, '-m', 'forma_core.control.serve', '--host', '127.0.0.1', '--port', str(port),
                '--machine-package', str(bundle / 'samples/articulated-agent/machine.json')], host_env)
            address = processes.message(child, replies)['endpoint']
            processes.healthy(address, '/api/control/v2/machines/arm/capabilities')
            return child, address

        host, control_endpoint = control(0)
        processes.send(agent, {'event': 'configure', 'endpoint': endpoint, 'control_endpoint': control_endpoint})
        url = origin + '/?' + urlencode({'runtime': 'rust', 'endpoint': endpoint, 'scene': 'articulated', 'demo': '1'})
        print(json.dumps({'status': 'ready', 'url': url, 'endpoint': endpoint, 'run_dir': str(run_dir), 'versions': manifest}), flush=True)
        if not args.no_browser:
            webbrowser.open(url)
        while not processes.stopped.wait(.1):
            if any(child.poll() is not None for child in (agent, rust, host)):
                raise RuntimeError('Demo process stopped unexpectedly; evidence and logs: ' + str(run_dir))
            try:
                event = events.get_nowait()
            except queue.Empty:
                continue
            if event.get('event') == 'restart-runtime':
                processes.stop(host)
                host, _ = control(int(urlsplit(control_endpoint).port or 0))
                processes.send(agent, {'event': 'runtime-restarted'})
            elif event.get('event') == 'failed':
                raise RuntimeError('SDK demo failed: ' + event.get('message', 'unknown'))
            elif event.get('event') == 'completed':
                print(json.dumps({'status': 'completed', 'url': url, 'evidence': str(run_dir / 'execution.json')}), flush=True)
                if args.once:
                    break
            elif event.get('event') == 'progress':
                print('Demo: ' + event['phase'], file=sys.stderr, flush=True)
    finally:
        processes.close()
        for sig, handler in old_handlers.items():
            signal.signal(sig, handler)


if __name__ == '__main__':
    main()
