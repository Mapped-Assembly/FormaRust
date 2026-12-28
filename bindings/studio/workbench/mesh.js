// Workbench edits return new mesh arrays from Rust. IDs survive edits, so
// only the immutable mesh itself can identify a reusable upload.
const vertex = `#version 300 es
layout(location=0) in vec3 position;
layout(location=1) in vec3 normal;
uniform vec3 offset, right, up, eye, color;
uniform vec3 scale;
uniform bool sheet;
flat out vec3 rgb;
void main() {
  vec3 p = position + offset;
  gl_Position = vec4(vec3(dot(p, right), dot(p, up), dot(p, eye)) * scale, 1.);
  float facing = dot(eye, normal);
  float light = .54 + .24 * normal.z + .36 * max(0., dot(normal, vec3(-.45, -.6, .65)));
  float shine = .25 * pow(max(0., dot(normal, vec3(-.25, -.53, .81))), 14.)
              + .08 * (1. - abs(facing));
  rgb = sheet && facing < 0. ? color * .34 : color * light + shine;
}`;
const fragment = `#version 300 es
precision highp float;
flat in vec3 rgb;
out vec4 pixel;
void main() { pixel = vec4(rgb, 1.); }`;

function program(gl) {
  const result = gl.createProgram();
  try {
    for (const [kind, code] of [[gl.VERTEX_SHADER, vertex], [gl.FRAGMENT_SHADER, fragment]]) {
      const shader = gl.createShader(kind);
      try {
        gl.shaderSource(shader, code);
        gl.compileShader(shader);
        if (!gl.getShaderParameter(shader, gl.COMPILE_STATUS)) throw Error(gl.getShaderInfoLog(shader));
        gl.attachShader(result, shader);
      } finally {
        gl.deleteShader(shader);
      }
    }
    gl.linkProgram(result);
    if (!gl.getProgramParameter(result, gl.LINK_STATUS)) throw Error(gl.getProgramInfoLog(result));
    return result;
  } catch (error) {
    gl.deleteProgram(result);
    throw error;
  }
}

export function meshRenderer(canvas, faceNormal) {
  const gl = canvas.getContext('webgl2', { alpha: true, antialias: true });
  if (!gl) return null;
  const prog = program(gl);
  gl.useProgram(prog);
  gl.enable(gl.DEPTH_TEST);
  const uniforms = {};
  for (const name of ['offset', 'right', 'up', 'eye', 'scale', 'color', 'sheet'])
    uniforms[name] = gl.getUniformLocation(prog, name);
  const buffers = new Map();

  function upload(mesh) {
    // Subtract a local origin in double precision before narrowing to float.
    const origin = mesh.find((face) => face.length >= 3)?.[0] || [0, 0, 0];
    let count = 0;
    for (const face of mesh) count += Math.max(0, face.length - 2);
    const data = new Float32Array(count * 18);
    let cursor = 0;
    function emit(p, normal) {
      for (let k = 0; k < 3; k++) data[cursor++] = p[k] - origin[k];
      data.set(normal, cursor);
      cursor += 3;
    }
    for (const face of mesh) {
      const normal = faceNormal(face);
      if (!normal) continue;
      for (let j = 2; j < face.length; j++) {
        emit(face[0], normal);
        emit(face[j - 1], normal);
        emit(face[j], normal);
      }
    }
    const buffer = gl.createBuffer();
    gl.bindBuffer(gl.ARRAY_BUFFER, buffer);
    gl.bufferData(gl.ARRAY_BUFFER, data.subarray(0, cursor), gl.STATIC_DRAW);
    const entry = { buffer, origin, vertices: cursor / 6 };
    buffers.set(mesh, entry);
    return entry;
  }

  function retain(parts) {
    const active = new Set(parts.map((part) => part.mesh));
    for (const [mesh, entry] of buffers) {
      if (!active.has(mesh)) {
        gl.deleteBuffer(entry.buffer);
        buffers.delete(mesh);
      }
    }
  }

  return {
    retain,
    clear() {
      gl.viewport(0, 0, canvas.width, canvas.height);
      gl.clear(gl.COLOR_BUFFER_BIT | gl.DEPTH_BUFFER_BIT);
    },
    begin(right, up, eye, scale) {
      this.clear();
      gl.uniform3fv(uniforms.right, right);
      gl.uniform3fv(uniforms.up, up);
      gl.uniform3fv(uniforms.eye, eye);
      gl.uniform3fv(uniforms.scale, scale);
    },
    draw(mesh, center, color, sheet) {
      const { buffer, origin, vertices } = buffers.get(mesh) || upload(mesh);
      gl.uniform3fv(uniforms.offset, origin.map((x, i) => x - center[i]));
      gl.uniform3fv(uniforms.color, color);
      gl.uniform1i(uniforms.sheet, sheet);
      gl.bindBuffer(gl.ARRAY_BUFFER, buffer);
      for (let i = 0; i < 2; i++) {
        gl.enableVertexAttribArray(i);
        gl.vertexAttribPointer(i, 3, gl.FLOAT, false, 24, 12 * i);
      }
      gl.drawArrays(gl.TRIANGLES, 0, vertices);
    },
    destroy() {
      retain([]);
      gl.deleteProgram(prog);
      if (!gl.isContextLost()) gl.getExtension('WEBGL_lose_context')?.loseContext();
    },
  };
}
