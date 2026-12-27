// Run after scripts/build-browser.sh and npm ci --prefix scripts/portability.
// Exercise the actual workbench handlers with the Rust document offline.
import { createRequire } from 'node:module';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';

const { chromium } = createRequire(new URL('./portability/package.json', import.meta.url))('playwright');
const baseline = process.argv[3]; // Optional path to the pre-optimization index.js.
const pkg = process.argv[2] || 'bindings/browser/pkg';
const browser = await chromium.launch({ executablePath: process.env.CHROMIUM });
try {
  const page = await browser.newPage({ viewport: { width: 1440, height: 900 } });
  const errors = [];
  page.on('pageerror', error => errors.push(error));
  // Serve only local modules, including the two text imports normally bundled by esbuild.
  await page.route('**/*', route => {
    const name = new URL(route.request().url()).pathname.slice(1);
    // Workbench also imports the shared motion runtime and four-bar fixture.
    if (name === 'browser/node_modules/@mujoco/mujoco/mujoco.js')
      return route.fulfill({ path: join('bindings', name), contentType: 'text/javascript' });
    if (name === 'fixtures/assembly180/four-bar.forma.json')
      return route.fulfill({ path: name, contentType: 'application/json' });
    if (!name) return route.fulfill({ contentType: 'text/html', body: '<!doctype html><body>' });
    if (!/^[\w.-]+\.(js|wasm|html|css)$/.test(name)) return route.abort();
    const file = join(name.startsWith('forma_wasm') ? pkg : 'bindings/studio/workbench', name);
    if (name.endsWith('.wasm')) return route.fulfill({ path: file, contentType: 'application/wasm' });
    const text = readFileSync(name === 'index.js' && baseline ? baseline : file, 'utf8');
    const body = name.endsWith('.js') ? text : 'export default ' + JSON.stringify(text);
    return route.fulfill({ body, contentType: 'text/javascript' });
  });
  await page.goto('https://workbench.invalid/');
  await page.evaluate(async () => {
    const wasm = await import('/forma_wasm.js');
    await wasm.default();
    window.CadDocument = wasm.CadDocument;
    window.mount = (await import('/index.js')).mountWorkbench;
  });
  await page.unrouteAll();
  await page.context().setOffline(true);
  const dense = JSON.parse(readFileSync('fixtures/blends178/dense-14deg.json', 'utf8'));
  const results = await page.evaluate(async ([dense, baseline, expected]) => {
    const check = (ok, message) => { if (!ok) throw Error(message); };
    const frame = () => new Promise(requestAnimationFrame);
    const click = id => document.getElementById('wb-' + id).click();
    const cylinders = { nodes: [] };
    for (let i = 0; i < 32; i++) {
      const id = 2 * i + 1;
      cylinders.nodes.push(
        { id, feature: { kind: 'circle', x: 0, y: 0, radius: 10 } },
        { id: id + 1, feature: { kind: 'extrude', profile: id, height: 5 }, pose: { x: 30 * i } },
      );
    }
    async function exercise(design, extended) {
      const doc = new CadDocument();
      let commitReply, previews = 0, bytes = 0, commits = 0, rejected = 0;
      const translations = [];
      let inspectorLoads = 0;
      const edit = doc.edit.bind(doc);
      doc.edit = (revision, request, preview) => {
        let reply;
        try {
          reply = edit(revision, request, preview);
        } catch (error) {
          rejected++;
          throw error;
        }
        if (!preview) {
          commitReply = reply;
          commits++;
        } else if (JSON.parse(request).op === 'load') {
          inspectorLoads++;
        } else if (['replace', 'move'].includes(JSON.parse(request).op)) {
          if (!baseline) translations.push([JSON.parse(request), JSON.parse(reply).translation]);
          previews++;
          bytes += new TextEncoder().encode(reply).length;
        }
        return reply;
      };
      localStorage.clear();
      mount(doc, null, null, design);
      click('move');
      click('top');
      await frame();
      const ink = document.querySelector('#wb-ink');
      // Drive a recorded burst within a single JS task. Synthetic pointers
      // have no browser capture, so dispatch the capture loss explicitly.
      ink.setPointerCapture = () => {};
      const { width, height, left, top } = ink.getBoundingClientRect();
      const original = JSON.parse(commitReply);
      const parts = original.scene.bodies;
      const target = parts.at(-1);
      const bounds = [0, 1, 2].map(axis => {
        const values = parts.flatMap(part => part.bounds.map(p => p[axis]));
        return [Math.min(...values), Math.max(...values)];
      });
      const scale = Math.min(width, height) * 0.86 / Math.hypot(...bounds.map(([a,b]) => b-a));
      const center = axis => (target.bounds[0][axis] + target.bounds[1][axis] - bounds[axis][0] - bounds[axis][1]) / 2;
      const x = left + width/2 + scale * center(0), y = top + height/2 - scale * center(1);
      const send = (type, mm = 0, pointerId = 1) => ink.dispatchEvent(new PointerEvent(type, {
        pointerId, clientX: x + scale * mm, clientY: y, bubbles: true,
      }));
      const down = () => send('pointerdown');
      const move = mm => send('pointermove', mm);
      const up = mm => send('pointerup', mm);
      const settle = async () => { await frame(); await frame(); };
      const elapsed = [];
      let pointerDownMs;
      for (const samples of [[1, 3, 5], [4.9, 5.1], [8, 10]]) {
        await frame();
        const start = performance.now();
        if (!elapsed.length) {
          down();
          pointerDownMs = performance.now() - start;
        }
        samples.forEach(move);
        await settle();
        elapsed.push(performance.now() - start);
      }
      check(previews === expected, 'unexpected preview count ' + previews);
      if (!baseline) {
        check(bytes < 1024, 'unexpected mesh data in translation');
        // Compare every distinct preview with an independent full rebuild.
        for (const [cmd, patch] of translations) {
          check(patch?.id === target.id, 'missing translation');
          const node = structuredClone(original.nodes.find(n => n.id === cmd.id));
          Object.assign(node.pose, { x: cmd.x, y: cmd.y });
          const full = JSON.parse(edit(original.revision, JSON.stringify({ op: 'replace', node }), true));
          const body = full.scene.bodies.find(b => b.id === cmd.id);
          const matches = (a, b) => a.every((v, k) => Math.abs(v + patch.delta[k] - b[k]) < 1e-7);
          check(target.mesh.length === body.mesh.length && target.mesh.every((face, i) =>
            face.length === body.mesh[i].length && face.every((p, j) => matches(p, body.mesh[i][j]))), 'mesh');
          check(body.bounds.every((p, i) => p.every((v, j) => Math.abs(v - patch.bounds[i][j]) < 1e-7)), 'bounds');
          check(JSON.stringify(full.scene.clashes) === JSON.stringify(patch.clashes), 'clashes');
          check(JSON.stringify(full.scene.solver) === JSON.stringify(original.scene.solver), 'solver');
        }
      }
      let uploads = 0;
      const gl = WebGL2RenderingContext.prototype;
      const upload = gl.bufferData;
      gl.bufferData = function (...args) {
        uploads++;
        return upload.apply(this, args);
      };
      const loadsBeforeRelease = inspectorLoads;
      const selector = () => document.querySelector('#wb-blend-pick')?.innerHTML;
      const targets = selector();
      const releaseStart = performance.now();
      try {
        up(10);
      } finally {
        gl.bufferData = upload;
      }
      const pointerUpMs = performance.now() - releaseStart;
      check(document.querySelector('#wb-move').classList.contains('on'), 'move tool lost on release');
      check(commits === 2 && previews === expected, 'duplicate release');
      const committed = JSON.parse(commitReply);
      const commitBytes = new TextEncoder().encode(commitReply).length;
      if (extended && (!baseline || committed.patch)) {
        check(committed.patch?.body.id === target.id && !committed.scene, 'expected one replacement body');
        check(commitBytes < 100000, 'unexpected release payload');
        if (ink.dataset.renderer === 'webgl2') check(uploads === 1, 'unchanged meshes reuploaded');
        const { body, clashes } = committed.patch;
        committed.scene = { ...original.scene, clashes, bodies: [...parts.slice(0, -1), body] };
      } else if (!baseline) {
        check(inspectorLoads === loadsBeforeRelease, 'inspector rebuilt the fillet parent');
        check(targets && selector() === targets, 'blend targets changed on release');
        const { rigid, clashes } = committed.patch;
        check(rigid.id === target.id && !rigid.mesh && !committed.scene, 'expected rigid fillet update');
        check(commitBytes < 32000 && uploads === 0, 'dense mesh resent or reuploaded');
        const { delta, ...fields } = rigid;
        const mesh = target.mesh.map(face => face.map(p => p.map((v, k) => v + delta[k])));
        committed.scene = { ...original.scene, clashes, bodies: [{ ...target, ...fields, mesh }] };
      }
      const moved = committed.nodes.find(n => n.id === target.id);
      check(moved.pose.x === original.nodes.find(n => n.id === target.id).pose.x + 10, 'final offset');
      check(JSON.parse(localStorage.getItem('forma-workbench-v1')).nodes.find(n => n.id === target.id).pose.x === moved.pose.x,
        'autosave missed move');
      check(document.querySelector('#wb-tree .on').dataset.id === String(target.id), 'selection');
      const fresh = new CadDocument();
      try {
        const reopen = JSON.parse(fresh.edit(0, JSON.stringify({op:'load', nodes:committed.nodes}), false));
        check(JSON.stringify(reopen.scene) === JSON.stringify(committed.scene), 'scene mismatch');
        check(fresh.step() === doc.step(), 'STEP mismatch');
      } finally {
        fresh.free();
      }
      const result = { parts: parts.length, previews, bytes, commitBytes, uploads, elapsed, pointerDownMs, pointerUpMs };
      if (extended && !baseline) {
        click('undo');
        check(JSON.stringify(JSON.parse(commitReply).nodes) === JSON.stringify(original.nodes), 'single undo');
        click('move');
        click('top');
        async function interrupt(action, expectedCommits) {
          const before = previews;
          down();
          move(5);
          action();
          up(5);
          await settle();
          check(previews === before && commits === expectedCommits, 'stale move after ' + action);
        }
        await interrupt(() => send('pointercancel'), 3);
        await interrupt(() => send('lostpointercapture'), 3);
        await interrupt(() => document.querySelector('#wb-tree [data-id="2"]').click(), 3);
        click('move');
        click('top');
        down();
        move(5);
        send('pointerup', 10, 2);
        await settle();
        check(previews === 3 && commits === 3, 'foreign pointer ended drag');
        move(10);
        up(2000000);
        await settle();
        check(rejected === 1 && commits === 3 && JSON.parse(commitReply).redo, 'invalid release changed history');
        down();
        move(5);
        up(15);
        await settle();
        check(commits === 4 && JSON.parse(commitReply).nodes.at(-1).pose.x === moved.pose.x + 5, 'release flush');
        // Restore the original camera and fixture before each history boundary.
        click('undo');
        click('move');
        click('top');
        down();
        move(5);
        await settle();
        up(0);
        check(commits === 5 && JSON.parse(commitReply).redo, 'return to origin changed history');
        await interrupt(() => click('undo'), 6);
        click('redo');
        click('move');
        click('top');
        await interrupt(() => click('new'), 8);
        check(!JSON.parse(commitReply).nodes.length, 'load replaced by pending move');
        click('undo');
        click('move');
        click('top');
        await interrupt(() => click('back'), 9);
      } else {
        if (!baseline) {
          // Another drag must use the same origin after a rigid commit.
          send('pointerdown', 10);
          move(15);
          await settle();
          up(15);
          const again = JSON.parse(commitReply);
          check(again.patch?.rigid?.delta[0] === 15 && !again.patch.rigid.mesh, 'second rigid move');
          check(inspectorLoads === loadsBeforeRelease, 'second drag rebuilt the fillet parent');
          click('undo');
          check(inspectorLoads > loadsBeforeRelease, 'undo retained stale inspector data');
          check(JSON.stringify(JSON.parse(commitReply).nodes) === JSON.stringify(committed.nodes), 'dense undo');
          click('redo');
          check(JSON.stringify(JSON.parse(commitReply).nodes) === JSON.stringify(again.nodes), 'dense redo');
        }
        click('back');
      }
      await settle();
      return result;
    }
    return [await exercise(cylinders, true), await exercise(dense, false)];
  }, [dense, !!baseline, Number(process.argv[4] || (baseline ? 7 : 2))]);
  // Reuse a single mesh array and check both projection paths and picking.
  if (!baseline) await page.evaluate(async () => {
    const { viewport } = await import('/view.js');
    for (const forceSoftware of [false, true]) {
      const canvas = document.createElement('canvas'), ink = document.createElement('canvas');
      canvas.style.cssText = 'width:320px;height:240px';
      document.body.append(canvas, ink);
      if (forceSoftware) canvas.getContext = () => null;
      const view = viewport(canvas, ink);
      try {
        const body = {
          id: 1, bounds: [[-4,-4,0],[4,4,0]],
          mesh: [[[-4,-4,0],[4,-4,0],[4,4,0],[-4,4,0]]],
        };
        const scene = { bodies: [body], clashes: [] };
        view.top();
        view.fit(scene);
        view.zoom(0.4);
        view.draw(scene);
        const delta = [12,0,0];
        const bounds = body.bounds.map(p => p.map((x,i) => x + delta[i]));
        view.draw({ ...scene, bodies: [{ ...body, bounds, delta }] });
        const [x, y] = view.project(delta);
        const alpha = (x, y) => {
          if (ink.dataset.renderer === 'software')
            return ink.getContext('2d').getImageData(x, y, 1, 1).data[3];
          const gl = canvas.getContext('webgl2'), pixel = new Uint8Array(4);
          gl.readPixels(x, canvas.height - 1 - y, 1, 1, gl.RGBA, gl.UNSIGNED_BYTE, pixel);
          return pixel[3];
        };
        if (view.pick(x,y) !== 1 || view.pick(160,120) !== undefined || !alpha(x,y) || alpha(160,120))
          throw Error('translated display or picking failed on ' + ink.dataset.renderer);

        // Count mesh access after rendering to guard drag startup independently of frame timing.
        let reads = 0;
        const bodies = Array.from({ length: 32 }, (_, i) => ({
          id: i + 1, delta: [30*i, 0, 0],
          bounds: body.bounds.map(([x,y,z]) => [x + 30*i,y,z]),
          get mesh() { reads++; return body.mesh; },
        }));
        const row = { bodies, clashes: [] };
        view.fit(row);
        for (const camera of [view.top, view.iso]) {
          camera();
          view.draw(row);
          reads = 0;
          const [px, py] = view.project(bodies.at(-1).delta);
          if (view.pick(px, py) !== 32 || reads !== 1)
            throw Error('expected only the last mesh to be tested, read ' + reads);
        }
        // A Boolean display mesh can reach outside its collision bounds.
        view.draw({ ...scene, bodies: [{ ...body, bounds, boolean_result: {} }] });
        const [bx, by] = view.project([0,0,0]);
        if (view.pick(bx, by) !== 1) throw Error('remeshed Boolean missed');
      } finally {
        view.destroy();
        canvas.remove();
        ink.remove();
      }
    }
  });
  // Also exercise real pointer capture with snapping disabled.
  await page.evaluate(() => {
    localStorage.clear();
    mount(new CadDocument(), null, null, { nodes: [
      { id: 1, feature: { kind: 'circle', x: 0, y: 0, radius: 10 } },
      { id: 2, feature: { kind: 'extrude', profile: 1, height: 5 } },
    ] });
  });
  await page.click('#wb-move');
  await page.click('#wb-top');
  await page.uncheck('#wb-snap');
  const box = await page.locator('#wb-ink').boundingBox();
  const x = box.x + box.width / 2, y = box.y + box.height / 2;
  await page.mouse.move(x, y);
  await page.mouse.down();
  await page.mouse.move(x + 37, y, { steps: 4 });
  await page.mouse.up();
  const offset = () => page.evaluate(() => JSON.parse(localStorage.getItem('forma-workbench-v1')).nodes[1].pose.x);
  const expected = 37 * Math.hypot(20, 20, 5) / (Math.min(box.width, box.height) * 0.86);
  if (Math.abs(await offset() - expected) > 1e-5) throw Error('unsnapped release');
  await page.click('#wb-undo');
  if (await offset() !== 0) throw Error('unsnapped undo');
  if (errors.length) throw errors[0];
  console.log(JSON.stringify(results));
} finally {
  await browser.close();
}
