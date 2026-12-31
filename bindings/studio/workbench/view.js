import { meshRenderer } from './mesh.js';
import { softwareRenderer } from './software.js';

// Orthographic viewport. Only Rust supplies committed vertices and contact results.
const distance2 = (a, b) => Math.hypot(a[0] - b[0], a[1] - b[1]);
const dot = (a, b) => a.reduce((s, x, i) => s + x * b[i], 0);
const sub = (a, b) => a.map((x, i) => x - b[i]);
const cross = ([a, b, c], [x, y, z]) => [b * z - c * y, c * x - a * z, a * y - b * x];
const len = (a) => Math.hypot(...a);
const visible = (scene) => scene.bodies.concat(scene.surfaces || []);
function faceNormal(face) {
  for (let i = 2; i < face.length; i++) {
    const normal = cross(sub(face[1], face[0]), sub(face[i], face[0]));
    const magnitude = len(normal);
    if (magnitude > 1e-10) return normal.map((x) => x / magnitude);
  }
}

export function viewport(canvas, overlay, axes = 'XYZ', { cull = true } = {}) {
  const pen = overlay.getContext('2d');
  let rasterize = softwareRenderer(pen);
  let gpu = null, lastDraw;
  function fallback(event) {
    event?.preventDefault();
    gpu?.destroy();
    gpu = null;
    canvas.style.visibility = 'hidden';
    overlay.dataset.renderer = 'software';
    if (lastDraw) draw(...lastDraw);
  }
  function initialize() {
    try {
      gpu = meshRenderer(canvas, faceNormal);
    } catch (error) {
      console.warn('Workbench using software rendering', error);
    }
    if (!gpu) return fallback();
    canvas.style.visibility = '';
    overlay.dataset.renderer = 'webgl2';
    if (lastDraw) draw(...lastDraw);
  }
  initialize();
  canvas.addEventListener('webglcontextlost', fallback);
  canvas.addEventListener('webglcontextrestored', initialize);

  let az,
    el,
    cx,
    cy,
    cz,
    scale,
    w,
    h,
    paths = [],
    parts = [],
    u,
    v,
    n;
  function iso(azimuth = 0.55, elevation = 0.62) {
    az = azimuth;
    el = elevation;
  }
  function top() {
    az = 0;
    el = Math.PI / 2;
  }
  function orbit(dx, dy) {
    az += dx * 0.009;
    el = Math.max(-1.57, Math.min(1.57, el + dy * 0.009));
  }
  function zoom(k) {
    scale = Math.min(1500, Math.max(0.0001, scale * k));
  }
  function size() {
    w = canvas.clientWidth;
    h = canvas.clientHeight;
    const d = Math.min(2, devicePixelRatio);
    for (const c of [canvas, overlay]) {
      if (c.width !== Math.round(w * d) || c.height !== Math.round(h * d)) {
        c.width = Math.round(w * d);
        c.height = Math.round(h * d);
      }
    }
    pen.setTransform(d, 0, 0, d, 0, 0);
  }
  function fit(scene, sketch = false) {
    size();
    let pts = sketch ? Object.values(scene.profiles).flat() : visible(scene).concat(scene.paths || []).flatMap((b) => b.bounds);
    if (!pts.length)
      pts = [
        [-65, -50, 0],
        [65, 50, 0],
      ];
    const bounds = [0, 1, 2].map((i) => [
      Math.min(...pts.map((p) => p[i])),
      Math.max(...pts.map((p) => p[i])),
    ]);
    [cx, cy, cz] = bounds.map(([a, b]) => (a + b) / 2);
    scale = (Math.min(w, h) * 0.86) / Math.max(1, Math.hypot(...bounds.map(([a, b]) => b - a)));
  }
  function project(p) {
    const q = sub(p, [cx, cy, cz]);
    return [w / 2 + scale * dot(q, u), h / 2 - scale * dot(q, v), dot(q, n)];
  }
  function projectFace(face, offset) {
    return offset ? face.map(p => project(p.map((x, i) => x + offset[i]))) : face.map(project);
  }
  function delta(x, y) {
    return [
      (u[0] * x + (u[1] * y) / Math.sin(el)) / scale,
      (u[1] * x - (u[0] * y) / Math.sin(el)) / scale,
    ];
  }
  function pan(dx, dy) {
    const d = u.map((s, i) => (dy * v[i] - dx * s) / scale);
    cx += d[0];
    cy += d[1];
    cz += d[2];
  }
  function point(x, y) {
    return [cx + (x - w / 2) / scale, cy + (h / 2 - y) / scale];
  }
  // Boolean display triangles can extend beyond the collision bounds. Cache
  // their local box by the same immutable mesh identity as the WebGL buffers.
  const booleanBounds = new WeakMap();
  function outside(part, center) {
    let bounds = part.bounds;
    let offset;
    if (part.boolean_result) {
      bounds = booleanBounds.get(part.mesh);
      if (!bounds) {
        const lo = [Infinity, Infinity, Infinity], hi = [-Infinity, -Infinity, -Infinity];
        for (const face of part.mesh) for (const p of face) {
          for (let k = 0; k < 3; k++) {
            lo[k] = Math.min(lo[k], p[k]);
            hi[k] = Math.max(hi[k], p[k]);
          }
        }
        bounds = [lo, hi];
        booleanBounds.set(part.mesh, bounds);
      }
      // Ordinary preview bounds already include delta. Local mesh bounds do not.
      offset = part.delta;
    }
    // Project the box center and its support radius on each screen axis.
    // Keep a CSS pixel for edge coverage and allow for Float32 shader rounding.
    const [lo, hi] = bounds;
    let x = 0, y = 0, rx = 0, ry = 0, magnitude = 0;
    for (let k = 0; k < 3; k++) {
      const half = (hi[k] - lo[k]) / 2;
      const d = lo[k] + half + (offset?.[k] ?? 0) - center[k];
      x += d * u[k];
      y += d * v[k];
      rx += half * Math.abs(u[k]);
      ry += half * Math.abs(v[k]);
      magnitude += Math.abs(d) + half;
    }
    const margin = 1 + 2e-6 * scale * magnitude;
    return (Math.abs(x) - rx) * scale > w / 2 + margin ||
           (Math.abs(y) - ry) * scale > h / 2 + margin;
  }
  // Orthographic projection reaches its extrema at box corners. Preview
  // bounds already include the translation. Boolean display remeshing can
  // extend beyond the canonical collision box, so always test those faces.
  function mayHit(part, x, y) {
    if (part.boolean_result) return true;
    const [lo, hi] = part.bounds;
    let left = Infinity, right = -Infinity, top = Infinity, bottom = -Infinity;
    for (const a of [lo[0], hi[0]]) {
      for (const b of [lo[1], hi[1]]) {
        for (const c of [lo[2], hi[2]]) {
          const [px, py] = project([a, b, c]);
          left = Math.min(left, px);
          right = Math.max(right, px);
          top = Math.min(top, py);
          bottom = Math.max(bottom, py);
        }
      }
    }
    // Allow for rounding at silhouettes. Exact triangles still decide hits.
    return x >= left - 0.5 && x <= right + 0.5 && y >= top - 0.5 && y <= bottom + 0.5;
  }
  // Project only on demand. Preserve double precision and the original
  // triangle order for coincident faces and shared edges.
  function* triangles(x, y) {
    for (const part of parts) {
      if (!mayHit(part, x, y)) continue;
      const { mesh, id, delta: offset } = part;
      for (const face of mesh) {
        if (!faceNormal(face)) continue;
        const pts = projectFace(face, offset);
        for (let j = 2; j < pts.length; j++) yield [pts[0], pts[j - 1], pts[j], id];
      }
    }
  }
  function pick(x, y) {
    for (const [a, b, id] of paths) {
      const dx = b[0] - a[0], dy = b[1] - a[1];
      const t = Math.min(1, Math.max(0, ((x - a[0]) * dx + (y - a[1]) * dy) / (dx * dx + dy * dy || 1)));
      if (Math.hypot(a[0] + t * dx - x, a[1] + t * dy - y) < 5) return id;
    }
    let best = -Infinity,
      id;
    for (const [a, b, c, k] of triangles(x, y)) {
      const den = (b[1] - c[1]) * (a[0] - c[0]) + (c[0] - b[0]) * (a[1] - c[1]);
      if (Math.abs(den) < 1e-8) continue;
      const r = ((b[1] - c[1]) * (x - c[0]) + (c[0] - b[0]) * (y - c[1])) / den;
      const s = ((c[1] - a[1]) * (x - c[0]) + (a[0] - c[0]) * (y - c[1])) / den;
      const z = r * a[2] + s * b[2] + (1 - r - s) * c[2];
      if (r >= 0 && s >= 0 && r + s <= 1 && z > best) {
        id = k;
        best = z;
      }
    }
    return id;
  }
  function line(pts, color, width = 1, closed = false) {
    pen.beginPath();
    for (const p of pts) {
      const [x, y] = project([p[0], p[1], p[2] || 0]);
      pen.lineTo(x, y);
    }
    if (closed) pen.closePath();
    pen.strokeStyle = color;
    pen.lineWidth = width;
    pen.stroke();
  }
  function pin(p, color = '#ffd49a') {
    const [x, y] = project([...p.slice(0, 2), 0]);
    pen.beginPath();
    pen.arc(x, y, 4, 0, 2 * Math.PI);
    pen.fillStyle = color;
    pen.fill();
  }
  function draw(scene, selected, sketch, draft, step, feature) {
    lastDraw = [scene, selected, sketch, draft, step, feature];
    size();
    pen.clearRect(0, 0, w, h);
    const bodies = visible(scene);
    parts = sketch ? [] : bodies;
    gpu?.retain(bodies);
    paths = [];
    u = [Math.cos(az), Math.sin(az), 0];
    v = [-u[1] * Math.sin(el), u[0] * Math.sin(el), Math.cos(el)];
    n = cross(u, v);
    if (sketch) {
      gpu?.clear();
      const grid = step * Math.max(1, Math.ceil(10 / (scale * step)));
      for (let i = Math.floor((cx - w / scale) / grid); i < (cx + w / scale) / grid; i++)
        line(
          [
            [i * grid, cy - h / scale],
            [i * grid, cy + h / scale],
          ],
          i ? '#223242' : '#367d70',
        );
      for (let i = Math.floor((cy - h / scale) / grid); i < (cy + h / scale) / grid; i++)
        line(
          [
            [cx - w / scale, i * grid],
            [cx + w / scale, i * grid],
          ],
          i ? '#223242' : '#90584d',
        );
      for (const [id, p] of Object.entries(scene.profiles)) {
        line(p, +id === selected ? '#66efd3' : '#7e9fba', 2, true);
      }
      const profile = scene.profiles[selected];
      if (profile && feature && !draft?.anchors.length) {
        const dimension = (a, b, value, offset = 0) => {
          const [x, y] = project(a),
            [xx, yy] = project(b),
            dx = xx - x,
            dy = yy - y;
          const length = Math.hypot(dx, dy);
          if (length < 1) return;
          const ux = -dy / length,
            uy = dx / length;
          const label = Number(value.toFixed(3)) + ' mm';
          pen.save();
          pen.font = '12px monospace';
          pen.strokeStyle = '#c2d9ef';
          pen.lineWidth = 1;
          const width = pen.measureText(label).width + 12;
          if (offset === 0 && length < width) return pen.restore();
          if (offset !== 0) {
            pen.beginPath();
            for (const [sx, sy] of [
              [x, y],
              [xx, yy],
            ]) {
              pen.moveTo(sx, sy);
              pen.lineTo(
                sx + ux * (offset + Math.sign(offset) * 5),
                sy + uy * (offset + Math.sign(offset) * 5),
              );
            }
            pen.moveTo(x + ux * offset, y + uy * offset);
            pen.lineTo(xx + ux * offset, yy + uy * offset);
            pen.stroke();
          }
          pen.translate((x + xx) / 2 + ux * offset, (y + yy) / 2 + uy * offset);
          const theta = Math.atan2(dy, dx);
          pen.rotate(Math.abs(theta) > Math.PI / 2 ? theta - Math.PI : theta);
          pen.fillStyle = '#0c1825';
          pen.fillRect(-width / 2, -10, width, 20);
          pen.textAlign = 'center';
          pen.fillStyle = '#daedff';
          pen.fillText(label, 0, 4);
          pen.restore();
        };
        if (feature.kind === 'rectangle') {
          dimension(profile[0], profile[1], distance2(profile[0], profile[1]), 22);
          dimension(profile[1], profile[2], distance2(profile[1], profile[2]), 22);
        } else if (feature.kind === 'circle') {
          const mid = [feature.x, feature.y, 0];
          pin(mid);
          dimension(mid, profile[0], distance2(mid, profile[0]), 17);
        } else if (feature.kind === 'path') {
          profile.forEach((a, i) => {
            const b = profile[(i + 1) % profile.length];
            dimension(a, b, distance2(a, b));
          });
        }
      }
      if (draft) {
        line(draft.points, '#ffb466', 2);
        for (const p of draft.anchors) pin(p);
        if (draft.cursor) pin(draft.cursor, '#63e0c3');
      }
      return;
    }
    const verts = gpu ? null : [];
    const center = [cx, cy, cz];
    const depth =
      Math.max(1, ...parts.flatMap((b) => b.bounds.map((p) => len(sub(p, [cx, cy, cz]))))) * 1.1;
    gpu?.begin(u, v, n, [(2 * scale) / w, (2 * scale) / h, -1 / depth]);
    parts.forEach(({ id, mesh, delta: offset, tint: displayTint }, i) => {
      // Retention, depth, picking and palette indices use the entire scene.
      if (cull && outside(parts[i], center)) return;
      const clash = scene.clashes.some(([a, b]) => a === id || b === id);
      const rgb = clash
        ? [1, 0.26, 0.21]
        : id === selected
          ? [0.35, 0.93, 0.82]
          : displayTint ?? [
              [0.63, 0.75, 0.89],
              [0.94, 0.56, 0.26],
              [0.84, 0.9, 0.96],
              [0.25, 0.65, 0.8],
            ][i % 4];
      if (gpu) return gpu.draw(mesh, offset ? sub(center, offset) : center, rgb, i >= scene.bodies.length);
      for (const face of mesh) {
        const N = faceNormal(face);
        if (!N) continue;
        // Darken the reverse side of thin sheets so the inside remains
        // distinguishable through openings even when both sides are lit.
        const reverse = i >= scene.bodies.length && dot(n, N) < 0;
        const light = 0.54 + 0.24 * N[2] + 0.36 * Math.max(0, dot(N, [-0.45, -0.6, 0.65]));
        const shine =
          0.25 * Math.pow(Math.max(0, dot(N, [-0.25, -0.53, 0.81])), 14) +
          0.08 * (1 - Math.abs(dot(n, N)));
        const tint = rgb.map((x) => reverse ? x * 0.34 : x * light + shine);
        const pts = projectFace(face, offset);
        for (let j = 2; j < pts.length; j++) {
          const tri = [pts[0], pts[j - 1], pts[j]];
          for (const [x, y, z] of tri) verts.push((2 * x) / w - 1, 1 - (2 * y) / h, -z / depth, ...tint);
        }
      }
    });
    if (!gpu) rasterize(verts);
    // Probes stay visible through the support surface.
    for (const { id, points } of scene.paths || []) {
      const color = id === selected ? '#ffd591' : '#ff973b';
      line(points, '#152030', 5);
      line(points, color, id === selected ? 3 : 2);
      const screen = points.map(project);
      for (let i = 1; i < screen.length; i++) paths.push([screen[i - 1], screen[i], id]);
    }
    // Axis tripod uses the same view basis as the part.
    for (let i = 0; i < 3; i++) {
      const x = 48,
        y = h - 55,
        dx = u[i] * 27,
        dy = -v[i] * 27;
      pen.beginPath();
      pen.moveTo(x, y);
      pen.lineTo(x + dx, y + dy);
      pen.lineWidth = 2;
      pen.strokeStyle = pen.fillStyle = ['#f19379', '#6ed6b3', '#88baf0'][i];
      pen.stroke();
      pen.font = '11px monospace';
      pen.fillText(axes[i], x + dx * 1.36 - 3, y + dy * 1.36 + 4);
    }
  }
  iso();
  return {
    draw,
    line,
    project,
    fit,
    top,
    iso,
    zoom,
    pan,
    orbit,
    pick,
    point,
    delta,
    get scale() {
      return scale;
    },
    get flat() {
      return Math.abs(Math.sin(el)) < 0.04;
    },
    destroy() {
      canvas.removeEventListener('webglcontextlost', fallback);
      canvas.removeEventListener('webglcontextrestored', initialize);
      lastDraw = null;
      gpu?.destroy();
      gpu = rasterize = null;
      paths = parts = [];
    },
  };
}
