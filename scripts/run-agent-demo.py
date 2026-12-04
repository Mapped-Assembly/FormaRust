"""Install the bundled wheels offline once, then start the articulated demonstration."""
from __future__ import annotations

import json
import os
from pathlib import Path
import platform
import subprocess
import sys


def main() -> None:
    """Bootstrap an isolated environment with no source checkouts or runtime downloads."""
    bundle = Path(__file__).resolve().parent
    manifest = json.loads((bundle / 'manifest.json').read_text())
    required = manifest.get('agent_demo', {})
    if platform.system() != 'Linux' or platform.machine() != 'x86_64' or required.get('python') != f'{sys.version_info.major}.{sys.version_info.minor}':
        raise SystemExit(f"Use Linux/WSL2 x86_64 with Python {required.get('python')} for this bundle")
    environment = bundle / '.agent-venv'
    python = environment / 'bin/python'
    marker = environment / 'installed.json'
    fingerprint = (bundle / 'manifest.json').read_text()
    if not marker.exists() or marker.read_text() != fingerprint:
        subprocess.run([sys.executable, '-m', 'venv', str(environment)], check=True, stdout=sys.stderr)
        subprocess.run([str(python), '-m', 'pip', 'install', '--no-index', '--find-links', str(bundle / 'wheels'),
                        'forma-rust-client==0.1.0', 'openforma[control]', 'cadquery==2.8.0', 'cadquery-ocp==7.9.3.1.1',
                        'fastapi==0.141.1', 'starlette==1.6.0'], check=True, stdout=sys.stderr)
        marker.write_text(fingerprint)
    os.execv(str(python), [str(python), '-m', 'forma_client.agent_demo', '--bundle', str(bundle), *sys.argv[1:]])


if __name__ == '__main__':
    main()
