"""Process supervision for native authoring services; owns no simulation state."""
from __future__ import annotations

import json
import os
from pathlib import Path
import queue
import signal
import subprocess
import threading
import time
from typing import Any, IO
from urllib.request import build_opener, ProxyHandler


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

