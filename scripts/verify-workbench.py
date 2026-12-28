"""Offline UI, optional local inference and independent STEP round trips."""
import argparse
import hashlib
import json
import os
from pathlib import Path
from typing import Any

from playwright.sync_api import Page, sync_playwright


def audit(path: Path) -> list[float]:
    """Check every imported solid and measure its volume in mm³."""
    from OCP.BRepCheck import BRepCheck_Analyzer
    from OCP.BRepGProp import BRepGProp
    from OCP.GProp import GProp_GProps
    from OCP.IFSelect import IFSelect_RetDone
    from OCP.STEPControl import STEPControl_Reader
    from OCP.TopAbs import TopAbs_SOLID
    from OCP.TopExp import TopExp_Explorer
    reader = STEPControl_Reader()
    assert reader.ReadFile(str(path)) == IFSelect_RetDone
    assert reader.TransferRoots() > 0
    ex = TopExp_Explorer(reader.OneShape(), TopAbs_SOLID)
    volumes = []
    while ex.More():
        part = ex.Current()
        assert BRepCheck_Analyzer(part).IsValid(), path.name
        props = GProp_GProps()
        BRepGProp.VolumeProperties_s(part, props)
        assert props.Mass() > 0
        volumes.append(round(props.Mass(), 5))
        ex.Next()
    assert volumes
    return volumes


def exercise(p: Page, out: Path, model: Path | None) -> dict[str, Any]:
    """Author designs through visible tools, including snap, drag and history."""
    results: dict[str, Any] = {}
    if not p.locator('#wb').count():
        p.click('#workbench')
    p.wait_for_selector('#wb-ink')
    def click(key: str) -> None:
        """Use a workbench control."""
        p.click('#wb-' + key)

    def tool(name: str) -> None:
        """Choose an operation from the ribbon."""
        p.locator('.wb-ribbon').get_by_role('button', name=name, exact=True).click()

    def export(key: str, path: Path) -> None:
        """Download the current document or its assembled STEP."""
        with p.expect_download() as dl:
            click(key)
            assert not p.locator('#wb-status.bad').count(), p.inner_text('#wb-status')
        dl.value.save_as(path)

    def verify(name: str) -> list[float]:
        """Round-trip the current STEP through the external reader."""
        path = out / (name+'.step')
        export('step', path)
        v = audit(path)
        results[name] = v
        print(name, v, flush=True)
        return v

    def select(i: int) -> None:
        """Select a persistent feature ID."""
        p.click(f'#wb-tree [data-id="{i}"]')

    def change(field: str, value: str) -> None:
        """Drive an editable dimension."""
        p.fill(f'[data-field="/feature/{field}"]', value)
        click('apply')

    def sketch(tool_name: str, points: list[tuple[int, int]]) -> None:
        """Draw relative to the center of the current XY view."""
        tool(tool_name)
        box = p.locator('#wb-ink').bounding_box()
        assert box
        for dx, dy in points:
            p.mouse.click(box['x']+box['width']/2+dx, box['y']+box['height']/2+dy)

    def apply(name: str) -> None:
        """Build a feature with its displayed defaults."""
        tool(name)
        click('apply')
        assert not p.locator('#wb-status.bad').count(), p.inner_text('#wb-status')

    click('new')
    sketch('Line', [(-115, 50), (115, 50), (115, -50)])
    sketch('Arc', [(-115, -50), (0, -120)])
    click('close')
    apply('Extrude')
    verify('arc')
    click('new')
    sketch('Rectangle', [(-121, -86), (121, 86)])
    apply('Extrude')
    base = verify('extrusion')[0]
    apply('Fillet')
    assert verify('fillet')[0] < base
    click('undo')
    apply('Chamfer')
    assert verify('chamfer')[0] < base
    click('undo')
    click('undo')
    apply('Sweep')
    verify('sweep')
    click('undo')
    apply('Revolve')
    verify('revolve')
    click('undo')
    sketch('Circle', [(0, 0), (67, 0)])
    apply('Loft')
    verify('loft')
    click('undo')
    select(1)
    apply('Extrude')
    select(2)
    apply('Extrude')
    assert p.locator('#wb-report.bad').count()
    for mode in ('union', 'intersect', 'cut'):
        tool('Boolean')
        p.select_option('[data-field="/feature/mode"]', mode)
        click('apply')
        v = verify(mode)
        if mode == 'union':
            assert abs(v[0] - base) < 0.001
        if mode == 'intersect':
            inner = v[0]
        if mode == 'cut':
            assert abs(base - inner - v[0]) < 0.001
        click('undo')
    click('mate')
    p.select_option('[data-field="/pose/mate"]', 'stack')
    p.select_option('[data-field="/pose/parent"]', '3')
    click('apply')
    assert not p.locator('#wb-report.bad').count()
    click('move')
    box = p.locator('#wb-ink').bounding_box()
    assert box
    x, y = box['x'] + box['width']/2, box['y'] + box['height']/2
    p.mouse.move(x, y - 30)
    p.mouse.down()
    p.mouse.move(x + 90, y - 30, steps=4)
    p.mouse.up()
    export('save', out/'drag.json')
    assert any(n['pose']['x'] for n in json.loads((out/'drag.json').read_text())['nodes'])
    click('sample')
    assert len(verify('bearing')) == 4
    select(1)
    change('width', '-1')
    assert p.locator('#wb-status.bad').count()
    change('width', '110')
    if model:
        p.set_input_files('#wb-gguf', model)
        p.fill('#wb-ask', 'Set width to 120 mm')
        click('suggest')
        p.wait_for_selector('#wb-accept', timeout=180000)
        results['proposal'] = p.inner_text('#wb-answer')
        assert '110 → 120' in results['proposal'], results
        assert p.input_value('[data-field="/feature/width"]') == '110'
        click('accept')
        assert p.input_value('[data-field="/feature/width"]') == '120'
        click('undo')
        assert p.input_value('[data-field="/feature/width"]') == '110'
        click('redo')
        assert p.input_value('[data-field="/feature/width"]') == '120'
        results['gguf_sha256'] = hashlib.sha256(model.read_bytes()).hexdigest()
    change('width', '124')
    v = verify('modified')
    assert abs(v[0] - results['bearing'][0] - 18*70*10) < 0.01
    assert v[1:] == results['bearing'][1:]
    export('save', out/'design.json')
    click('new')
    p.set_input_files('#wb-file', out/'design.json')
    p.wait_for_selector('#wb-tree [data-id="21"]')
    export('step', out/'restored.step')
    assert (out/'modified.step').read_bytes() == (out/'restored.step').read_bytes()
    p.reload()
    if not p.locator('#wb').count():
        p.click('#workbench')
    p.wait_for_selector('#wb-tree [data-id="21"]')
    select(1)
    assert p.input_value('[data-field="/feature/width"]') == '124'
    if model:
        p.set_input_files('#wb-gguf', model)
        p.select_option('#wb-intent', 'extrude')
        p.fill('#wb-ask', 'Extrude the sketch to a height of 24 mm')
        click('suggest')
        p.wait_for_selector('#wb-accept', timeout=180000)
        results['extrude_proposal'] = p.inner_text('#wb-answer')
        assert '0 → 24' in results['extrude_proposal']
        click('accept')
        assert p.input_value('[data-field="/feature/height"]') == '24'
        assert p.locator('#wb-report.bad').count()
        click('undo')
        assert p.locator('#wb-tree button').count() == 21
    return results


def main() -> None:
    """Run the generated HTML in a new offline Chromium profile."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('html', type=Path)
    parser.add_argument('out', type=Path)
    parser.add_argument('--model', type=Path)
    args = parser.parse_args()
    if not __debug__:
        raise ValueError('Enable Python assertions')
    args.out.mkdir(parents=True, exist_ok=False)
    errors: list[str] = []
    with sync_playwright() as pw:
        browser = pw.chromium.launch(executable_path=os.getenv('CHROMIUM'),
                                     args=['--enable-unsafe-swiftshader'])
        page = browser.new_page(offline=True, viewport={'width': 1440, 'height': 875})
        page.on('pageerror', lambda e: errors.append(str(e)))
        page.on('crash', lambda _: errors.append('Chromium renderer crashed'))
        page.on('request', lambda r: errors.append(r.url) if r.url.startswith('http') else None)
        page.set_default_timeout(12000)
        page.goto(args.html.resolve().as_uri())
        try:
            results = exercise(page, args.out, args.model)
        finally:
            if not page.is_closed() and not errors:
                page.screenshot(path=str(args.out/'last.png'))
            print(errors, flush=True)
        assert not errors, errors
        browser.close()
    (args.out/'results.json').write_text(json.dumps(results, indent=2)+'\n')


if __name__ == '__main__':
    main()
