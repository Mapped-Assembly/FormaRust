"""Exercise local generation, feature editing, STEP and MuJoCo WASM from one disk file."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import runpy
from typing import Any
from xml.etree import ElementTree

from playwright.sync_api import Page, expect, sync_playwright

GUIDED = runpy.run_path(str(Path(__file__).with_name('verify-browser-studio.py')))
AUDIT = runpy.run_path(str(Path(__file__).with_name('verify-workbench.py')))['audit']


def sha(path: Path) -> str:
    """Hash bytes without reserializing floating point inputs."""
    with path.open('rb') as stream:
        return hashlib.file_digest(stream, 'sha256').hexdigest()


def read(path: Path) -> Any:
    """Read a browser export."""
    return json.loads(path.read_bytes())


def complete(page: Page) -> None:
    """Require actual runtime receipts, surfacing worker errors immediately."""
    page.wait_for_function("""() => document.querySelector('#state')?.textContent === 'Complete'
                            || !!document.querySelector('#note.error')""", timeout=900000)
    assert not page.locator('#note.error').count(), page.inner_text('#note')
    expect(page.locator('#receipt')).to_have_text('4 / 4 actions verified')


def capture(page: Page, folder: Path, edited: bool) -> None:
    """Download the current simulation and all of its pinned inputs."""
    folder.mkdir()
    for key in ('cad.json', 'model.xml', 'task.json', 'machine-package.json',
                'configuration.json', 'assembly.step', 'design.forma.json' if edited else 'frame.json'):
        GUIDED['download'](page, f'a[download="{key}"]', folder/key)
    GUIDED['download'](page, '#audit', folder/'simulation.json')


def exercise(page: Page, app: Path, model: Path | None, out: Path) -> None:
    """Use an empty profile, make two edits and prove source preservation."""
    page.goto(app.as_uri())
    expect(page.locator('#engine')).to_contain_text('Browser WASM')
    expect(page.locator('#projects option')).to_have_count(1)
    if model:
        page.set_input_files('#gguf', model)
        page.fill('#brief', GUIDED['BRIEF'])
        page.click('#build')
    else:
        page.click('#saved')
    page.wait_for_url('**#*')
    complete(page)
    original = page.url
    checkpoint = GUIDED['raw_checkpoint'](page)
    (out/'checkpoint.json').write_text(checkpoint)
    capture(page, out/'before', False)
    print('Baseline completed', flush=True)
    page.click('#workbench')
    expect(page.locator('#wb-motion')).to_have_value('linear')
    page.click('#wb-tree [data-id="3"]')
    width = page.locator('[data-field="/feature/width"]')
    expect(width).to_have_value('100')
    width.fill('260')
    page.click('#wb-simulate')
    expect(page.locator('#wb-status')).to_contain_text('Apply')
    page.click('#wb-apply')
    page.click('#wb-simulate')
    expect(page.locator('#wb-status')).to_contain_text('travel')
    assert page.url == original
    width.fill('140')
    page.click('#wb-apply')
    page.click('#wb-tree [data-id="5"]')
    depth = page.locator('[data-field="/feature/depth"]')
    expect(depth).to_have_value('5.5')
    depth.fill('24')
    page.click('#wb-apply')
    expect(page.locator('#wb-status')).to_contain_text('floor')
    depth.fill('8')
    page.click('#wb-apply')
    page.click('#wb-model')
    GUIDED['download'](page, '#wb-step', out/'workbench.step')
    page.screenshot(path=out/'edit.png')
    page.click('#wb-simulate')
    page.wait_for_selector('#wb', state='detached')
    complete(page)
    assert page.url != original
    expect(page.locator('#gguf')).to_have_value('')
    capture(page, out/'after', True)
    page.screenshot(path=out/'revised.png')
    print('Edited simulation completed', flush=True)
    page.reload()
    complete(page)
    capture(page, out/'restored', True)
    page.click('#workbench')
    page.click('#wb-tree [data-id="3"]')
    expect(width).to_have_value('140')
    page.click('#wb-tree [data-id="5"]')
    expect(depth).to_have_value('8')
    page.click('#wb-back')
    page.click('#previousRevision')
    page.wait_for_url(original)
    complete(page)
    assert GUIDED['raw_checkpoint'](page) == checkpoint
    GUIDED['download'](page, 'a[download="assembly.step"]', out/'original.step')
    assert sha(out/'original.step') == sha(out/'before/assembly.step')


def verify(out: Path) -> dict[str, Any]:
    """Verify geometry, inertia, travel, package digests and measured positions."""
    old, new = out/'before', out/'after'
    baseline = GUIDED['verify'](old)
    assert sha(out/'workbench.step') == sha(new/'assembly.step')
    for k in ('assembly.step', 'model.xml', 'task.json', 'configuration.json',
              'machine-package.json', 'cad.json', 'design.forma.json'):
        assert sha(new/k) == sha(out/'restored'/k), k
        if k != 'design.forma.json':
            assert sha(old/k) != sha(new/k), k
    cfg, cad = read(new/'configuration.json'), read(new/'cad.json')
    for artifact in cfg['artifacts']:
        assert sha(new/artifact['path']) == artifact['sha256']
    assert sha(new/'design.forma.json') == cfg['cad_source_sha256'] == cad['source_sha256']
    assert sha(new/'assembly.step') == cad['assembly_sha256']
    assert cad['travel_limit'] == 54 and read(old/'cad.json')['travel_limit'] == 72
    assert AUDIT(old/'assembly.step') == [457600, 165000]
    assert AUDIT(new/'assembly.step') == [457600, 230400]
    assert abs(cad['moving_mass_kg'] - (140*80*22 - 50*40*8)*2.7e-6) < 1e-9
    xml = ElementTree.parse(new/'model.xml')
    inertial = xml.find(".//body[@name='part_1']/inertial")
    assert inertial is not None and abs(float(inertial.attrib['mass'])-0.62208) < 1e-9
    assert abs(float(inertial.attrib['pos'].split()[2]) + 0.007*16000/230400) < 1e-9
    mesh = xml.find(".//mesh[@name='solid_1']")
    assert mesh is not None
    values = list(map(float, mesh.attrib['vertex'].split()))
    assert abs(max(values[::3])-min(values[::3])-0.140) < 1e-9
    assert any(abs(z-0.003) < 1e-9 for z in values[2::3])
    positions = []
    for folder in (new, out/'restored'):
        sim = read(folder/'simulation.json')
        assert sim['report']['status'] == 'completed' and len(sim['model']['meshes']) == 2
        assert sim['model']['configuration_sha256'] == read(new/'task.json')['configuration_sha256']
        positions = []
        for receipt, target in zip(sim['report']['receipts'], [48, 0, -48, 0], strict=True):
            obs = receipt['observations']
            assert receipt['status'] == 'completed' and receipt['dwell_s'] >= 0.199
            assert abs(obs['body:part_0:x_mm']) < 1e-9
            assert abs(obs['body:part_1:x_mm']-target) < 0.15
            positions.append(obs['body:part_1:x_mm'])
    return dict(brief=baseline['brief'], mujoco=sim['engine'], before_x_mm=baseline['observed_x_mm'],
                after_x_mm=positions, stock_width_mm=[100, 140], pocket_depth_mm=[5.5, 8],
                moving_mass_kg=[read(old/'cad.json')['moving_mass_kg'], cad['moving_mass_kg']],
                limit_mm=[72, 54], step_sha256=[sha(old/'assembly.step'), sha(new/'assembly.step')],
                restored_identical=True, source_preserved=True)


def main() -> None:
    """Pass --model for live inference or omit it for the embedded checkpoint."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('html', type=Path)
    parser.add_argument('out', type=Path)
    parser.add_argument('--model', type=Path)
    args = parser.parse_args()
    if not __debug__:
        raise RuntimeError('Run with assertions enabled')
    args.out.mkdir(parents=True)
    errors: list[str] = []
    with sync_playwright() as pw:
        browser = pw.chromium.launch(executable_path=os.getenv('CHROMIUM'),
                                     args=['--enable-unsafe-swiftshader'])
        context = browser.new_context(offline=True, service_workers='block',
                                      viewport={'width': 1440, 'height': 1024})
        context.on('request', lambda r: errors.append(r.url) if r.url.startswith(('http:', 'https:')) else None)
        page = context.new_page()
        page.on('pageerror', lambda e: errors.append(str(e)))
        page.set_default_timeout(25000)
        try:
            exercise(page, args.html.resolve(), args.model, args.out)
        finally:
            print(errors, flush=True)
            browser.close()
        assert not errors, errors
        result = verify(args.out)
        result.update(offline=True, external_requests=[], chromium=browser.version,
                      model_sha256=sha(args.model) if args.model else None, html_sha256=sha(args.html))
        (args.out/'results.json').write_text(json.dumps(result, indent=2)+'\n')
        print(json.dumps(result, indent=2))


if __name__ == '__main__':
    main()
