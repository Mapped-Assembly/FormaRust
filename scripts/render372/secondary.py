"""Compare M5 worker transport, material rasterization and chart seeks offline."""
import argparse
import base64
import gzip
import json
import os
import subprocess
from pathlib import Path

from playwright.sync_api import sync_playwright

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
BROWSER = ROOT / 'bindings/browser'


def source(ref: str, path: str) -> str:
    """Read a pinned reference or the current checkout."""
    if not ref:
        return (ROOT / path).read_text()
    return subprocess.check_output(['git', 'show', f'{ref}:{path}'], cwd=ROOT, text=True)


def segment(text: str, start: str, end: str) -> str:
    """Extract the shipped functions without booting unrelated application code."""
    return text[text.index(start):text.index(end, text.index(start))]


def encode(path: Path) -> str:
    """Encode binary worker assets for the offline page."""
    return base64.b64encode(path.read_bytes()).decode()


def main() -> None:
    """Run identical workloads on baseline and candidate, retaining all samples."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--base', default='', help='Compare with a pre-M5 git revision')
    parser.add_argument('--real', action='store_true', help='Also run built WASM and MuJoCo slide')
    parser.add_argument('--output', type=Path, default=ROOT / 'target/secondary.json')
    args = parser.parse_args()
    refs = [args.base, '']
    material = [segment(source(ref, 'scripts/html/viewer.html'), 'function drawMaterial', 'function setupCad')
                for ref in refs]
    chart = [segment(source(ref, 'crates/forma-core/src/replay_viewer.html'),
                     '// Two parallel planes', 'function pause()') for ref in refs]
    script = (HERE / 'secondary.mjs').read_text()
    with sync_playwright() as pw:
        browser = pw.chromium.launch(executable_path=os.getenv('CHROMIUM'))
        report = dict(browser=browser.version, base=args.base, runs=[])
        for ref in (refs if args.base else ['']):
            worker = source(ref, 'bindings/browser/worker.js')
            host = segment(source(ref, 'bindings/browser/index.js'), 'export function openWorkerRuntime',
                           '/** Initialize WASM once')
            page = browser.new_page(offline=True)
            inputs = dict(host=host, worker=worker, material=material, chart=chart, optimized=not ref, cold=not args.base)
            result = page.evaluate(script, inputs)
            page.close()
            if args.real:
                bundle = subprocess.run([ROOT / 'bindings/studio/node_modules/.bin/esbuild', '--bundle',
                                         '--format=iife', '--external:node:*', '--external:module',
                                         '--define:import.meta.url=location.href'], input=worker, cwd=BROWSER,
                                        check=True, capture_output=True, text=True)
                real = dict(files={p.name: encode(p) for p in (ROOT / 'fixtures/runtime-slide').iterdir()},
                            forma=base64.b64encode(gzip.compress((BROWSER / 'pkg/forma_wasm_bg.wasm').read_bytes(), compresslevel=1)).decode(),
                            mujoco=encode(BROWSER / 'node_modules/@mujoco/mujoco/mujoco.wasm'))
                page = browser.new_page(offline=True)
                result['slide'] = page.evaluate(script, dict(inputs, worker=bundle.stdout, real=real))
                page.close()
            print(json.dumps(result), flush=True)
            report['runs'].append(result)
        browser.close()
    if args.real and args.base:
        before, after = [run['slide'] for run in report['runs']]
        if before['final'] != after['final']:
            raise AssertionError('Slide final pose, feedback or receipts diverged')
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(json.dumps(report, indent=2) + '\n')


if __name__ == '__main__':
    main()
