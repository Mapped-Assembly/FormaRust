// The solver emits world millimetres with +Y up. Workbench draws with +Z up.
// Keep the source point order and triangle indices for witness lookup.
import { viewport } from './workbench/view.js';

const cad = ([x, y, z]) => [x, -z, y];
const accents = ['#51e4d3', '#ffad62'];
const colors = [
  [0.18, 0.84, 0.77],
  [1, 0.52, 0.18],
];
const neutral = [0.61, 0.71, 0.84];

function bounds(points) {
  const lo = [Infinity, Infinity, Infinity],
    hi = lo.map(() => -Infinity);
  for (const point of points)
    for (let i = 0; i < 3; ++i) {
      lo[i] = Math.min(lo[i], point[i]);
      hi[i] = Math.max(hi[i], point[i]);
    }
  return [lo, hi];
}

export function inspectionView(root, onPick) {
  const $ = (id) => root.getElementById(id);
  const overlay = $('overlay');
  const pen = overlay.getContext('2d');
  const view = viewport($('mesh'), overlay, ['X', '−Z', 'Y']);
  let scene,
    pair,
    witness,
    selected,
    details = false,
    atEvidence = false;
  let drag, frame;
  function label(point, i, other) {
    const [x, y] = view.project(point);
    const [ox, oy] = view.project(other);
    const angle = Math.hypot(x - ox, y - oy) < 1 ? (i ? 0 : Math.PI) : Math.atan2(y - oy, x - ox);
    const dx = Math.cos(angle) * 42,
      dy = Math.sin(angle) * 42;
    const w = overlay.clientWidth,
      h = overlay.clientHeight;
    if (x < 0 || x > w || y < 0 || y > h) return;
    const end = [Math.max(16, Math.min(w - 16, x + dx)), Math.max(16, Math.min(h - 16, y + dy))];
    pen.strokeStyle = '#091a25';
    pen.lineWidth = 4;
    pen.beginPath();
    pen.moveTo(x, y);
    pen.lineTo(...end);
    pen.stroke();
    pen.strokeStyle = accents[i];
    pen.lineWidth = 1.8;
    pen.stroke();
    for (const [center, r] of [
      [[x, y], 4],
      [end, 12],
    ]) {
      pen.beginPath();
      pen.arc(...center, r, 0, Math.PI * 2);
      pen.fillStyle = accents[i];
      pen.fill();
      pen.strokeStyle = '#071525';
      pen.lineWidth = 1.5;
      pen.stroke();
    }
    pen.fillStyle = '#081726';
    pen.font = 'bold 13px Arial';
    pen.textAlign = 'center';
    pen.textBaseline = 'middle';
    pen.fillText('AB'[i], ...end);
  }
  function draw() {
    if (!scene || !overlay.clientWidth) return;
    view.draw(scene, null, false);
    $('renderer').textContent = overlay.dataset.renderer === 'software' ? 'Software' : 'WebGL 2';
    if (witness && atEvidence) {
      pen.save();
      const pts = [witness.point_a_mm, witness.point_b_mm].map(cad);
      for (const [i, side] of ['a', 'b'].entries()) {
        const body = scene.bodies.find((b) => b.id === pair[i]);
        const tri = body.features.find((f) => f.id === witness[side + '_feature'])?.triangles[
          witness[side + '_triangle']
        ];
        if (tri && (selected === body.id || details)) {
          pen.setLineDash([5, 3]);
          view.line(tri, accents[i], 2, true);
          pen.setLineDash([]);
        }
      }
      view.line(pts, '#081726', 5);
      view.line(pts, '#fff', 2);
      label(pts[0], 0, pts[1]);
      label(pts[1], 1, pts[0]);
      pen.restore();
    }
    const length = 90 / view.scale;
    const base = 10 ** Math.floor(Math.log10(length));
    const units = base * (length / base >= 5 ? 5 : length / base >= 2 ? 2 : 1);
    $('stage').dataset.close = String(details);
    $('scale-text').textContent = Number(units.toPrecision(3)) + ' mm';
    $('scale').style.width = units * view.scale + 'px';
  }
  function paint() {
    scene.bodies.forEach((b) => {
      const i = pair.indexOf(b.id);
      b.tint = selected && b.id !== selected ? [0.33, 0.42, 0.52] : colors[i] || neutral;
    });
    $('picked').textContent = selected || '';
    draw();
  }
  function select(id) {
    selected = selected === id ? null : id;
    onPick(selected);
    paint();
  }
  function fit() {
    if (!scene) return;
    details = false;
    view.iso();
    view.fit(scene);
    view.zoom(1.12);
    draw();
  }
  function focus() {
    if (!witness || !atEvidence) return;
    const points = [witness.point_a_mm, witness.point_b_mm].map(cad);
    const d = points[1].map((x, i) => x - points[0][i]);
    const length = Math.hypot(...d);
    const center = d.map((x, i) => points[0][i] + x / 2);
    const half = Math.max(1.5, length * 1.5);
    const box = center.map((x) => x - half),
      end = center.map((x) => x + half);
    // Orient the gap across the screen, even for a separation along world Y.
    view.iso(Math.atan2(d[1], d[0]), Math.abs(d[2]) > length * 0.85 ? 0.15 : 0.48);
    view.fit({ bodies: [{ bounds: [box, end] }] });
    details = true;
    draw();
  }
  overlay.onpointerdown = (e) => {
    if (!scene) return;
    overlay.setPointerCapture(e.pointerId);
    drag = { x: e.clientX, y: e.clientY, pan: e.shiftKey || e.button === 2, travel: 0 };
  };
  overlay.onpointermove = (e) => {
    if (!drag) return;
    const dx = e.clientX - drag.x,
      dy = e.clientY - drag.y;
    drag.travel += Math.hypot(dx, dy);
    drag.x = e.clientX;
    drag.y = e.clientY;
    if (drag.pan) view.pan(dx, dy);
    else view.orbit(dx, dy);
    draw();
  };
  overlay.onpointerup = (e) => {
    if (drag?.travel < 4) select(view.pick(e.offsetX, e.offsetY));
    drag = null;
  };
  overlay.onlostpointercapture = () => {
    drag = null;
  };
  overlay.oncontextmenu = (e) => e.preventDefault();
  overlay.onwheel = (e) => {
    e.preventDefault();
    view.zoom(Math.exp(-Math.sign(e.deltaY) * 0.16));
    draw();
  };
  const resize = new ResizeObserver(() => {
    if (scene) details ? focus() : fit();
  });
  resize.observe(overlay);
  // Workbench switches renderers on context loss. Redraw the inspection layer too.
  $('mesh').addEventListener('webglcontextlost', () => {
    frame = requestAnimationFrame(draw);
  });
  $('fit').onclick = fit;
  $('zoom-in').onclick = () => {
    view.zoom(1.35);
    draw();
  };
  $('zoom-out').onclick = () => {
    view.zoom(1 / 1.35);
    draw();
  };
  return {
    show(surfaces, ids, proof, atSample, reset) {
      pair = ids;
      witness = proof;
      atEvidence = atSample;
      scene = {
        clashes: [],
        bodies: surfaces.map(({ id, features }) => {
          const transformed = features.map((f) => ({
            id: f.id,
            triangles: f.triangles.map((t) => t.map(cad)),
          }));
          const mesh = transformed.flatMap((f) => f.triangles);
          return { id, features: transformed, mesh, bounds: bounds(mesh.flat()) };
        }),
      };
      if (reset) {
        selected = null;
        onPick(null);
        fit();
      }
      paint();
    },
    select,
    focus,
    destroy() {
      resize.disconnect();
      cancelAnimationFrame(frame);
      view.destroy();
    },
  };
}
