async ([source, baseline, cycles, reference]) => {
  const { viewport } = await import(source);
  const check = (ok, message) => { if (!ok) throw Error(message); };
  const frame = () => new Promise(requestAnimationFrame);
  const canvas = () => {
    const c = document.createElement('canvas');
    c.style.cssText = 'position:absolute;top:0;left:0;width:800px;height:600px';
    document.body.append(c);
    return c;
  };
  const view = canvas(), ink = canvas();
  const gl = view.getContext('webgl2', {alpha: true, antialias: true});
  const renderer = gl.getParameter(gl.getExtension('WEBGL_debug_renderer_info').UNMASKED_RENDERER_WEBGL);
  let calls = 0, bytes = 0, peakBuffers = 0;
  const buffers = new Set();
  for (const name of ['createBuffer', 'deleteBuffer', 'bufferData', 'bufferSubData']) {
    const original = gl[name].bind(gl);
    gl[name] = (...args) => {
      const result = original(...args);
      if (name === 'createBuffer') buffers.add(result);
      else if (name === 'deleteBuffer') buffers.delete(args[0]);
      else {
        calls++;
        const data = args[name === 'bufferData' ? 1 : 2];
        bytes += data.byteLength ?? data;
      }
      peakBuffers = Math.max(peakBuffers, buffers.size);
      return result;
    };
  }
  const grid = [];
  for (let x = 0; x < 100; x++) for (let y = 0; y < 100; y++) {
    const a = [x,y,0], b = [x+1,y,0], c = [x+1,y+1,0], d = [x,y+1,0];
    grid.push([a,b,c], [a,c,d]);
  }
  const body = { id: 1, bounds: [[0,0,0],[100,100,0]], mesh: grid };
  const scene = { bodies: [body], clashes: [], profiles: {} };
  const empty = { bodies: [], clashes: [], profiles: {} };
  const heap = () => performance.memory?.usedJSHeapSize;
  const collect = () => { globalThis.gc?.(); return heap(); };
  const initialHeap = collect();
  const start = performance.now();
  const api = viewport(view, ink);
  api.fit(scene);
  api.draw(scene);
  check(ink.dataset.renderer === 'webgl2', 'GPU setup failed');
  // Synchronize the framebuffer, including rasterization, before ending each sample.
  const pixel = new Uint8Array(4);
  const sync = () => gl.readPixels(400, 300, 1, 1, gl.RGBA, gl.UNSIGNED_BYTE, pixel);
  sync();
  const firstMs = performance.now() - start;
  check(pixel[3] && calls === 1 && bytes === 1440000, 'initial upload');
  const timings = [];
  calls = bytes = 0;
  let peakHeap = heap();
  for (let i = 0; i < 20; i++) {
    await frame();
    const t = performance.now();
    api.orbit(1, 1);
    api.zoom(i % 2 ? 1.01 : 1/1.01);
    api.pan(1,-1);
    api.draw(scene);
    sync();
    timings.push(performance.now() - t);
    peakHeap = Math.max(peakHeap, heap());
  }
  timings.sort((a,b) => a-b);
  const metrics = {renderer, firstMs, calls, bytes, p50: timings[9], p95: timings[18], initialHeap, peakHeap};
  check(calls === (baseline ? 20 : 0) && bytes === (baseline ? 28800000 : 0), 'camera uploads');
  api.draw(scene, 1);
  api.draw({...scene, clashes: [[1,2]]});
  if (!baseline) check(!calls, 'selection or clash upload');
  api.top();
  api.fit(scene);
  const sheet = {id: 2, bounds: [[25,25,1],[75,75,1]],
    mesh: [[[25,25,1],[75,25,1],[75,75,1],[25,75,1]]]};
  const edited = {...scene, surfaces: [sheet]};
  api.draw(edited, 2);
  sync();
  check(api.pick(400,300) === 2 && pixel[1] > pixel[0], 'front sheet');
  if (!baseline) check(calls === 1 && bytes === 144, 'unchanged body reuploaded');
  const front = Array.from(pixel);
  sheet.mesh = [sheet.mesh[0].slice().reverse()];
  api.draw(edited, 2);
  sync();
  check(pixel[1] < front[1] / 2 && api.pick(400,300) === 2, 'reverse sheet');
  api.draw({...edited, paths: [{id: 3, points: [[0,50,0],[100,50,0]]}]}, 3);
  check(api.pick(400,300) === 3, 'probe priority');
  api.draw(edited, 2, true, null, 10);
  check(api.pick(400,300) === undefined, 'stale sketch hit');
  for (let i = 0; i < cycles; i++) {
    const replacement = {...body, mesh: grid.slice()};
    api.draw({...scene, bodies: [replacement]});
    replacement.mesh = sheet.mesh;
    api.draw({...scene, bodies: [replacement]});
    check(api.pick(400,300) === 1 && api.pick(260,300) === undefined, 'stale geometry');
    api.draw(empty);
    if (!baseline) check(!buffers.size, 'buffer survived unload');
    peakHeap = Math.max(peakHeap, heap());
    // Let Chromium drain submitted commands and dispose staging arrays
    // before sampling retained memory, including at the warm checkpoint.
    await frame();
    if (i === 9) metrics.warmHeap = collect();
  }
  metrics.peakHeap = peakHeap;
  await frame();
  metrics.unloadedHeap = collect();
  metrics.peakBuffers = peakBuffers;
  if (!baseline) check(peakBuffers === 2, 'unbounded buffers');
  check(gl.getError() === gl.NO_ERROR, 'WebGL error');
  api.draw(edited, 2);
  const loss = gl.getExtension('WEBGL_lose_context');
  loss.loseContext();
  for (let i = 0; i < 60 && ink.dataset.renderer !== 'software'; i++) await frame();
  check(ink.dataset.renderer === 'software' && api.pick(400,300) === 2, 'loss during edit');
  const sample = () => ink.getContext('2d').getImageData(400,300,1,1).data;
  check(sample()[3] === 255 && sample()[1] < front[1] / 2, 'software redraw');
  api.draw(scene, 1);
  check(api.pick(400,300) === 1 && sample()[1] > sample()[0], 'software edit');
  if (!baseline) {
    loss.restoreContext();
    for (let i = 0; i < 60 && ink.dataset.renderer !== 'webgl2'; i++) await frame();
    check(ink.dataset.renderer === 'webgl2' && api.pick(400,300) === 1, 'restore latest edit');
    api.draw(scene, 1);
    sync();
    check(pixel[3] && buffers.size === 1 && gl.getError() === gl.NO_ERROR, 'restored geometry');
  }
  api.destroy();
  if (!baseline) check(!buffers.size, 'loss leaked buffers');
  const fresh = canvas(), overlay = canvas();
  const next = viewport(fresh, overlay);
  next.fit(scene);
  next.draw(scene);
  check(overlay.dataset.renderer === 'webgl2' && next.pick(400,300) === 1, 'reopen');
  next.destroy();
  await frame();
  metrics.finalHeap = collect();
  const disabled = canvas(), software = canvas();
  disabled.getContext = () => null;
  const cpu = viewport(disabled, software);
  cpu.fit(edited);
  cpu.draw(edited, 2);
  check(software.dataset.renderer === 'software' && cpu.pick(400,300) === 2, 'cold fallback');
  cpu.destroy();
  if (reference) {
    const previous = await import(reference);
    const screens = [previous.viewport, viewport].map(make => {
      const surface = canvas(), overlay = canvas();
      const camera = make(surface, overlay);
      camera.fit(edited);
      return {camera, surface, overlay};
    });
    const matches = [];
    for (const mode of ['iso', 'top', 'orbit', 'clash']) {
      const results = screens.map(({camera, surface, overlay}) => {
        if (mode === 'top') camera.top();
        if (mode === 'orbit') {
          camera.orbit(52, -103);
          camera.pan(18, 32);
          camera.zoom(1.3);
        }
        const shown = {...edited, paths: [{id: 3, points: [[0,50,0],[100,50,0]]}],
          clashes: mode === 'clash' ? [[1,2]] : []};
        camera.draw(shown, mode === 'top' ? 3 : 1);
        const context = surface.getContext('webgl2');
        const image = new Uint8Array(800 * 600 * 4);
        context.readPixels(0, 0, 800, 600, context.RGBA, context.UNSIGNED_BYTE, image);
        const lines = overlay.getContext('2d').getImageData(0,0,800,600).data;
        const hits = [[200,300], [400,300], [420,340], [320,260], [700,10]]
          .map(([x,y]) => camera.pick(x,y));
        return {image, lines, hits};
      });
      const [a,b] = results;
      check(JSON.stringify(a.hits) === JSON.stringify(b.hits), 'pick mismatch ' + mode);
      check(a.lines.every((x,i) => x === b.lines[i]), 'overlay mismatch ' + mode);
      let changed = 0;
      for (let i = 0; i < a.image.length; i += 4) {
        for (let k = i; k < i+4; k++) {
          if (Math.abs(a.image[k]-b.image[k]) > 1) { changed++; break; }
        }
      }
      // Permit subpixel edge rounding on at most 0.1% of the viewport.
      check(changed <= 480, 'frame mismatch ' + mode + ' ' + changed);
      matches.push({mode, changed, hits: b.hits});
    }
    metrics.matches = matches;
    for (const {camera} of screens) camera.destroy();
  }
  return metrics;
}
