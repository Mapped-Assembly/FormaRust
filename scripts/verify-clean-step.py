"""Exercise the standalone STEP importer before installing any CAD comparison tools."""
import argparse
from importlib.util import find_spec
import json
from pathlib import Path
from time import sleep
from typing import Any

from playwright.sync_api import Page, expect, sync_playwright

FIXTURES = Path(__file__).resolve().parents[1] / 'fixtures'


def invalid_inputs(pins: str) -> dict[str, tuple[str, str]]:
    """Perturb the pinned mapped assembly one failure class at a time."""
    end = 'ENDSEC;\nEND-ISO'
    cycle = pins.replace('(#81,#82)', '(#91)').replace(end, """
#90=SHAPE_REPRESENTATION('',(#11,#81,#82,#93),#83);
#91=MAPPED_ITEM('',#92,#85);
#92=REPRESENTATION_MAP(#11,#90);
#93=MAPPED_ITEM('',#92,#85);
""" + end)
    extra = range(100, 131)
    many = pins.replace('(#81,#82)', '(#81,#82,' + ','.join(f'#{n}' for n in extra) + ')')
    many = many.replace(end, ''.join(f"#{n}=MAPPED_ITEM('',#84,#85);\n" for n in extra) + end)
    return {
        'reference': (pins.replace('#84,#85', '#84,#999999'), 'Broken STEP reference'),
        'cycle': (cycle, 'Cyclic STEP assembly'),
        'units': (pins.replace('#72,#73,#74', '#69,#72,#73,#74'), 'Ambiguous STEP length units'),
        'orientation': (pins.replace('#54,.T.', '#54,.F.'), 'Inverted STEP cap'),
        'surface': (pins.replace('CYLINDRICAL_SURFACE', 'CONICAL_SURFACE'), 'Unsupported STEP surface'),
        'limit': (many, 'Too many STEP solids'),
    }


def verify(page: Page, native: Path, out: Path) -> dict[str, Any]:
    """Check native sheet parity, stock counts and atomic rejection through Studio."""
    if not page.locator('#wb').count():
        page.click('#workbench')
    page.wait_for_selector('#wb-ink')
    assert page.evaluate('!navigator.onLine')

    def download(button: str, name: str) -> bytes:
        """Collect a UI download at a rate supported by Chromium."""
        sleep(0.11)
        with page.expect_download() as event:
            page.click('#wb-' + button)
        path = out / name
        event.value.save_as(path)
        return path.read_bytes()

    def load(path: Path) -> None:
        """Require a completed load into an empty document."""
        page.click('#wb-new')
        page.set_input_files('#wb-file', path)
        page.wait_for_selector('#wb-tree button, #wb-status.bad')
        assert not page.locator('#wb-status.bad').count(), (path, page.inner_text('#wb-status'))

    profiles = ['blade', 'loft', 'sleeve', 'torus', 'patch', 'circle']
    for name in profiles:
        file = name + '.step'
        load(FIXTURES / 'surface177' / 'occt' / file)
        assert download('step', file) == (native / 'occt' / file).read_bytes(), name

    folder = FIXTURES / 'step179'
    reference = json.loads((folder / 'moments.json').read_bytes())
    counts = {}
    pins = 'mapped-pins.step'
    for file in sorted(reference, key=lambda name: name == pins):
        load(folder / file)
        report = download('properties', file + '.json')
        counts[file] = len(json.loads(report)['solids'])
        assert counts[file] == len(reference[file]), file
    assert len(counts) == 9 and sum(counts.values()) == 20
    before = download('step', 'accepted.step')
    rejected = {}
    for kind, (text, message) in invalid_inputs((folder / pins).read_text()).items():
        path = out / f'{kind}.step'
        path.write_text(text)
        page.set_input_files('#wb-file', path)
        expect(page.locator('#wb-status.bad')).to_contain_text(message)
        assert download('step', f'{kind}-retained.step') == before, kind
        assert download('properties', f'{kind}-retained.json') == report, kind
        rejected[kind] = message
    return dict(native_step_matches=profiles, solids=counts, rollback=rejected)


def main() -> None:
    """Fail if a comparison package is present or Studio attempts network access."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('html', type=Path)
    parser.add_argument('native', type=Path)
    parser.add_argument('out', type=Path)
    args = parser.parse_args()
    if not __debug__:
        raise ValueError('Enable Python assertions')
    packages = ['formacad', 'opencad', 'cadquery', 'OCP', 'OCC']
    for name in packages:
        assert find_spec(name) is None, f'Unexpected CAD dependency: {name}'
    args.out.mkdir(parents=True, exist_ok=False)
    errors: list[str] = []
    with sync_playwright() as pw:
        browser = pw.chromium.launch(args=['--enable-unsafe-swiftshader'])
        page = browser.new_page(offline=True, viewport={'width': 1520, 'height': 940})
        page.on('request', lambda r: errors.append(r.url) if r.url.startswith(('http', 'ws')) else None)
        page.on('websocket', lambda ws: errors.append(ws.url))
        page.on('pageerror', lambda e: errors.append(str(e)))
        page.on('crash', lambda _: errors.append('Renderer crashed'))
        page.goto(args.html.resolve().as_uri())
        result = verify(page, args.native, args.out)
        result.update(chromium=browser.version, absent=packages)
        browser.close()
    assert not errors, errors
    result.update(network_attempts=0, page_errors=0)
    (args.out / 'results.json').write_text(json.dumps(result, indent=2) + '\n')


if __name__ == '__main__':
    main()
