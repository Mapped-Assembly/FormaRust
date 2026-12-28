"""Offline checks and measurements for the portable finish fixture."""

import argparse
import io
import json
import math
import statistics
import struct
import threading
from pathlib import Path
from typing import Any

import psutil
from PIL import Image
from playwright.sync_api import Page, sync_playwright


def ready(page: Page) -> None:
    """Fail immediately on a reported bake or reader error."""
    page.wait_for_function("""()=>{
        const s=document.querySelector('#status').textContent;
        if(s.includes('Cannot'))throw Error(document.querySelector('#error').textContent);
        return s.includes('Ready');
    }""")


def download(page: Page, button: str) -> bytes:
    """Return the bytes written by a user-facing save action."""
    with page.expect_download() as result:
        page.click('#' + button)
    return result.value.path().read_bytes()


def images(blob: bytes) -> list[bytes]:
    """Check material indices and independently decode each embedded PNG."""
    magic, version, total, length = struct.unpack_from('<4sIII', blob)
    assert (magic, version, total) == (b'glTF', 2, len(blob))
    manifest = json.loads(blob[20:20 + length])
    primitive = manifest['meshes'][0]['primitives'][0]
    assert {'TEXCOORD_0', 'TANGENT', 'NORMAL', 'POSITION'} <= primitive['attributes'].keys()
    mat = manifest['materials'][primitive['material']]
    pbr = mat['pbrMetallicRoughness']
    result = []
    for field in [pbr['baseColorTexture'], pbr['metallicRoughnessTexture'], mat['normalTexture']]:
        image = manifest['images'][manifest['textures'][field['index']]['source']]
        assert 'uri' not in image and image['mimeType'] == 'image/png'
        view = manifest['bufferViews'][image['bufferView']]
        start = 28 + length + view['byteOffset']
        png = Image.open(io.BytesIO(blob[start:start + view['byteLength']]))
        assert png.size == (256, 154)
        result.append(png.tobytes())
    assert max(result[1][2::4]) == 255 and min(result[1][2::4]) == 0
    assert min(result[2][2::4]) >= 128
    return result


def check(page: Page, html: Path, reference: Path) -> dict[str, Any]:
    """Verify the actual viewer, cache, edit persistence, and fallback."""
    page.goto(html.resolve().as_uri())
    ready(page)
    result = {'cold_ms': page.evaluate('performance.now()'), 'html_bytes': html.stat().st_size}
    print(result, flush=True)
    original = download(page, 'glb')
    assert original == reference.read_bytes()
    old = images(original)
    page.evaluate("""()=>{window.changed=performance.now();const a=document.querySelector('#angle');
        a.value=75;a.dispatchEvent(new Event('input'));a.dispatchEvent(new Event('change'));}""")
    ready(page)
    result['edit_ms'] = page.evaluate('performance.now()-window.changed')
    result['bake'] = page.inner_text('#time')
    assert result['bake'] != 'Cache hit'
    edited = download(page, 'glb')
    assert images(edited)[2] != old[2]
    saved = download(page, 'save')
    assert json.loads(saved)['nodes'][0]['finish']['layers'][0]['angle_deg'] == 75
    file = {'name': 'saved.json', 'mimeType': 'application/json', 'buffer': saved}
    page.set_input_files('#file', file)
    page.wait_for_function("document.querySelector('#time').textContent==='Cache hit'")
    page.select_option('#budget', '32768')
    ready(page)
    assert page.inner_text('#resolution') == '64 × 38'
    page.reload()
    ready(page)
    page.set_input_files('#file', file)
    page.wait_for_function("document.querySelector('#angle').value==='75'")
    ready(page)
    assert download(page, 'glb') == edited
    frames = page.evaluate("""async()=>{
        const samples=[],light=document.querySelector('#light');
        for(let i=0;i<65;i++){
            light.value=i-35;light.dispatchEvent(new Event('input'));
            samples.push(await new Promise(requestAnimationFrame));
        }
        return samples.slice(5).map((x,i)=>x-samples[i+4]);
    }""")
    result.update(frame_median_ms=statistics.median(frames),
                  frame_p95_ms=sorted(frames)[math.ceil(len(frames)*0.95)-1],
                  glb_bytes=len(original))
    page.set_viewport_size({'width':375,'height':820})
    assert page.evaluate('document.documentElement.scrollWidth') == 375
    return result


def main() -> None:
    """Collect sampled process-tree RSS for one isolated offline browser."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('html', type=Path)
    parser.add_argument('reference', type=Path)
    parser.add_argument('--chromium')
    args = parser.parse_args()
    with sync_playwright() as p:
        browser = p.chromium.launch(executable_path=args.chromium, args=['--enable-unsafe-swiftshader'])
        page = browser.new_page(offline=True, viewport={'width': 1100, 'height': 800})
        page.set_default_timeout(180000)
        rss: list[int] = []
        stop = threading.Event()

        def sample() -> None:
            """Sum Chromium RSS, including shared pages in each process."""
            while not stop.wait(0.25):
                total = 0
                for child in psutil.Process().children(recursive=True):
                    try:
                        if 'chrom' in child.name():
                            total += child.memory_info().rss
                    except psutil.NoSuchProcess:
                        pass
                rss.append(total)

        thread = threading.Thread(target=sample)
        thread.start()
        try:
            result = check(page, args.html, args.reference)
            result.update(chromium=browser.version, peak_rss_bytes=max(rss))
            print(json.dumps(result, indent=2))
        finally:
            stop.set()
            thread.join()
            browser.close()


if __name__ == '__main__':
    main()
