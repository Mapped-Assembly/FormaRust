"""Exercise analytic CAD, foreign STEP, edge selection and simulation offline."""
import argparse
import json
import math
import re
from pathlib import Path
from time import monotonic, sleep
from typing import Any

from OCP.BRepAdaptor import BRepAdaptor_Surface
from OCP.BRepCheck import BRepCheck_Analyzer
from OCP.BRepGProp import BRepGProp
from OCP.BRepPrimAPI import BRepPrimAPI_MakeBox, BRepPrimAPI_MakeCylinder
from OCP.GeomAbs import GeomAbs_Cylinder, GeomAbs_Plane
from OCP.GProp import GProp_GProps
from OCP.IFSelect import IFSelect_RetDone
from OCP.STEPControl import STEPControl_AsIs, STEPControl_Reader, STEPControl_Writer
from OCP.StepBasic import StepBasic_Product
from OCP.StepRepr import StepRepr_NextAssemblyUsageOccurrence
from OCP.StepShape import StepShape_ManifoldSolidBrep
from OCP.TopAbs import TopAbs_FACE, TopAbs_SOLID, TopAbs_SHELL
from OCP.TopExp import TopExp_Explorer
from OCP.TopoDS import TopoDS, TopoDS_Shape
from playwright.sync_api import Page, expect
from step_browser import run_offline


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


def assembly_graph(path: Path) -> dict[str, Any]:
    """Read product identities and parent-child usage links through OCCT."""
    reader = STEPControl_Reader()
    assert reader.ReadFile(str(path)) == IFSelect_RetDone
    model = reader.StepModel()
    products = []
    links = []
    definitions = 0
    for index in range(1, model.NbEntities()+1):
        item = model.Value(index)
        if isinstance(item, StepBasic_Product):
            products.append((item.Id().ToCString(), item.Name().ToCString()))
        elif isinstance(item, StepRepr_NextAssemblyUsageOccurrence):
            parent = item.RelatingProductDefinition().Formation().OfProduct()
            child = item.RelatedProductDefinition().Formation().OfProduct()
            links.append((item.Id().ToCString(), item.Name().ToCString(),
                          parent.Id().ToCString(), child.Id().ToCString()))
        elif isinstance(item, StepShape_ManifoldSolidBrep):
            definitions += 1
    return dict(products=sorted(products), links=sorted(links), definitions=definitions)


def check_instances(path: Path, expected: list[tuple[float, float, float]],
                    volume: float, shell_count: int = 1) -> list[dict[str, Any]]:
    """Compare independently measured solids with analytic volumes and world centroids."""
    reader = STEPControl_Reader()
    assert reader.ReadFile(str(path)) == IFSelect_RetDone
    assert reader.TransferRoots() > 0
    shape = reader.OneShape()
    assert BRepCheck_Analyzer(shape).IsValid(), path
    solids = TopExp_Explorer(shape, TopAbs_SOLID)
    results = []
    while solids.More():
        props = GProp_GProps()
        BRepGProp.VolumeProperties_s(solids.Current(), props, 1e-9)
        shells = TopExp_Explorer(solids.Current(), TopAbs_SHELL)
        count = 0
        while shells.More():
            count += 1
            shells.Next()
        assert count == shell_count, (path, count)
        results.append(dict(volume_mm3=props.Mass(), centroid_mm=props.CentreOfMass().Coord(),
                            shells=count))
        solids.Next()
    results.sort(key=lambda body: body['centroid_mm'][0])
    assert len(results) == len(expected), results
    for body, center in zip(results, expected):
        assert abs(body['volume_mm3'] - volume) < 1e-6, body
        assert math.dist(body['centroid_mm'], center) < 1e-6, body
    return results


def check_properties(path: Path, reference: list[dict[str, Any]]) -> list[dict[str, Any]]:
    """Compare a downloaded Rust report with the pinned independent unit-density tensors."""
    data = json.loads(path.read_bytes())
    assert data['frame'] == 'world' and data['inertia_about'] == 'centroid'
    assert data['components'] == ['xx', 'yy', 'zz', 'xy', 'xz', 'yz']
    solids = sorted(data['solids'], key=lambda body: body['centroid_mm'][0])
    assert sorted(body['id'] for body in solids) == list(range(1, len(reference)+1))
    for got, want in zip(solids, reference, strict=True):
        assert abs(got['volume_mm3'] - want['volume_mm3']) < 1e-6, got
        assert math.dist(got['centroid_mm'], want['centroid_mm']) < 1e-6, got
        for a, b in zip(got['inertia_mm5'], want['inertia_mm5'], strict=True):
            assert abs(a-b) < 1e-6 + 1e-8*abs(b), (path, a, b)
    return solids


def exercise(p: Page, out: Path, assembly_only: bool = False) -> dict[str, Any]:
    """Drive only workbench UI controls in an offline, fresh browser context."""
    def click(name: str) -> None:
        """Press a workbench button."""
        p.click('#wb-' + name)

    next_download = 0.0

    def download(name: str, filename: str) -> Path:
        """Save an actual UI download."""
        nonlocal next_download
        # As in verify-blends.py, keep Chromium below ten downloads per second.
        delay = next_download - monotonic()
        if delay > 0:
            sleep(delay)
        path = out / filename
        with p.expect_download() as dl:
            click(name)
            assert not p.locator('#wb-status.bad').count(), p.inner_text('#wb-status')
        dl.value.save_as(path)
        next_download = monotonic() + 0.11
        return path

    def load(path: Path, count: int = 1) -> None:
        """Load a STEP file into a blank document."""
        click('new')
        p.set_input_files('#wb-file', path)
        p.wait_for_selector('#wb-tree button, #wb-status.bad')
        assert not p.locator('#wb-status.bad').count(), p.inner_text('#wb-status')
        expect(p.locator('#wb-tree button')).to_have_count(count)

    if not p.locator('#wb').count():
        p.click('#workbench')
    p.wait_for_selector('#wb-ink')
    assert p.evaluate('!navigator.onLine')

    fixtures = Path(__file__).resolve().parents[1]/'fixtures/step179'
    reference = json.loads((fixtures/'moments.json').read_bytes())

    def exchange(name: str, expected: list[tuple[float, float, float]], volume: float,
                 old: str, new: str, error: str, shells: int = 1) -> dict[str, Any]:
        """Open, export, reject a malformed variant atomically, then reopen the export."""
        fixture = fixtures/f'{name}.step'
        results = dict(source=check_instances(fixture, expected, volume, shells))
        load(fixture, len(expected))
        report = download('properties', f'{name}-properties.json')
        results['rust_import'] = check_properties(report, reference[fixture.name])
        exported = download('step', f'{name}-export.step')
        results['export'] = check_instances(exported, expected, volume, shells)
        invalid = out/f'{name}-invalid.step'
        original = fixture.read_text()
        assert old in original
        invalid.write_text(original.replace(old, new))
        p.set_input_files('#wb-file', invalid)
        expect(p.locator('#wb-status.bad')).to_contain_text(error)
        assert download('step', f'{name}-retained.step').read_bytes() == exported.read_bytes()
        assert download('properties', f'{name}-retained.json').read_bytes() == report.read_bytes()
        load(exported, len(expected))
        results['rust_reopen'] = check_properties(
            download('properties', f'{name}-reopened.json'), reference[fixture.name])
        results['reopened'] = check_instances(download('step', f'{name}-reopened.step'), expected, volume, shells)
        if len(expected) > 1:
            original_graph = assembly_graph(fixture)
            graph = assembly_graph(exported)
            assert graph['definitions'] == 1, graph
            assert graph == assembly_graph(out/f'{name}-reopened.step'), graph
            if name == 'mapped-pins':
                # Maps have no usage IDs. Export normalizes them to two
                # named occurrences sharing a generated child product.
                assert len(graph['products']) == 2
                root, = original_graph['products']
                assert root in graph['products']
                assert sorted(link[1] for link in graph['links']) == ['Horizontal', 'Vertical']
                assert {link[2] for link in graph['links']} == {root[0]}
                assert {link[3] for link in graph['links']} == {p[0] for p in graph['products'] if p != root}
            else:
                assert original_graph['links'] and graph == original_graph, (name, graph)
            results['assembly'] = graph
        return results

    c = math.sqrt(3) / 2
    nested = exchange('nested-blocks', [(4, 6, 7.5), (28, 8, 7.5),
                      (34, 32 + 4*c - 1.25, 7 + 2.5*c),
                      (58, 32 + 6*c - 1.25, 8 + 2.5*c)], 96,
                      '#20,#21,#22', '#20,#21,#21', 'Degenerate STEP assembly placement')
    # Same nested placements in inches and centimetres. The root's second
    # pair rotates by 30 degrees about X after the local Z rotations.
    inch = 25.4
    blocks = [(0.4, 0.6, 0.75), (2.8, 0.8, 0.75),
              (4.4, 3.2 + 0.4*c - 0.125, 0.7 + 0.25*c),
              (6.8, 3.2 + 0.6*c - 0.125, 0.8 + 0.25*c)]
    ap203 = exchange('ap203', [(x*inch, y*inch, z*inch) for x, y, z in blocks], 0.096*inch**3,
                     '#133,#138', '#173,#138', 'Invalid STEP surface curve binding')
    ap242 = exchange('ap242', [(0, 4, 10.5), (30, 4, 10.5),
                     (40, 32 + 2*c - 2.75, 6 + 5.5*c), (70, 32 + 2*c - 2.75, 6 + 5.5*c)],
                     36*math.pi, '#112,#119', '#112,#112', 'Invalid STEP surface curve binding')
    pins = exchange('mapped-pins', [(20, 10, 11.35), (56.35, 30, 8)], math.pi*3.175**2*12.7,
                    '#72,#73,#74', '#69,#72,#73,#74', 'Ambiguous STEP length units')
    slot = exchange('slot', [(20, 10, 4)], 8*(800 - 160 - 16*math.pi),
                    '(#112),(#114)', '(#114),(#112)', 'Invalid Cartesian STEP trim')
    # Exercise the dedicated one-shot picker, followed by a normal strict load.
    drift = out/'slot-drift.step'
    source = (fixtures/'slot.step').read_text()
    drift.write_text(source.replace("#400 = TRIMMED_CURVE('',#115,(#112)",
                                    "#500 = CARTESIAN_POINT('',(30.,14.0004,8.));\n"
                                    "#400 = TRIMMED_CURVE('',#115,(#500)")
                     .replace("(5.,6.,8.)", "(5.,6.0006,8.)"))
    with p.expect_file_chooser() as chooser:
        click('heal')
    chooser.value.set_files(drift)
    expect(p.locator('#wb-status')).to_contain_text('Applied 2 STEP repairs')
    repaired = download('step', 'slot-healed.step')
    assert repaired.read_bytes() == (out/'slot-export.step').read_bytes()
    report = download('properties', 'slot-healed.json')
    check_properties(report, reference['slot.step'])
    audit = json.loads(report.read_bytes())['healing']
    assert audit['tolerance_mm'] == 0.001
    entries = sorted(audit['repairs'], key=lambda r: r['edge_curve'])
    assert len(entries) == 2
    for entry, (edge, point, kind, distance) in zip(entries, [
            (110, 500, 'trim_selector', 0.0004), (121, 125, 'line_origin', 0.0006)], strict=True):
        assert (entry['edge_curve'], entry['point'], entry['kind']) == (edge, point, kind)
        assert abs(entry['distance_mm'] - distance) < 1e-12
        assert abs(math.dist(entry['before_mm'], entry['after_mm']) - distance) < 1e-12
    slot['healing'] = audit
    excessive = out/'slot-over-limit.step'
    excessive.write_text(drift.read_text().replace('6.0006', '6.002'))
    p.set_input_files('#wb-heal-file', excessive)
    expect(p.locator('#wb-status.bad')).to_contain_text('STEP healing tolerance exceeded')
    p.set_input_files('#wb-file', drift)
    expect(p.locator('#wb-status.bad')).to_contain_text(re.compile(r'Invalid (Cartesian STEP trim|STEP line trim)'))
    assert download('step', 'healing-retained.step').read_bytes() == repaired.read_bytes()
    assert download('properties', 'healing-retained.json').read_bytes() == report.read_bytes()
    load(repaired)
    assert 'healing' not in json.loads(download('properties', 'healed-reopened.json').read_bytes())
    # Subtract the bore, counterbore and two sealed cylindrical cavities.
    cuts = [(240, 10, 7.5), (180, 10, 17.5), (300, 30, 10), (128, 48, 10)]
    remaining = 36000 - math.pi*sum(area for area, _, _ in cuts)
    cx = (36000*30 - math.pi*sum(v*x for v, x, _ in cuts))/remaining
    cz = (36000*10 - math.pi*sum(v*z for v, _, z in cuts))/remaining
    hollow = exchange('hollow', [(cx, 15, cz)], remaining,
                      '#250,.F.', '#250,.T.', 'Void shell must be reversed', shells=3)
    # Move the second void above the first, leaving a 0.125 mm web.
    # Its radius is 4 mm and its height is 1.875 mm.
    stacked_volume = 36000 - 750*math.pi
    sx = (36000*30 - math.pi*(420*10 + 330*30))/stacked_volume
    sz = (36000*10 - math.pi*(240*7.5 + 180*17.5 + 300*10 + 30*17.0625))/stacked_volume
    stacked = exchange('stacked', [(sx, 15, sz)], stacked_volume,
                       '16.125', '16.', 'STEP cavities touch or overlap', shells=3)
    # Each 10 mm deep blind bore removes 250π mm³.
    opposed_volume = 25600 - 500*math.pi
    oy = (25600*16 - 250*math.pi*(10 + 20.125))/opposed_volume
    opposed = exchange('opposed', [(20, oy, 10)], opposed_volume,
                       '20.125', '19.', 'Self-intersecting STEP caps')
    # The single raised quadratic pole adds 1 mm to the mean stock height.
    height = 3 + 911/300
    roofs = exchange('roof', [(10, 16, height), (50, 13-height, 9)], 1440,
                     '#182,.T.', '#182,.F.', 'Unsupported orientation for spline roof')
    # A rational fold between quadrature nodes must leave the reopened pair intact.
    p.set_input_files('#wb-file', fixtures/'invalid/fold.step')
    expect(p.locator('#wb-status.bad')).to_contain_text('Folded STEP roof projection')
    assert download('step', 'fold-retained.step').read_bytes() == (out/'roof-reopened.step').read_bytes()
    assert download('properties', 'fold-retained.json').read_bytes() == (out/'roof-reopened.json').read_bytes()
    roofs['fold_rollback'] = True
    p.click('#wb-placement summary')
    p.fill('[data-field="/pose/x"]', '75')
    click('apply')
    assert not p.locator('#wb-status.bad').count(), p.inner_text('#wb-status')
    expect(p.locator('#wb-properties')).to_be_hidden()
    exchange_results = dict(nested=nested, pins=pins, slot=slot, hollow=hollow, stacked=stacked,
                            opposed=opposed, roofs=roofs, ap203=ap203, ap242=ap242)
    if assembly_only:
        return exchange_results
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
    bad.write_text(path.read_text().replace('SI_UNIT(.MILLI.,.METRE.)', 'SI_UNIT(.BOGUS.,.METRE.)'))
    p.set_input_files('#wb-file', bad)
    expect(p.locator('#wb-status.bad')).to_contain_text('length unit')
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
    def measure(filename: str, count: int = 1) -> list[tuple[float, tuple[float, ...]]]:
        """Check every exported solid with an independent reader."""
        target = download('step', filename)
        reader = STEPControl_Reader()
        assert reader.ReadFile(str(target)) == IFSelect_RetDone
        assert reader.TransferRoots() > 0
        shape = reader.OneShape()
        assert BRepCheck_Analyzer(shape).IsValid(), filename
        solids = TopExp_Explorer(shape, TopAbs_SOLID)
        result = []
        while solids.More():
            props = GProp_GProps()
            BRepGProp.VolumeProperties_s(solids.Current(), props, 1e-8)
            result.append((props.Mass(), props.CentreOfMass().Coord()))
            solids.Next()
        assert len(result) == count
        return result

    shaft_file = Path(__file__).resolve().parents[1]/'fixtures/assembly180/shaft.forma.json'
    p.set_input_files('#wb-file', shaft_file)
    expect(p.locator('#wb-tree button')).to_have_count(11)
    expect(p.locator('#wb-residual')).to_contain_text('1 DOF')
    shaft_results = []
    for offset in (20, 22):
        if offset == 22:
            p.fill('[data-field="/feature/constraints/0/value"]', str(offset))
            click('apply')
        report = json.loads(p.locator('#wb-residual').get_attribute('data-report') or '{}')
        assert report['dof'] == 1 and report['rank'] == 5
        assert report['max_mm'] <= 1e-6 and report['max_angular_error'] <= 1e-8
        assert [m['source'] for m in report['mates']] == ['axial-stop', 'front-bore', 'rear-bore']
        solids = sorted(measure(f'shaft-{offset}.step', 3), key=lambda item: (round(item[0]), item[1][2]))
        for (volume, center), station in zip(solids, [-20, 20, offset-20], strict=True):
            expected = math.pi * (60 * 3.5**2 if abs(station) < 20 else 6 * (8**2 - 4**2))
            assert math.isclose(volume, expected, rel_tol=1e-7), solids
            assert math.dist(center, [station*x for x in (0.48, 0.36, 0.8)]) < 1e-5, solids
        shaft_results.append(dict(offset_mm=offset, solver=report, solids=solids))
    exchange_results['shaft180'] = shaft_results

    p.set_input_files('#wb-file', shaft_file.with_name('fork.forma.json'))
    expect(p.locator('#wb-tree button')).to_have_count(7)
    residual = p.locator('#wb-residual')
    expect(residual).to_contain_text('1 locally redundant')
    before_travel = download('step', 'fork-home.step').read_bytes()
    download('joint-xml', 'fork.xml')
    click('travel')
    travel = p.locator('#wb-travel-result')
    expect(travel).to_contain_text('2400 steps', timeout=30000)
    motion = json.loads(travel.get_attribute('data-report') or '{}')
    assert motion['engine'] == '4.1.0' and len(motion['samples']) == 11
    assert motion['mm'] <= 1e-4 and motion['rotation'] <= 1e-6
    for i, target in ((0, [-30, 45, 8]), (5, [-60, -30, 4]), (10, [30, 60, 12])):
        assert math.dist(motion['samples'][i]['values'], target) < 2e-5
    for i in (2, 7):
        assert all(min(a,b) < x < max(a,b) for a,x,b in zip(
            *(motion['samples'][j]['values'] for j in (i-2,i,i+3)), strict=True))
    assert download('step', 'fork-after-travel.step').read_bytes() == before_travel
    exchange_results['motion180'] = motion
    # Lowering the travel limit to 1 mm makes the carriage hit the base.
    p.fill('[data-field="/feature/constraints/0/limits/0"]', '1')
    click('apply')
    click('travel')
    expect(travel).to_contain_text('Contact at step')
    motion['obstruction'] = travel.inner_text()
    click('undo')
    expect(p.locator('[data-field="/feature/constraints/0/limits/0"]')).to_have_value('4')
    fork_results = []
    for lift, left, right in [(8, -30, 45), (4, -60, -30), (12, 30, 60)]:
        for index, target in enumerate((lift, left, right)):
            box = p.locator(f'[data-mate="{index}"]')
            if box.get_attribute('open') is None:
                box.locator('summary').first.click()
            p.fill(f'[data-field="/feature/constraints/{index}/drive"]', str(target))
        click('apply')
        assert not p.locator('#wb-status.bad').count(), p.inner_text('#wb-status')
        report = json.loads(residual.get_attribute('data-report') or '{}')
        assert report['rank'] == 18 and report['dof'] == 0, report
        assert [m['source'] for m in report['mates'] if m['redundant']] == ['extra-guide']
        assert report['max_mm'] <= 1e-6 and report['max_angular_error'] <= 1e-8
        solids = measure(f'fork-{lift}.step', 4)
        centers = [(0, 0, 1), (0, 0, lift+1)]
        for side, degrees in ((-1, left), (1, right)):
            angle = math.radians(degrees)
            centers.append((side*(15+6*math.cos(angle)), side*6*math.sin(angle), lift+4))
        for point in centers:
            assert min(math.dist(point, center) for _, center in solids) < 1e-5, solids
        fork_results.append(dict(targets=[lift, left, right], solver=report, solids=solids))
    p.fill('[data-field="/feature/constraints/0/drive"]', '13')
    click('apply')
    expect(p.locator('#wb-status.bad')).to_contain_text('lift')
    assert download('step', 'fork-retained.step').read_bytes() == (out/'fork-12.step').read_bytes()
    for index in range(3):
        box = p.locator(f'[data-mate="{index}"]')
        if box.get_attribute('open') is None:
            box.locator('summary').first.click()
        box.get_by_label('Drive joint').click()
    click('apply')
    expect(residual).to_contain_text('3 DOF')
    exchange_results['fork180'] = dict(poses=fork_results, rollback=True, free_dof=3)

    p.set_input_files('#wb-file', shaft_file.with_name('interface.forma.json'))
    expect(p.locator('#wb-tree button')).to_have_count(8)
    expect(residual).to_contain_text('1 DOF')
    expect(p.locator('[data-field="/feature/constraints/0/ref_a"]')).to_have_value('bore')
    expect(p.locator('[data-field="/feature/constraints/1/ref_b"]')).to_have_value('start')
    interface_steps = []

    def check_pin(name: str, x: int, z: int) -> None:
        """Check the exported pin independently after each upstream edit."""
        solids = measure(name + '.step', 2)
        volume, center = min(solids)
        assert math.isclose(volume, 64*math.pi, rel_tol=1e-7), solids
        assert math.dist(center, (x, 2, z)) < 1e-5, solids
        interface_steps.append(dict(name=name, center=center))

    check_pin('pin-initial', 3, 5)
    # Drag the actual pin in top view. Its seed must move, while the bore and
    # shoulder keep the solved centre fixed and leave only spin unconstrained.
    click('move')
    click('top')
    click('fit')
    box = p.locator('#wb-ink').bounding_box()
    assert box is not None
    scale = min(box['width'], box['height']) * 0.86 / math.hypot(32, 24, 16)
    x = box['x'] + box['width']/2 + 3*scale
    y = box['y'] + box['height']/2 - 2*scale
    p.mouse.move(x, y)
    p.mouse.down()
    p.mouse.move(x + 5*scale, y, steps=4)
    p.mouse.up()
    dragged = json.loads(download('save', 'pin-drag.forma.json').read_bytes())
    seed = next(n for n in dragged['nodes'] if n['id'] == 7)['pose']
    assert seed['x'] == 6, seed
    p.click('#wb-tree [data-id="8"]')
    expect(residual).to_contain_text('1 DOF')
    check_pin('pin-drag', 3, 5)
    p.click('#wb-tree [data-id="3"]')
    p.fill('[data-field="/feature/x"]', '-4')
    click('apply')
    check_pin('pin-shift', -4, 5)
    p.click('#wb-tree [data-id="2"]')
    p.fill('[data-field="/feature/height"]', '12')
    click('apply')
    check_pin('pin-height', -4, 9)
    saved = download('save', 'pin.forma.json')
    click('new')
    p.set_input_files('#wb-file', saved)
    expect(p.locator('#wb-tree button')).to_have_count(8)
    retained = (out/'pin-height.step').read_bytes()
    assert download('step', 'pin-reloaded.step').read_bytes() == retained
    conflict = json.loads(saved.read_bytes())
    conflict['nodes'][-1]['feature']['constraints'].append(dict(
        kind='plane', source='base-stop', a=5, b=7, ref_a='start', ref_b='start', value=-3))
    invalid = out/'pin-conflict.forma.json'
    invalid.write_text(json.dumps(conflict))
    p.set_input_files('#wb-file', invalid)
    expect(p.locator('#wb-status.bad')).to_contain_text('isolated conflict')
    message = p.inner_text('#wb-status')
    assert 'shoulder' in message and 'base-stop' in message and 'pin-guide' not in message
    assert download('step', 'pin-retained.step').read_bytes() == retained
    p.click('#wb-tree [data-id="3"]')
    p.fill('[data-field="/feature/x"]', '1')
    click('apply')
    check_pin('pin-retry', 1, 9)
    exchange_results['interface180'] = dict(steps=interface_steps, conflict=message, rollback=True)

    click('linkage')
    expect(p.locator('#wb-residual')).to_contain_text('0 DOF')
    p.screenshot(path=out/'Four-Bar.png')
    download('save', 'Four-Bar.forma.json')
    home = download('step', 'four-bar-home.step').read_bytes()
    download('joint-xml', 'four-bar.xml')
    click('travel')
    expect(travel).to_contain_text('peak pin gap', timeout=30000)
    loop = json.loads(travel.get_attribute('data-report') or '{}')
    assert loop['engine'] == '4.1.0' and loop['steps'] == 2400
    assert loop['closure_mm'] <= 0.001 and len(loop['samples']) == 11
    assert loop['mm'] <= 1e-4 and loop['rotation'] <= 1e-6
    angles_deg = [sample['values'][0] for sample in loop['samples']]
    for i, target in ((0, 52), (5, 35), (10, 103)):
        assert abs(angles_deg[i] - target) <= 1e-5
    assert 35 < angles_deg[2] < 52 and 35 < angles_deg[7] < 103
    assert download('step', 'four-bar-retained.step').read_bytes() == home
    exchange_results['four_bar180'] = loop
    p.locator('[data-mate="0"]').get_by_label('Drive joint').click()
    click('apply')
    expect(p.locator('#wb-residual')).to_contain_text('1 DOF')
    click('undo')
    expect(p.locator('#wb-residual')).to_contain_text('0 DOF')
    angles = [52, 35, 74, 103]
    for angle in angles:
        p.fill('[data-field="/feature/constraints/0/drive"]', str(angle))
        click('apply')
        assert not p.locator('#wb-status.bad').count(), p.inner_text('#wb-status')
        links = measure(f'link-{angle}.step', 4)
        # Ground and coupler are the longest links, with coupler above the ground.
        centre = max(links, key=lambda item: item[1][2])[1]
        theta = math.radians(angle)
        assert math.dist(centre, (36*math.cos(theta), 36*math.sin(theta), 19)) < 1e-5, centre
    p.fill('[data-field="/feature/constraints/0/drive"]', '190')
    click('apply')
    expect(p.locator('#wb-status.bad')).to_be_visible()
    assert download('step', 'rejected-drive.step').read_bytes() == (out/'link-103.step').read_bytes()
    click('new')
    p.get_by_role('button', name='NURBS', exact=True).click()
    click('apply')
    roof = measure('Freeform.step')[0][0]
    assert 'RATIONAL_B_SPLINE_SURFACE' in (out/'Freeform.step').read_text()
    p.screenshot(path=out/'Freeform.png')
    p.fill('[data-field="/feature/patch/steps"]', '12')
    click('apply')
    assert download('step', 'coarse.step').read_bytes() == (out/'Freeform.step').read_bytes()
    p.fill('[data-field="/feature/patch/net/1/1/2"]', '45')
    click('apply')
    higher = measure('raised.step')[0][0]
    assert higher > roof
    p.fill('[data-field="/feature/patch/net/1/1/3"]', '0')
    click('apply')
    expect(p.locator('#wb-status.bad')).to_be_visible()
    load(out/'raised.step')
    expect(p.locator('[data-field="/feature/patch/net/1/1/2"]')).to_have_value('45')
    assert math.isclose(measure('raised-restored.step')[0][0], higher, rel_tol=1e-8)
    load(out/'block.stp')
    p.locator('.wb-ribbon').get_by_role('button', name='Fillet').click()
    p.check('#wb-variable')
    p.fill('[data-field="/feature/end_radius"]', '9')
    click('apply')
    taper = measure('Variable-Fillet.step')[0][0]
    expected = 18000 - 15*(4-math.pi)*(2**2+2*9+9**2)/3
    assert math.isclose(taper, expected, rel_tol=1e-6), (taper, expected)
    p.screenshot(path=out/'Variable-Fillet.png')
    cavity = out/'Cavity.forma.json'
    cavity.write_text(json.dumps(dict(version=1, nodes=[
        dict(id=1, feature=dict(kind='rectangle', x=0, y=0, width=40, height=30)),
        dict(id=2, feature=dict(kind='extrude', profile=1, height=20)),
        dict(id=3, feature=dict(kind='circle', x=0, y=0, radius=6)),
        dict(id=4, feature=dict(kind='extrude', profile=3, height=10), pose=dict(z=5)),
        dict(id=5, feature=dict(kind='boolean', left=2, right=4, mode='cut')),
    ])))
    p.set_input_files('#wb-file', cavity)
    expect(p.locator('#wb-tree button')).to_have_count(5)
    volume = measure('Cavity.step')[0][0]
    assert math.isclose(volume, 24000-360*math.pi, rel_tol=1e-8)
    load(out/'Cavity.step')
    assert math.isclose(measure('cavity-restored.step')[0][0], volume, rel_tol=1e-8)
    from OCP.BRepAlgoAPI import BRepAlgoAPI_Cut
    from OCP.gp import gp_Ax2, gp_Dir, gp_Pnt
    from OCP.Interface import Interface_Static
    stock = BRepPrimAPI_MakeBox(40, 30, 20).Shape()
    tool = BRepPrimAPI_MakeCylinder(gp_Ax2(gp_Pnt(20, 15, 5), gp_Dir(0, 0, 1)), 6, 10).Shape()
    foreign = BRepAlgoAPI_Cut(stock, tool).Shape()
    old = Interface_Static.CVal_s('write.step.unit')
    try:
        assert Interface_Static.SetCVal_s('write.step.unit', 'INCH')
        write_foreign(foreign, out/'inch.step')
    finally:
        Interface_Static.SetCVal_s('write.step.unit', old)
    assert 'CONVERSION_BASED_UNIT' in (out/'inch.step').read_text()
    load(out/'inch.step')
    converted = measure('converted.step')[0][0]
    assert math.isclose(converted, inspect(out/'inch.step')['volume_mm3'], rel_tol=1e-7)
    load(path)
    click('simulate')
    p.wait_for_selector('#wb-status.bad, #state')
    assert not p.locator('#wb-status.bad').count(), p.inner_text('#wb-status')
    p.wait_for_function("""() => document.querySelector('#state')?.textContent === 'Complete'
                            || !!document.querySelector('#note.error')""", timeout=120000)
    assert not p.locator('#note.error').count(), p.inner_text('#note')
    receipt = p.inner_text('#receipt')
    assert receipt == '4 / 4 actions verified', receipt
    return dict(**exchange_results, free_dof=1, driven_dof=0, drive_angles_deg=angles, roof_mm3=roof, raised_mm3=higher, tapered_mm3=taper,
                cavity_mm3=volume, inch_converted_mm3=converted, features=len(design['nodes']), cover=cover, edited=edited,
                roundtrips=['Forma', 'Open Cascade'], foreign_cylinder=cylinder,
                selected_edge=selected, rim_blend=blend, transverse_bore=bore, simulation=receipt)


def main() -> None:
    """Require zero network attempts and no browser errors."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('html', type=Path)
    parser.add_argument('out', type=Path)
    parser.add_argument('--assembly-only', action='store_true')
    args = parser.parse_args()
    if not __debug__:
        raise ValueError('Enable Python assertions')
    args.out.mkdir(parents=True, exist_ok=False)
    result = run_offline(args.html, args.out, lambda page: exercise(page, args.out, args.assembly_only))
    (args.out/'results.json').write_text(json.dumps(result, indent=2)+'\n')


if __name__ == '__main__':
    main()
