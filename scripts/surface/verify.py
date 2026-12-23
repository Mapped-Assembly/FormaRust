"""Compare native Rust with offline WASM and capture matched browser frames."""

import argparse
import base64
import json
import math
from pathlib import Path
from typing import Any

from playwright.sync_api import Page, sync_playwright
from prepare import CONFIG, LIMITS


def delta(a: Any, b: Any) -> float:
    """Return the largest absolute error across matching numeric structures."""
    if isinstance(a, dict):
        assert a.keys() == b.keys()
        return max(delta(a[k], b[k]) for k in a)
    if isinstance(a, list):
        return max(delta(x, y) for x, y in zip(a, b, strict=True))
    return abs(a-b)


def ready(page: Page) -> None:
    """Wait for a worker result or surface the real diagnosis."""
    page.wait_for_function("""()=>/Ready|Rejected/.test(document.getElementById('status').textContent)""")
    assert 'Ready' in page.inner_text('#status'), page.inner_text('#status')


def save(page: Page, selector: str) -> bytes:
    """Exercise a download through the public controls."""
    with page.expect_download() as download:
        page.click('#'+selector)
    return download.value.path().read_bytes()


def check(page: Page, folder: Path, c: dict[str, Any]) -> dict[str, Any]:
    """Check one size and detail level without using renderer-specific fixtures."""
    key = c['key']
    native = json.loads((folder/f'{key}.json').read_bytes())
    page.evaluate("""key=>{
      const [part,edit,level]=key.split('-');
      $('part').value=part;$('edit').value=edit;$('level').value=level;
      window.started=performance.now();rebuild();
    }""", key)
    ready(page)
    out = page.evaluate("""()=>({ms:performance.now()-started,samples:record.samples,
        volume:record.part.analytic_volume,mass:record.mass,faces:record.part.mesh.length,
        errors:[record.diagnostic,record.invalid]})""")
    assert out['faces'] == len(native['part']['mesh'])
    probes = out.pop('samples')
    error = delta(probes,native['samples'])
    assert error <= LIMITS['max_native_wasm_sample_delta']
    anchor = math.dist(probes[0][0]['point_mm'],c['anchor'])
    assert anchor <= LIMITS['max_anchor_drift_mm']
    pitch = abs((probes[1][0]['turns']-probes[0][0]['turns']-1)*c['pitch'])
    assert pitch <= LIMITS['max_pitch_error_mm']
    out.update(sample_delta=error, anchor_mm=anchor, pitch_error_mm=pitch)
    if c['seam']:
        a,b = [probes[i] for i in c['seam']]
        out['seam_mm'] = math.dist(a[0]['point_mm'],b[0]['point_mm'])
        assert out['seam_mm'] <= LIMITS['max_seam_gap_mm']
        assert delta(a[1],b[1]) <= LIMITS['max_native_wasm_sample_delta']
    if c['detail']:
        assert abs(out['volume']-c['volume']) <= CONFIG['max_volume_error_mm3']
        assert abs(out['mass']-native['mass']) <= CONFIG['max_mass_error_kg']
        assert save(page,'xml') == (folder/f'{key}.xml').read_bytes()
    step = save(page,'step')
    assert step == (folder/f'{key}.step').read_bytes(), key+' STEP mismatch'
    glb = save(page,'glb')
    assert glb[:4] == b'glTF'
    case = save(page,'save')
    saved = json.loads(case)
    assert saved['nodes'][c['owner']-1]['finish']['layers'][0]['id'] == 'grain'
    if c['detail']:
        assert saved['nodes'][-1]['feature']['pattern'] == c['detail']['feature']['pattern']
    page.set_input_files('#file',{'name':'test.json','mimeType':'application/json','buffer':case})
    page.wait_for_function("()=>$('file').value===''")
    ready(page)
    assert save(page,'save') == case
    assert save(page,'glb') == glb
    assert page.evaluate("()=>record.step") == step.decode()
    native['tile'] = base64.b64encode((folder/f'{key}.bin').read_bytes()).decode()
    images = LIMITS['image']
    frames = page.evaluate("""({native,angles})=>{
      native.tile=new Float32Array(Uint8Array.from(atob(native.tile),c=>c.charCodeAt(0)).buffer);
      const oracle=render(current,native);
      let tileError=0;
      for(let i=0;i<native.tile.length;i++)tileError=Math.max(tileError,Math.abs(native.tile[i]-record.tile[i]));
      const captures=[];
      for(const angle of angles){
        const start=performance.now();
        $('light').value=angle;$('light').dispatchEvent(new Event('input'));
        const ms=performance.now()-start;
        const expected=oracle(angle);
        const actual=['bare','partView'].map(id=>$(id).getContext('2d').getImageData(0,0,W,H));
        let changed=0;
        const mae=actual.map(({data},j)=>{
          let sum=0;
          for(let i=0;i<data.length;i+=4){
            if(j===1&&Math.abs(data[i]-actual[0].data[i])>3)changed++;
            for(let k=i;k<i+3;k++)sum+=Math.abs(data[k]-expected[j].data[k]);
          }
          return sum/(W*H*3);
        });
        captures.push({angle,ms,mae,changed});
      }
      return {tileError,captures};
    }""", dict(native=native,angles=images['light_azimuth_deg']))
    assert frames['tileError'] <= LIMITS['max_native_wasm_sample_delta']
    for frame in frames['captures']:
        assert max(frame['mae']) <= images['max_mean_absolute_channel_error_8bit']
        assert frame['changed'] >= CONFIG['min_changed_pixels']
    out.update(frames)
    page.evaluate("() => {$('light').value=45;light()}")
    page.locator('section').screenshot(path=folder/f'{key}.png')
    return out


def main() -> None:
    """Run in an isolated browser with all networking disabled."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('folder',type=Path)
    parser.add_argument('--chromium')
    args = parser.parse_args()
    folder = args.folder
    suite = json.loads((folder/'suite.json').read_bytes())
    html = folder/'Surface-Bench.html'
    with sync_playwright() as pw:
        browser = pw.chromium.launch(executable_path=args.chromium)
        page = browser.new_page(offline=True, viewport={'width':1200,'height':820})
        page.set_default_timeout(120000)
        errors = []
        page.on('pageerror',lambda e: errors.append(str(e)))
        page.on('request',lambda r: errors.append(r.url) if r.url.startswith('http') else None)
        page.goto(html.resolve().as_uri())
        ready(page)
        report = dict(browser=browser.version, cold_ms=page.evaluate('performance.now()'),
                      html_bytes=html.stat().st_size,cases={})
        print(report,flush=True)
        page.click('#play')
        page.wait_for_function("()=>Number($('light').value)>=6")
        page.click('#play')
        for c in suite:
            row = check(page,folder,c)
            report['cases'][c['key']] = row
            print(c['key'],row['ms'],row['sample_delta'],flush=True)
            (folder/'results.json').write_text(json.dumps(report,indent=2)+'\n')
        assert not errors, errors
        browser.close()
    limits = CONFIG['budgets']
    assert report['html_bytes']<=limits['html_bytes'] and report['cold_ms']<=limits['cold_ms']
    for row in report['cases'].values():
        assert row['ms'] <= limits['rebuild_ms']
        assert max(f['ms'] for f in row['captures']) <= limits['light_ms']


if __name__ == '__main__':
    main()
