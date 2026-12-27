"""Replay a guided housing in offline WASM and validate its exports in native Rust."""
import argparse
import base64
import hashlib
import json
import math
from pathlib import Path
import subprocess
from typing import Any

from playwright.sync_api import Page
from step_browser import run_offline

ROOT = Path(__file__).resolve().parents[1]
SAMPLE = ROOT / 'evidence/guided-constraints'


def relations(page: Page) -> dict[str, int]:
    """Compare manual loads and proposed graphs from identical two-body seeds."""
    cases = {
        'coincident': (3, {}), 'distance': (5, {'value': 10}),
        'plane': (3, {'value': 10}), 'parallel': (4, {}),
        'perpendicular': (5, {'v': [1, 0, 0.1]}),
        'angle': (5, {'v': [1, 0, 1.1], 'value': 45}),
        'concentric': (2, {}), 'revolute': (1, {}),
        'prismatic': (1, {}), 'fixed': (0, {}),
    }
    result = {}
    for kind, (dof, fields) in cases.items():
        mate = dict(kind=kind, a=2, b=3, source=kind, **fields)
        if kind in ('coincident', 'revolute', 'fixed'):
            mate['p'] = [0, 0, 10]
        report = page.evaluate("""mate => {
            const parts = [
                {id:1, feature:{kind:'rectangle', x:0, y:0, width:4, height:4}},
                {id:2, feature:{kind:'extrude', profile:1, height:4}},
                {id:3, feature:{kind:'extrude', profile:1, height:4}, pose:{x:1,z:9,pitch:3}}
            ];
            const graph = {grounded:[2], constraints:[mate]};
            const manual = new api.CadDocument(), proposed = new api.CadDocument();
            const edit = (doc, rev, cmd) => JSON.parse(doc.edit(rev, JSON.stringify(cmd), false)).scene;
            try {
                const a = edit(manual, 0, {op:'load', nodes:[...parts, {id:4,
                    feature:{kind:'assembly', ...graph}}]});
                edit(proposed, 0, {op:'load', nodes:parts});
                const b = edit(proposed, 1, {op:'solve', id:4, ...graph});
                if (JSON.stringify(a) !== JSON.stringify(b)) throw Error(mate.kind);
                return b.solver;
            } finally { manual.free(); proposed.free(); }
        }""", mate)
        assert report['dof'] == dof, (kind, report)
        assert report['max_mm'] <= 1e-6 and report['max_angular_error'] <= 1e-8, report
        result[kind] = report['dof']
    return result


def replay(page: Page, out: Path) -> dict[str, Any]:
    """Resume after a conflicting proposal, preserving the first two solids."""
    source = json.loads((SAMPLE / 'source.json').read_bytes())
    state = dict(format='forma.studio-v1', motion='inspection', choices=0,
                 source=source, cad=None, solids=[])
    encoded = json.dumps(state, sort_keys=True, separators=(',', ':'), ensure_ascii=False)
    checkpoint = dict(state=state, sha256=hashlib.sha256(encoded.encode()).hexdigest())
    replies = [json.loads(r['raw_content']) for r in json.loads((SAMPLE / 'requests.json').read_bytes())]
    replies[2]['mates']['base']['roll_deg'] = -10.25  # deliberately also has quarter_turns
    replies[3]['mates']['base'] = dict(parent_face='right', roll_deg=-10.25)
    page.wait_for_function('!!window.api')
    result = page.evaluate("""([checkpoint, replies]) => {
        let job = api.Studio.restore(JSON.stringify(checkpoint));
        const tasks = [];
        for (const [i, answer] of replies.entries()) {
            const turn = JSON.parse(job.next('recorded'));
            tasks.push(turn.task);
            if (i === 3 && !JSON.stringify(turn.findings).includes('Specify only one'))
                throw Error(JSON.stringify(turn.findings));
            const before = JSON.parse(job.checkpoint()).state.solids;
            job.answer(JSON.stringify(answer));
            const saved = job.checkpoint();
            const after = JSON.parse(saved).state.solids;
            if (before.some((part, j) => part !== after[j]) || (i === 2 && after.length !== 2))
                throw Error('Accepted solids changed during retry');
            job.free();
            job = api.Studio.restore(saved);
        }
        const files = JSON.parse(job.next('recorded')).files;
        return {tasks, files, checkpoint: job.checkpoint()};
    }""", [checkpoint, replies])
    assert result['tasks'] == ['feature/' + s for s in ('base', 'lid', 'panel', 'panel', 'cover')]
    files = result['files']
    for name in ('assembly.step', 'model.xml', '003-panel.step', 'cad.json'):
        (out / name).write_text(files[name])
    (out / 'checkpoint.json').write_text(result['checkpoint'])
    panel = json.loads(files['cad.json'])['features_and_mates'][2]
    angle = math.radians(-10.25)
    assert math.dist(panel['pose']['axes'][0], [0, math.cos(angle), math.sin(angle)]) < 1e-12
    assert abs(panel['contact_area_mm2']['base'] - 1500) < 1e-6
    return dict(relations=relations(page), tasks=result['tasks'], panel=panel['pose'], area_mm2=panel['contact_area_mm2']['base'])


def main() -> None:
    """Build a self-contained browser test from production wasm-bindgen output."""
    if not __debug__:
        raise ValueError('Enable Python assertions')
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('out', type=Path)
    parser.add_argument('--reference', action='store_true',
                        help='Measure an existing run with OCP and MuJoCo in a separate test environment')
    args = parser.parse_args()
    out = args.out.resolve()
    if args.reference:
        import runpy
        import mujoco as mj

        reader = runpy.run_path(str(ROOT / 'scripts/verify-kernel.py'))
        solids = reader['check_instances'](out / '003-panel.step', [(102., 40., 30.)], 6000.)
        model = mj.MjModel.from_xml_path(str(out / 'model.xml'))
        data = mj.MjData(model)
        mj.mj_forward(model, data)
        angle = math.radians(-10.25)
        axis = data.geom('cell_2_0').xmat.reshape(3, 3)[:, 0].tolist()
        assert math.dist(axis, (0, math.cos(angle), math.sin(angle))) < 1e-12
        (out / 'reference.json').write_text(json.dumps(dict(solids=solids, axis=axis), indent=2) + '\n')
        return
    out.mkdir(parents=True, exist_ok=True)
    pkg = ROOT / 'bindings/browser/pkg'
    module = (pkg / 'forma_wasm.js').read_text()
    blob = base64.b64encode((pkg / 'forma_wasm_bg.wasm').read_bytes()).decode()
    html = out / 'guided.html'
    html.write_text(f"""<!doctype html><script type="module">
        {module}
        await __wbg_init({{module_or_path:Uint8Array.from(atob('{blob}'), c=>c.charCodeAt(0))}});
        window.api = {{Studio, CadDocument}};
        </script>""")
    result = run_offline(html, out, lambda page: replay(page, out))
    subprocess.run(['cargo', 'run', '--locked', '-p', 'forma-core', '--example',
                    'verify_studio_parts', '--', '--guided-only', str(out)], cwd=ROOT, check=True)
    (out / 'results.json').write_text(json.dumps(result, indent=2) + '\n')


if __name__ == '__main__':
    main()
