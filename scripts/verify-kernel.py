"""Exercise analytic CAD, foreign STEP, edge selection and simulation offline."""
import argparse
import json
import math
import os
from pathlib import Path
from typing import Any

from OCP.BRepAdaptor import BRepAdaptor_Surface
from OCP.BRepCheck import BRepCheck_Analyzer
from OCP.BRepGProp import BRepGProp
from OCP.BRepPrimAPI import BRepPrimAPI_MakeBox, BRepPrimAPI_MakeCylinder
from OCP.GeomAbs import GeomAbs_Cylinder, GeomAbs_Plane
from OCP.GProp import GProp_GProps
from OCP.IFSelect import IFSelect_RetDone
from OCP.STEPControl import STEPControl_AsIs, STEPControl_Reader, STEPControl_Writer
from OCP.TopAbs import TopAbs_FACE, TopAbs_SOLID
from OCP.TopExp import TopExp_Explorer
from OCP.TopoDS import TopoDS, TopoDS_Shape
from playwright.sync_api import Page, expect, sync_playwright


def write_foreign(shape: TopoDS_Shape, path: Path) -> None:
    """Use a separate STEP implementation to exercise third-party topology."""
    writer = STEPControl_Writer()
    assert writer.Transfer(shape, STEPControl_AsIs) == IFSelect_RetDone
    assert writer.Write(str(path)) == IFSelect_RetDone


def inspect(path: Path, rewrite: Path | None = None) -> dict[str, Any]:
    """Independently check the solid, surface types, radii and integrated volume."""
    reader = STEPControl_Reader()
    assert reader.ReadFile(str(path)) == IFSelect_RetDone
    assert reader.TransferRoots() == 1
    shape = reader.OneShape()
    solids = TopExp_Explorer(shape, TopAbs_SOLID)
    assert solids.More() and BRepCheck_Analyzer(shape).IsValid()
    solids.Next()
    assert not solids.More()
    props = GProp_GProps()
    BRepGProp.VolumeProperties_s(shape, props)
    faces = TopExp_Explorer(shape, TopAbs_FACE)
    radii: list[float] = []
    planes = 0
    while faces.More():
        surface = BRepAdaptor_Surface(TopoDS.Face_s(faces.Current()))
        if surface.GetType() == GeomAbs_Cylinder:
            radii.append(round(surface.Cylinder().Radius(), 6))
        else:
            assert surface.GetType() == GeomAbs_Plane
            planes += 1
        faces.Next()
    if rewrite:
        write_foreign(shape, rewrite)
    return dict(volume_mm3=round(props.Mass(), 8), cylinders=len(radii),
                planes=planes, radii_mm=sorted(set(radii)),
                centroid_mm=[round(v, 7) + 0.0 for v in props.CentreOfMass().Coord()])


def exercise(p: Page, out: Path) -> dict[str, Any]:
    """Drive only workbench UI controls in an offline, fresh browser context."""
    def click(name: str) -> None:
        """Press a workbench button."""
        p.click('#wb-' + name)

    def download(name: str, filename: str) -> Path:
        """Save an actual UI download."""
        path = out / filename
        with p.expect_download() as dl:
            click(name)
            assert not p.locator('#wb-status.bad').count(), p.inner_text('#wb-status')
        dl.value.save_as(path)
        return path

    def load(path: Path) -> None:
        """Load a STEP file into a blank document."""
        click('new')
        p.set_input_files('#wb-file', path)
        p.wait_for_selector('#wb-tree button, #wb-status.bad')
        assert not p.locator('#wb-status.bad').count(), p.inner_text('#wb-status')
        expect(p.locator('#wb-tree button')).to_have_count(1)

    if not p.locator('#wb').count():
        p.click('#workbench')
    p.wait_for_selector('#wb-ink')
    assert p.evaluate('!navigator.onLine')
    click('cover')
    assert not p.locator('#wb-status.bad').count(), p.inner_text('#wb-status')
    path = download('step', 'Pump-Cover.step')
    design = json.loads(download('save', 'Pump-Cover.forma.json').read_bytes())
    p.screenshot(path=out/'Pump-Cover.png')
    assert {n['feature']['mode'] for n in design['nodes'] if n['feature']['kind'] == 'boolean'} == {
        'union', 'intersect', 'cut'}
    cover = inspect(path, out/'foreign.step')
    assert {3.5, 4, 7, 12, 14, 20, 26, 43} == set(cover['radii_mm'])
    expect(p.locator('#wb-inspector')).to_contain_text(f"{cover['volume_mm3']:.3f} mm³ · analytic")
    p.click('#wb-tree [data-id="12"]')
    radius = p.locator('[data-field="/feature/radius"]')
    radius.fill('100')
    click('apply')
    expect(p.locator('#wb-status.bad')).to_be_visible()
    assert path.read_bytes() == download('step', 'retained.step').read_bytes()
    radius.fill('2.25')
    click('apply')
    edited = inspect(download('step', 'edited.step'))
    assert 2.25 in edited['radii_mm'] and edited['volume_mm3'] < cover['volume_mm3']
    click('undo')
    assert download('step', 'undo.step').read_bytes() == path.read_bytes()
    for src in (path, out/'foreign.step'):
        load(src)
        result = inspect(download('step', src.stem + '-roundtrip.step'))
        assert result == cover, result
    bad = out/'invalid.step'
    bad.write_text(path.read_text().replace('SI_UNIT(.MILLI.,.METRE.)', 'SI_UNIT($,.METRE.)'))
    p.set_input_files('#wb-file', bad)
    expect(p.locator('#wb-status.bad')).to_contain_text('millimetre')
    assert inspect(download('step', 'unchanged.step')) == cover
    write_foreign(BRepPrimAPI_MakeCylinder(7, 21).Shape(), out/'cylinder.stp')
    load(out/'cylinder.stp')
    cylinder = inspect(download('step', 'circle.step'))
    assert math.isclose(cylinder['volume_mm3'], math.pi*49*21, abs_tol=1e-6)
    write_foreign(BRepPrimAPI_MakeBox(40, 30, 15).Shape(), out/'block.stp')
    load(out/'block.stp')
    p.locator('.wb-ribbon').get_by_role('button', name='Fillet').click()
    # Click the midpoint of a highlighted upper rim using the rendered overlay.
    ink = p.locator('#wb-ink')
    x, y = ink.evaluate('''canvas => {
        const {width:w,height:h}=canvas, d=canvas.getContext('2d').getImageData(0,0,w,h).data;
        const hits=[];
        for(let i=0;i<d.length;i+=4)
            if(d[i]===85 && d[i+1]===230 && d[i+2]===204 && d[i+3]>100)
                hits.push([i/4%w, Math.floor(i/4/w)]);
        const left=hits.reduce((a,b)=>a[0]<b[0]?a:b)[0];
        const edge=hits.filter(([x])=>Math.abs(x-(left+w/2)/2)<2).sort((a,b)=>a[1]-b[1])[0];
        return [edge[0]*canvas.clientWidth/w,edge[1]*canvas.clientHeight/h];
    }''')
    ink.click(position={'x': x, 'y': y})
    selected = int(p.input_value('[data-field="/feature/corner"]'))
    assert 9 <= selected <= 12, selected
    click('apply')
    blend = inspect(download('step', 'blend.step'))
    length = 40 if selected % 2 else 30
    assert math.isclose(blend['volume_mm3'], 18000-length*(4-math.pi), abs_tol=1e-5)
    # Reopen an edited part, then drill across a different stock axis. This
    # requires a real change of section direction to keep the bore cylindrical.
    load(out/'blend.step')
    assert inspect(download('step', 'blend-restored.step')) == blend
    transverse = out/'cross-bore.forma.json'
    transverse.write_text(json.dumps(dict(version=1, nodes=[
        dict(id=1, feature=dict(kind='rectangle', x=0, y=0, width=40, height=30)),
        dict(id=2, feature=dict(kind='extrude', profile=1, height=16)),
        dict(id=3, feature=dict(kind='circle', x=0, y=0, radius=5)),
        dict(id=4, feature=dict(kind='extrude', profile=3, height=48),
             pose=dict(pitch=90, x=-24, y=2, z=8)),
        dict(id=5, feature=dict(kind='boolean', left=2, right=4, mode='cut'),
             pose=dict(roll=17, pitch=31, yaw=43)),
    ])))
    p.set_input_files('#wb-file', transverse)
    expect(p.locator('#wb-tree button')).to_have_count(5)
    bore = inspect(download('step', 'cross-bore.step'))
    assert bore['radii_mm'] == [5] and math.isclose(
        bore['volume_mm3'], 40*(30*16-25*math.pi), abs_tol=1e-5)
    load(out/'cross-bore.step')
    assert inspect(download('step', 'bore-restored.step')) == bore
    load(path)
    click('simulate')
    p.wait_for_selector('#wb-status.bad, #state')
    assert not p.locator('#wb-status.bad').count(), p.inner_text('#wb-status')
    p.wait_for_function("""() => document.querySelector('#state')?.textContent === 'Complete'
                            || !!document.querySelector('#note.error')""", timeout=120000)
    assert not p.locator('#note.error').count(), p.inner_text('#note')
    receipt = p.inner_text('#receipt')
    assert receipt == '4 / 4 actions verified', receipt
    return dict(features=len(design['nodes']), cover=cover, edited=edited,
                roundtrips=['Forma', 'Open Cascade'], foreign_cylinder=cylinder,
                selected_edge=selected, rim_blend=blend, transverse_bore=bore, simulation=receipt)


def main() -> None:
    """Require zero network attempts and no browser errors."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('html', type=Path)
    parser.add_argument('out', type=Path)
    args = parser.parse_args()
    if not __debug__:
        raise ValueError('Enable Python assertions')
    args.out.mkdir(parents=True, exist_ok=False)
    errors: list[str] = []
    with sync_playwright() as pw:
        browser = pw.chromium.launch(executable_path=os.getenv('CHROMIUM'),
                                     args=['--enable-unsafe-swiftshader'])
        page = browser.new_page(offline=True, viewport={'width': 1520, 'height': 940})
        page.on('pageerror', lambda e: errors.append(str(e)))
        page.on('crash', lambda _: errors.append('Chromium renderer crashed'))
        page.on('request', lambda r: errors.append(r.url) if r.url.startswith(('http', 'ws')) else None)
        page.on('websocket', lambda ws: errors.append(ws.url))
        page.set_default_timeout(15000)
        page.context.route("http://**", lambda route: route.abort())
        page.context.route("https://**", lambda route: route.abort())
        network = page.context.new_cdp_session(page)
        network.send("Network.enable")
        network.send("Network.emulateNetworkConditions", dict(offline=True, latency=0,
                     downloadThroughput=0, uploadThroughput=0))
        page.goto(args.html.resolve().as_uri())
        network.send("Network.overrideNetworkState", dict(offline=True, latency=0,
                     downloadThroughput=0, uploadThroughput=0))
        try:
            result = exercise(page, args.out)
        finally:
            if not page.is_closed() and not errors:
                page.screenshot(path=args.out/'last.png')
            print(errors, flush=True)
        assert not errors, errors
        result.update(chromium=browser.version, network_attempts=0, page_errors=0)
        browser.close()
    (args.out/'results.json').write_text(json.dumps(result, indent=2)+'\n')


if __name__ == '__main__':
    main()
