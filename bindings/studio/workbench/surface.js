// Author only the unique control points. Rust evaluates the cyclic extension,
// cuts the parameter domain and chooses the display triangles.
export function sheet(name = 'Sleeve') {
  const periodic = { degree: 3, periodic: true, knots: Array.from({ length: 15 }, (_, i) => i - 3) };
  const end = { degree: 2, periodic: false, knots: [0, 0, 0, 1, 1, 1] };
  const ring = (point) => Array.from({ length: 8 }, (_, i) => point(i * Math.PI / 4, i));
  const { sin, cos } = Math;
  const round = (a) => Math.round(a * 1e6) / 1e6;
  const s = { u: periodic, v: end, tolerance_mm: 0.35, trims: [] };
  if (name === 'Torus') {
    s.v = structuredClone(periodic);
    s.net = ring((u) => ring((v) => {
      const r = 18 + 6 * cos(v);
      return [round(r * cos(u)), round(r * sin(u)), round(6 * sin(v)), 1];
    }));
  } else if (name === 'Loft') {
    s.u = structuredClone(end);
    s.net = [0, 1, 2].map((i) => [0, 1, 2].map((j) =>
      [20 * i, 15 * j, 8 + 2 * i + j + (i === 1 && j === 1 ? 22 : 0), 1]));
    s.trims.push({ id: 1, points: [[0.25, 0.25], [0.75, 0.25], [0.75, 0.6], [0.5, 0.6], [0.5, 0.75], [0.25, 0.75]] });
  } else {
    // Face the opening toward the initial camera.
    s.net = ring((a, i) => [[18, -16], [27, 0], [16, 16]].map(([r, z]) =>
      [round(r * sin(a)), round(-r * cos(a)), z, i === 3 && z === 0 ? 1.25 : 1]));
    s.trims.push({ id: 1, points: [[0.92, 0.25], [1.08, 0.32], [1.07, 0.7], [0.93, 0.75]] });
  }
  return s;
}

export function sheetEditor({ pad, feature, display, create, field, element, button, dimensions }) {
  let shape = feature.surface;
  const root = '/feature/surface';
  const dirty = () => { pad.dataset.dirty = '1'; };
  if (create) {
    const presets = element('select', element('label', pad, 'Starting sheet'));
    presets.id = 'wb-sheet-preset';
    for (const choice of ['Sleeve', 'Torus', 'Loft']) element('option', presets, choice);
    presets.onchange = () => {
      feature.surface = shape = sheet(presets.value);
      controls();
    };
  }
  const content = element('div', pad);
  function controls() {
    content.replaceChildren();
    for (const k of Object.keys(dimensions)) if (k.startsWith('feature_surface_')) delete dimensions[k];
    const axes = ['u', 'v'].map((k) =>
      k.toUpperCase() + ' ' + (shape[k].periodic ? 'periodic' : 'clamped') + ' · degree ' + shape[k].degree);
    element('small', content, axes.join('  /  '));
    field(content, shape, 'tolerance_mm', root, 'Chord error mm');
    if (display) {
      const info = element('small', content,
        display.mesh.length + ' triangles · ' + display.sampled_error_mm.toPrecision(3) +
        ' mm sampled error · ' + display.seam_edges + ' seam edges');
      info.id = 'wb-sheet-report';
      info.dataset.result = JSON.stringify({ ...display, mesh: undefined, triangles: display.mesh.length });
    }
    element('small', content, 'Drag a point or edit its U and V values. Apply to rebuild. A loop may extend past 1 across a periodic seam.');
    const map = element('canvas', content);
    map.width = 480;
    map.height = 320;
    map.id = 'wb-trim-map';
    const ctx = map.getContext('2d');
    const editor = element('div', content);
    let handles = [];
    function paint() {
      handles = [];
      ctx.fillStyle = '#101d2b';
      ctx.fillRect(0, 0, 480, 320);
      ctx.strokeStyle = '#2d4259';
      ctx.lineWidth = 1;
      for (let i = 1; i < 10; i++) {
        ctx.beginPath();
        ctx.moveTo(i * 48, 0); ctx.lineTo(i * 48, 320);
        ctx.moveTo(0, i * 32); ctx.lineTo(480, i * 32);
        ctx.stroke();
      }
      ctx.strokeStyle = '#60dcca';
      ctx.lineWidth = 6;
      if (shape.u.periodic) { ctx.fillStyle = ctx.strokeStyle; for (const x of [0, 476]) ctx.fillRect(x, 0, 4, 320); }
      if (shape.v.periodic) { ctx.fillStyle = ctx.strokeStyle; for (const y of [0, 316]) ctx.fillRect(0, y, 480, 4); }
      ctx.lineWidth = 3;
      ctx.strokeStyle = '#ffbf69';
      ctx.fillStyle = '#ffbf692b';
      for (const trim of shape.trims ?? []) {
        for (const du of shape.u.periodic ? [-1, 0, 1] : [0])
          for (const dv of shape.v.periodic ? [-1, 0, 1] : [0]) {
            ctx.beginPath();
            for (const pt of trim.points) {
              const x = (pt[0] + du) * 480, y = (1 - pt[1] - dv) * 320;
              ctx.lineTo(x, y);
              handles.push({ pt, du, dv, x, y });
            }
            ctx.closePath(); ctx.fill(); ctx.stroke();
          }
      }
      ctx.fillStyle = '#ffe2b6';
      for (const { x, y } of handles) {
        ctx.beginPath(); ctx.arc(x, y, 8, 0, 2 * Math.PI); ctx.fill();
      }
      ctx.font = '18px monospace';
      ctx.fillStyle = '#c9d7e3';
      ctx.fillText('V ↑', 12, 25); ctx.fillText('U →', 425, 305);
    }
    const xy = (e) => [e.offsetX * 480 / map.clientWidth, e.offsetY * 320 / map.clientHeight];
    let drag;
    map.onpointerdown = (e) => {
      const [x, y] = xy(e);
      drag = handles.find((h) => Math.hypot(h.x - x, h.y - y) <= 18);
      if (drag) map.setPointerCapture(e.pointerId);
    };
    map.onpointermove = (e) => {
      if (!drag) return;
      const [x, y] = xy(e);
      drag.pt[0] = +(x / 480 - drag.du).toFixed(5);
      drag.pt[1] = +(1 - y / 320 - drag.dv).toFixed(5);
      dirty(); paint();
    };
    // Rebase the whole polygon when dragging its first vertex across a
    // seam. Wrapping just that point would change which part is cut away.
    function rebase(trim) {
      for (const [axis, k] of [['u', 0], ['v', 1]]) {
        const delta = Math.floor(trim.points[0][k]);
        if (shape[axis].periodic && delta && Number.isFinite(delta))
          for (const point of trim.points) point[k] -= delta;
      }
    }
    map.onlostpointercapture = () => {
      drag = null;
      shape.trims.forEach(rebase);
      loops();
    };
    function loops(open) {
      editor.replaceChildren();
      for (const k of Object.keys(dimensions)) if (k.startsWith('feature_surface_trims_')) delete dimensions[k];
      (shape.trims ??= []).forEach((trim, i) => {
        const box = element('details', editor);
        box.dataset.trim = trim.id;
        box.open = trim.id === open;
        element('summary', box, 'Loop ' + trim.id + ' · ' + trim.points.length + ' vertices');
        trim.points.forEach((pt, j) => {
          const path = root + '/trims/' + i + '/points/' + j;
          field(box, pt, '0', path, (j + 1) + ' · U');
          field(box, pt, '1', path, (j + 1) + ' · V');
          const actions = element('div', box, '', 'actions');
          button(actions, 'Insert after', () => {
            const q = trim.points[(j + 1) % trim.points.length];
            trim.points.splice(j + 1, 0, pt.map((v, k) => (v + q[k]) / 2));
            dirty(); loops(trim.id);
          });
          button(actions, 'Remove', () => {
            trim.points.splice(j, 1);
            if (j === 0) rebase(trim);
            dirty(); loops(trim.id);
          }).disabled = trim.points.length <= 3;
        });
        button(box, 'Delete loop', () => { shape.trims.splice(i, 1); dirty(); loops(); });
      });
      paint();
    }
    editor.oninput = paint;
    loops();
    button(content, 'Add opening', () => {
      const id = 1 + Math.max(0, ...shape.trims.map((t) => t.id));
      const slot = (id - 1) % 12;
      const x = 0.1 + (slot % 4) * 0.21, y = 0.1 + Math.floor(slot / 4) * 0.32;
      shape.trims.push({ id, points: [[x, y], [x + 0.12, y], [x + 0.12, y + 0.11], [x, y + 0.11]] });
      dirty(); loops(id);
    }).id = 'wb-add-opening';
    const net = element('details', content);
    element('summary', net, 'Control net · ' + shape.net.length + ' × ' + shape.net[0].length);
    shape.net.forEach((row, i) => row.forEach((pt, j) => {
      const box = element('details', net);
      element('summary', box, 'Control ' + i + ' × ' + j);
      ['X mm', 'Y mm', 'Z mm', 'Weight'].forEach((name, k) =>
        field(box, pt, String(k), root + '/net/' + i + '/' + j, name));
    }));
  }
  controls();
}
