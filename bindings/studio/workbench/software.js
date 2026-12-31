// Consume the same clip-space position and flat RGB triples as the GPU.
// Reuse both buffers during orbit. putImageData uses physical pixels,
// independent of the overlay's CSS-to-device transform.
export function softwareRenderer(pen) {
  let frame, depth;
  return (vertices) => {
    const { width, height } = pen.canvas;
    if (!width || !height || !vertices.length) return;
    if (frame?.width !== width || frame.height !== height) {
      frame = pen.createImageData(width, height);
      depth = new Float32Array(width * height);
    }
    const pixels = frame.data;
    pixels.fill(0);
    depth.fill(1);
    for (let i = 0; i < vertices.length; i += 18) {
      const x = ((1 + vertices[i]) * width) / 2;
      const y = ((1 - vertices[i + 1]) * height) / 2;
      const u = ((1 + vertices[i + 6]) * width) / 2;
      const v = ((1 - vertices[i + 7]) * height) / 2;
      const q = ((1 + vertices[i + 12]) * width) / 2;
      const r = ((1 - vertices[i + 13]) * height) / 2;
      const left = Math.max(0, Math.ceil(Math.min(x, u, q) - 0.5));
      const right = Math.min(width - 1, Math.floor(Math.max(x, u, q) - 0.5));
      const top = Math.max(0, Math.ceil(Math.min(y, v, r) - 0.5));
      const bottom = Math.min(height - 1, Math.floor(Math.max(y, v, r) - 0.5));
      if (left > right || top > bottom) continue;
      const det = (u - x) * (r - y) - (q - x) * (v - y);
      if (Math.abs(det) < 1e-12) continue;

      // Step barycentric coordinates between adjacent pixel centres.
      const ax = (r - y) / det, ay = (x - q) / det;
      const bx = (y - v) / det, by = (u - x) / det;
      const z = vertices[i + 2], dz1 = vertices[i + 8] - z, dz2 = vertices[i + 14] - z;
      for (let row = top; row <= bottom; row++) {
        let a = ax * (left + 0.5 - x) + ay * (row + 0.5 - y);
        let b = bx * (left + 0.5 - x) + by * (row + 0.5 - y);
        for (let col = left, k = row * width + left; col <= right; col++, k++, a += ax, b += bx) {
          if (a < -1e-8 || b < -1e-8 || a + b > 1.00000001) continue;
          const d = z + a * dz1 + b * dz2;
          if (d < -1 || d >= depth[k]) continue;
          depth[k] = d;
          pixels[4 * k] = 255 * vertices[i + 3];
          pixels[4 * k + 1] = 255 * vertices[i + 4];
          pixels[4 * k + 2] = 255 * vertices[i + 5];
          pixels[4 * k + 3] = 255;
        }
      }
    }
    pen.putImageData(frame, 0, 0);
  };
}

// A canvas that acquired WebGL cannot switch to 2D. During loss place a
// temporary surface over it, keeping input and layout on the original.
export function softwareSurface(canvas, overlay, background) {
  const surface = overlay ? document.createElement('canvas') : canvas;
  const pen = surface.getContext('2d');
  if (!pen) throw Error('Neither WebGL nor Canvas 2D is available.');
  surface.style.background = background;
  if (overlay) {
    surface.style.pointerEvents = 'none';
    surface.setAttribute('aria-hidden', 'true');
    canvas.after(surface);
  }
  const rasterize = softwareRenderer(pen);
  const vertices = [];
  function emit(points, color) {
    for (const [x,y,z,w] of points) vertices.push(x/w, y/w, z/w, ...color);
  }
  return {
    // Clip against the perspective near plane before dividing by w.
    triangle(a, b, c, color) {
      const points = [a,b,c];
      if (points.every(p => p[2] >= -p[3])) return emit(points, color);
      const clipped = [];
      let prev = c;
      for (const p of points) {
        const d = p[2]+p[3], last = prev[2]+prev[3];
        if ((d >= 0) !== (last >= 0)) {
          clipped.push(p.map((v,i) => v + (prev[i]-v)*d/(d-last)));
        }
        if (d >= 0) clipped.push(p);
        prev = p;
      }
      for (let i=2; i<clipped.length; i++) emit([clipped[0],clipped[i-1],clipped[i]], color);
    },
    flush() {
      if (surface.width !== canvas.width) surface.width = canvas.width;
      if (surface.height !== canvas.height) surface.height = canvas.height;
      if (vertices.length) rasterize(vertices);
      else pen.clearRect(0, 0, surface.width, surface.height);
      vertices.length = 0;
    },
    dispose() {
      if (overlay) surface.remove();
      else surface.style.background = '';
    },
  };
}
