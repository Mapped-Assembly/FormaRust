"""Install the bundled wheels offline once, then start the articulated demonstration."""
from __future__ import annotations

from forma_portable import lock_file, environment_python, handoff
import json
import os
from pathlib import Path
import platform
import subprocess
import sys


def main(module: str) -> None:
    """Bootstrap an isolated environment with no source checkouts or runtime downloads."""
    bundle = Path(__file__).resolve().parent
    manifest = json.loads((bundle / 'manifest.json').read_text())
    required = manifest.get('workspace_launcher') or manifest.get('agent_demo', {})
    if platform.system() not in {'Linux', 'Windows'} or platform.machine().lower() not in {'x86_64', 'amd64'} or required.get('python') != f'{sys.version_info.major}.{sys.version_info.minor}':
        raise SystemExit(f"Use Linux/WSL2 or Windows x86_64 with Python {required.get('python')} for this bundle")
    environment = bundle / ('.forma-venv' if manifest.get('workspace_launcher') else '.agent-venv')
    python = environment_python(environment)
    marker = environment / 'installed.json'
    fingerprint = (bundle / 'manifest.json').read_text()
    with (bundle / '.bootstrap.lock').open('a+') as lock:
        lock_file(lock)
        if not marker.exists() or marker.read_text() != fingerprint:
            subprocess.run([sys.executable, '-m', 'venv', str(environment)], check=True, stdout=sys.stderr)
            subprocess.run([str(python), '-m', 'pip', 'install', '--no-index', '--find-links', str(bundle / 'wheels'),
                            'forma-rust-client==0.1.0', 'openforma[control]', 'cadquery==2.8.0', 'cadquery-ocp==7.9.3.1.1',
                            'fastapi==0.141.1', 'starlette==1.6.0'], check=True, stdout=sys.stderr)
            marker.write_text(fingerprint)
    handoff([str(python), '-m', module, *sys.argv[1:], '--bundle', str(bundle)])

