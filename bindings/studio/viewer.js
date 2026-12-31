import { softwareSurface } from './workbench/software.js';
// Studio orthographic CAD viewer. Render only runtime material cells and a reference grid.
export function makeViewer(canvas, datum, sections = null, part = false) {
  const gl = canvas.getContext('webgl2', {
    alpha: false,
    antialias: true,
    preserveDrawingBuffer: false,
  });
  let cpu, disposed = false, geometry;
  const vertex = `#version 300 es
 layout(location=0) in vec3 corner;
 layout(location=1) in vec3 normal;
 layout(location=2) in vec3 centre;
 layout(location=3) in vec3 halfsize;
 layout(location=4) in vec4 paint;
 layout(location=5) in mat3 rotation;
 uniform mat4 view,light;
 out vec4 col;
 out vec3 pos,N,L;
 void main(){
  pos=centre+rotation*(halfsize*corner);
  N=rotation*normal;col=paint;L=(light*vec4(pos,1)).xyz*.5+.5;
  gl_Position=view*vec4(pos,1);
 }`;
  const frag = `#version 300 es
 precision highp float;
 precision highp sampler2DShadow;
 uniform sampler2DShadow shadow;
 in vec3 pos,N,L;
 in vec4 col;
 uniform vec3 eye,sun;
 out vec4 color;
 void main(){
   vec3 n=normalize(N);float incidence=max(0.,dot(sun,n));
   float shade=1.;
   if(incidence>.01 && max(abs(L.x-.5),abs(L.y-.5))<.495){
    float d=L.z-.00017-.00022*(1.-incidence);
    shade=0.;
    for(int i=-1;i<=1;i++)for(int j=-1;j<=1;j++)
     shade+=texture(shadow,vec3(L.xy+vec2(i,j)*.00069,d))/9.;
   }
   vec3 diffuse=col.rgb;float hemi=clamp(n.z*.5+.5,0.,1.);
   vec3 light=mix(vec3(.31,.35,.43),vec3(.63,.71,.79),hemi)+vec3(.58,.54,.49)*incidence*shade;
   float spec=pow(max(0.,dot(normalize(eye+sun),n)),32.)*.24*shade;
   float edge=pow(1.-abs(dot(eye,n)),4.)*.11;
   float rim=pow(max(dot(normalize(vec3(.4,.8,.5)),n),0.),3.)*.145;
   vec3 rgb=diffuse*light+vec3(.77,.88,.99)*(edge+rim+spec);
   // Broad studio reflections on turned metal, evaluated in world space.
   if(col.a < -.5 && col.a > -1.5){
    vec3 ray=reflect(-eye,n);
    float strip=pow(max(0.,dot(normalize(vec3(-.68,-.64,.36)),ray)),19.);
    float softbox=pow(max(0.,dot(normalize(vec3(.65,.32,.65)),ray)),12.);
    float horizon=smoothstep(.05,.13,ray.z)-smoothstep(.27,.42,ray.z);
    rgb=rgb*(.82+.14*hemi)+(.3+.7*shade)*(.22*strip+.25*softbox+.075*horizon);
   }
   if(col.a>1.5)rgb=diffuse*1.08;
   if(col.a< -1.5){
    vec2 q=pos.xy/100.;
    vec2 g=abs(fract(q-.5)-.5)/fwidth(q);
    float line=1.-min(min(g.x,g.y),1.);
    float ao=smoothstep(0.,230.,length(max(abs(pos.xy)-vec2(505.,220.),vec2(0.))));
    rgb=mix(vec3(.043,.057,.074),vec3(.12,.15,.19),ao)*(.59+.41*shade);
    rgb+=vec3(.045,.057,.061)*line;
    rgb*=1.-.36*smoothstep(400.,1350.,length(pos.xy));
   }
   color=vec4(rgb,1);
 }`;
  function program(fs) {
    const prog = gl.createProgram();
    for (const [t, code] of [
      [gl.VERTEX_SHADER, vertex],
      [gl.FRAGMENT_SHADER, fs],
    ]) {
      let sh = gl.createShader(t);
      gl.shaderSource(sh, code);
      gl.compileShader(sh);
      if (!gl.getShaderParameter(sh, gl.COMPILE_STATUS)) throw Error(gl.getShaderInfoLog(sh));
      gl.attachShader(prog, sh);
      gl.deleteShader(sh);
    }
    gl.linkProgram(prog);
    if (!gl.getProgramParameter(prog, gl.LINK_STATUS)) throw Error(gl.getProgramInfoLog(prog));
    return prog;
  }
  const mesh = [], quad = [0, 1, 2, 0, 2, 3];
  let main, shadow, inst, vertexData, depth, fb;
  const size = 1536;
  const vec = (k, s) => [0, 1, 2].map((i) => (k === i ? s : 0));
  for (let k = 0; k < 3; k++)
    for (const sign of [-1, 1]) {
      const points = [
        [1, 1],
        [-1, 1],
        [-1, -1],
        [1, -1],
      ].map(([a, b]) => {
        let p = vec(k, sign);
        p[(k + 1) % 3] = a;
        p[(k + 2) % 3] = b;
        return p;
      });
      for (const i of quad) mesh.push(...points[i], ...vec(k, sign));
    }
  function initialize() {
    main = program(frag);
    shadow = program('#version 300 es\nprecision highp float; void main(){}');
    inst = gl.createBuffer();
    vertexData = gl.createBuffer();
    gl.bindBuffer(gl.ARRAY_BUFFER, vertexData);
    for (let i = 0; i < 2; i++) {
      gl.enableVertexAttribArray(i);
      gl.vertexAttribPointer(i, 3, gl.FLOAT, false, 24, i * 12);
    }
    gl.bindBuffer(gl.ARRAY_BUFFER, inst);
    [0, 3, 6, 10, 13, 16].forEach((offset, i) => {
      gl.enableVertexAttribArray(i + 2);
      gl.vertexAttribPointer(i + 2, i === 2 ? 4 : 3, gl.FLOAT, false, 76, offset * 4);
      gl.vertexAttribDivisor(i + 2, 1);
    });
    depth = gl.createTexture();
    fb = gl.createFramebuffer();
    gl.bindTexture(gl.TEXTURE_2D, depth);
    gl.texStorage2D(gl.TEXTURE_2D, 1, gl.DEPTH_COMPONENT24, size, size);
    for (const [key, v] of [
      [gl.TEXTURE_MIN_FILTER, gl.LINEAR],
      [gl.TEXTURE_MAG_FILTER, gl.LINEAR],
      [gl.TEXTURE_COMPARE_MODE, gl.COMPARE_REF_TO_TEXTURE],
      [gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE],
      [gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE],
    ])
      gl.texParameteri(gl.TEXTURE_2D, key, v);
    gl.bindFramebuffer(gl.FRAMEBUFFER, fb);
    gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.DEPTH_ATTACHMENT, gl.TEXTURE_2D, depth, 0);
    gl.drawBuffers([gl.NONE]);
    gl.readBuffer(gl.NONE);
    gl.enable(gl.DEPTH_TEST);
    gl.depthFunc(gl.LEQUAL);
    canvas.dataset.renderer = 'webgl2';
  }
  function uploadModel() {
    gl.bindBuffer(gl.ARRAY_BUFFER, vertexData);
    gl.bufferData(gl.ARRAY_BUFFER, geometry, gl.STATIC_DRAW);
    gl.bindBuffer(gl.ARRAY_BUFFER, inst);
    gl.bufferData(gl.ARRAY_BUFFER, instances.byteLength, gl.DYNAMIC_DRAW);
    uploaded.fill(NaN);
  }
  function fallback(event) {
    event?.preventDefault();
    cpu ??= softwareSurface(canvas, !!gl, '#12171f');
    canvas.dataset.renderer = 'software';
    dirty = true;
    draw();
  }
  function restore() {
    initialize();
    if (geometry) uploadModel();
    cpu?.dispose();
    cpu = null;
    dirty = instanceDirty = shadowDirty = true;
    draw();
  }
  const mul = (m, p) =>
    [0, 1, 2].map((i) => m[3 * i] * p[0] + m[3 * i + 1] * p[1] + m[3 * i + 2] * p[2]);
  const plus = (a, b) => a.map((x, i) => x + b[i]),
    dot = (a, b) => a.reduce((s, v, i) => s + v * b[i], 0);
  let model,
    frame,
    dirty = true,
    az = 0.48,
    el = sections ? 0.39 : part ? 0.48 : 0.58,
    zoom = 1,
    pan = [0, 0],
    focusZ = 0,
    surfaceZ = 0,
    diameter = 0,
    factor,
    selected = new Set(),
    split = false;
  // Compute inspection offsets from the accepted fits. These offsets only
  // affect WebGL instances. MuJoCo poses and exported files stay assembled.
  const lift = new Map();
  let gap = 0, lastTop = 0, totalLift = 0;
  if (sections) {
    gap = Math.max(...sections.map(s => s.profile.diameter_mm)) * 0.09;
    let index = 0;
    for (const section of sections) {
      const bottom = section.origins_mm[0][2];
      totalLift = index ? lastTop + gap - bottom : 0;
      for (const _ of section.origins_mm) lift.set('part_' + index++, totalLift);
      lastTop = bottom + totalLift + section.component.dimensions_mm[2];
    }
  }
  // MuJoCo recentres meshes in their principal frame. Bake the geom transform
  // once, then move the triangles only with the simulated body pose.
  const ranges = new Map(), boxes = [0,mesh.length/6];
  let instances, uploaded, stats, batches, detail, instanceDirty, shadowDirty;
  // Compare the actual Float32 rows. Coalesce adjacent changes and keep
  // color-only updates out of the light-space depth pass.
  function uploadChanges() {
    if (cpu) return;
    let start = -1;
    for (let i = 0; i <= instances.length; i += 19) {
      let changed = false;
      for (let j = 0; i < instances.length && j < 19; j++) {
        if (instances[i+j] === uploaded[i+j]) continue;
        changed = true;
        if (j < 6 || j >= 10) shadowDirty = true;
      }
      if (changed && start < 0) start = i;
      if (!changed && start >= 0) {
        const rows = instances.subarray(start, i);
        gl.bufferSubData(gl.ARRAY_BUFFER, start * 4, rows);
        uploaded.set(rows, start);
        start = -1;
      }
    }
  }
  // Only collapse complete 96-sector surfaces of revolution. Keep all axial
  // stations and radii, including bores, fins and chamfers. Irregular cuts and
  // incomplete rings stay on the original mesh at all scales.
  function latheLevels(points, indices, vertices) {
    const n = 96;
    if (!points.length || points.length % n || indices.length !== points.length * 6) return [];
    const rings = new Map(), ringOf = [], sector = [];
    let radius = 0;
    for (const [i, [x,y,z]] of points.entries()) {
      const r = Math.hypot(x,y), a = Math.atan2(y,x) * n / (2*Math.PI);
      if (r < 0.001 || Math.abs(a-Math.round(a)) > 1e-4) return [];
      radius = Math.max(radius, r);
      const key = r.toFixed(4) + '/' + z.toFixed(4);
      if (!rings.has(key)) rings.set(key,new Map());
      const ring = rings.get(key), k = (Math.round(a)+n)%n;
      if (ring.has(k)) return [];
      ring.set(k,i);
      ringOf.push(ring);
      sector.push(k);
    }
    if (rings.size*n !== points.length) return [];
    for (let i=0;i<indices.length;i+=3) {
      const [a,b,c] = indices.slice(i,i+3);
      const cols = new Set([sector[a],sector[b],sector[c]]);
      const [u,v] = cols;
      const d = Math.abs(u-v);
      if (cols.size!==2 || (d!==1 && d!==n-1) ||
          new Set([ringOf[a],ringOf[b],ringOf[c]]).size!==2) return [];
    }
    const levels = [];
    for (const count of [12,24,48]) {
      const stride = n/count;
      const ids = sector.map((k,i)=>ringOf[i].get(k-k%stride));
      const reduced = [];
      for (let i=0;i<indices.length;i+=3) {
        const a=ids[indices[i]], b=ids[indices[i+1]], c=ids[indices[i+2]];
        if (a!==b && a!==c && b!==c) reduced.push(a,b,c);
      }
      if (reduced.length*stride !== indices.length) return [];
      levels.push({error:radius*(1-Math.cos(Math.PI/count)), range:surface(points,reduced,vertices,count===12 ? 0.84 : 0.95)});
    }
    return levels;
  }

  function localRotation([w, x, y, z]) {
    return [
      1-2*(y*y+z*z), 2*(x*y-w*z), 2*(x*z+w*y),
      2*(x*y+w*z), 1-2*(x*x+z*z), 2*(y*z-w*x),
      2*(x*z-w*y), 2*(y*z+w*x), 1-2*(x*x+y*y),
    ];
  }
  // Box vertices stay in the unit cube. Bake the geom pose into the
  // instance instead of the vertices, using the same order as the mesh path.
  function boxPose(body, g) {
    const local = localRotation(g.quaternion);
    const R = body.rotation;
    return {
      center: plus(body.position_mm, mul(body.rotation, g.position_mm)),
      rotation: [0, 3, 6].flatMap(i => [0, 1, 2].map(j =>
        R[i] * local[j] + R[i+1] * local[j+3] + R[i+2] * local[j+6])),
    };
  }
  // MuJoCo cylinders are Z-aligned and store radius and half-height.
  // Match the live viewer's 48 sectors, then use the normal mesh pose path.
  function cylinder([radius, halfHeight]) {
    const positions = [0,0,-halfHeight, 0,0,halfHeight], indices = [];
    for (let i=0; i<48; i++) {
      const angle = i * Math.PI / 24;
      const x = radius*Math.cos(angle), y = radius*Math.sin(angle);
      positions.push(x,y,-halfHeight, x,y,halfHeight);
      const a = 2+2*i, b = 2+2*((i+1)%48);
      indices.push(0,b,a, 1,a+1,b+1, a,b,b+1, a,b+1,a+1);
    }
    return {positions, indices};
  }
  function appendProfile(g, data, vertices) {
    const rot = localRotation(g.quaternion);
    const points = [];
    for (let i=0; i<data.positions.length; i+=3) {
      points.push(plus(g.position_mm, mul(rot, data.positions.slice(i,i+3))));
    }
    const full = surface(points,data.indices,vertices);
    const levels = latheLevels(points,data.indices,vertices);
    return {points,full,levels};
  }
  function surface(points,indices,vertices,crease=0.95) {
    const normals = points.map(() => []);
    const triangles = [];
    const subtract = (a,b) => a.map((v,i) => v-b[i]);
    const unit = (a) => {
      const length = Math.hypot(...a);
      return a.map(v=>v/length);
    };
    for (let i=0; i<indices.length; i+=3) {
      const ids = indices.slice(i,i+3);
      const [a,b,c] = ids.map(j=>points[j]);
      const u = subtract(b,a), v = subtract(c,a);
      const cross = [u[1]*v[2]-u[2]*v[1], u[2]*v[0]-u[0]*v[2], u[0]*v[1]-u[1]*v[0]];
      if (Math.hypot(...cross)<1e-9) continue;
      const n = unit(cross);
      triangles.push([ids,n]);
      for (const id of ids) normals[id].push(n);
    }
    const start = vertices.length/6;
    for (const [ids,n] of triangles) {
      for (const id of ids) {
        // Preserve sharp cap edges and smooth only the cylindrical walls.
        const normal = unit(normals[id].filter(v => dot(v,n)>crease).reduce(plus));
        vertices.push(...points[id],...normal);
      }
    }
    return [start,vertices.length/6-start];
  }
  function build(m, home) {
    ranges.clear();
    const vertices = mesh.slice();
    const profiles = new Map();
    // Use Studio's floor primitive for a fixed horizontal MuJoCo plane.
    // Its visual extent must not set the camera scale for small workpieces.
    const planes = m.geoms.filter(g => g.type === 0);
    if (planes.length === 1 && planes[0].body === 0 && Math.abs(planes[0].quaternion[0]) === 1) {
      m = {...m, geoms:m.geoms.filter(g => g.type !== 0)};
      if (!m.geoms.length) throw Error('No workcell geometry');
    }
    model = m;
    frame = home;
    dirty = true;
    selected.clear();
    let radius = 1,
      lo = Infinity,
      hi = -Infinity;
    function include([x, y, z]) {
      radius = Math.max(radius, Math.hypot(x, y));
      lo = Math.min(lo, z);
      hi = Math.max(hi, z);
    }
    for (const g of m.geoms) {
      if (g.type === 7 || g.type === 5) {
        const body = home.bodies.find(b => b.index === g.body);
        // Repeated parts can share local normals and a vertex range. The body
        // pose is applied per instance, but the mesh offset is baked in.
        const key = JSON.stringify([g.type, g.type === 5 ? g.size_mm : g.mesh_id, g.position_mm, g.quaternion]);
        if (!profiles.has(key)) {
          const data = g.type === 5 ? cylinder(g.size_mm) : m.meshes[g.mesh_id];
          profiles.set(key, appendProfile(g, data, vertices));
        }
        const {points} = profiles.get(key);
        ranges.set(g, profiles.get(key));
        for (const v of points) include(plus(body.position_mm, mul(body.rotation, v)));
        continue;
      }
      if (g.type !== 6) throw Error('Unsupported Studio geometry');
      const body = home.bodies.find(b => b.index === g.body);
      const {center, rotation} = boxPose(body, g);
      const [hx, hy, hz] = g.size_mm;
      for (const x of [-hx, hx])
        for (const y of [-hy, hy])
          for (const z of [-hz, hz])
            include(plus(center, mul(rotation, [x, y, z])));
    }
    geometry = new Float32Array(vertices);
    instances = new Float32Array((1+m.geoms.length)*19);
    instances.set([0,0,-2,12000,12000,2,0.1,0.1,0.1,-2,1,0,0,0,1,0,0,0,1]);

    factor = 960 / Math.max(2 * radius, hi - lo);
    diameter = 2 * radius * factor;
    surfaceZ = hi * factor;
    focusZ = ((lo + hi) * factor) / 2;
    floor = planes.length ? planes[0].position_mm[2] * factor : lo * factor - 2;
    instances[2] = floor - 2;
    uploaded = new Float32Array(instances.length);
    if (!cpu) uploadModel();
    detail = new Map();
    instanceDirty = shadowDirty = true;
  }
  let floor = 0;
  function camera(a, e, focus, w, h) {
    const A = Math.cos(a),
      B = Math.sin(a),
      C = Math.cos(e),
      D = Math.sin(e),
      eye = [B * C, -A * C, D];
    const axes = [[A, B, 0], [-B * D, A * D, C], eye],
      scales = [2 / w, 2 / h, -1 / 4000];
    const rows = axes.map((v, k) => [...v, -dot(v, focus)].map((t) => t * scales[k]));
    return {
      eye,
      matrix: new Float32Array(
        [0, 1, 2, 3].flatMap((i) => [rows[0][i], rows[1][i], rows[2][i], i === 3 ? 1 : 0]),
      ),
    };
  }
  let lamp = camera(-0.64, 1.07, [0, 0, 100], 1940, 1940);
  function draw(width = canvas.clientWidth, viewHeight = canvas.clientHeight) {
    if (disposed || !frame || !dirty || !model || !width || !viewHeight) return;
    dirty = false;
    const ratio = Math.min(devicePixelRatio, 1.75, 1700 / width);
    const W = Math.max(1, Math.round(width * ratio)),
      H = Math.max(1, Math.round(viewHeight * ratio));
    if (canvas.width !== W || canvas.height !== H) {
      canvas.width = W;
      canvas.height = H;
    }
    const liftZ = split ? totalLift * factor : 0;
    let focus = [0, 0, focusZ + liftZ / 2];
    // A tall assembly can project both its height and its footprint onto screen Y.
    const inspection = sections || part;
    const vertical = inspection ? surfaceZ - floor + liftZ : 2 * (surfaceZ - focusZ);
    const horizontal = inspection ? 960 : diameter;
    const height = Math.max(inspection ? 1130 : 1080,
      vertical * Math.cos(el) + horizontal * Math.sin(el) + 108);
    const span = Math.max(1280, (height * W) / H) / zoom;
    // A camera change can still change the profile used by both passes.
    const pixelsPerMm = factor*W/span;
    for (const [g, profile] of ranges) {
      const level = !selected.has(g.body) && profile.levels.find(l => l.error*pixelsPerMm <= 0.75);
      const range = level ? level.range : profile.full;
      if (detail.get(g) !== range) {
        detail.set(g, range);
        instanceDirty = shadowDirty = true;
      }
    }
    if (!cpu) gl.bindBuffer(gl.ARRAY_BUFFER, inst);
    if (instanceDirty) packInstances();
    stats.passes = shadowDirty ? 2 : 1;
    const worldPerPx = span / width;
    const A = Math.cos(az),
      B = Math.sin(az),
      C = Math.cos(el),
      D = Math.sin(el);
    focus = plus(
      focus,
      [-A * pan[0] - B * D * pan[1], -B * pan[0] + A * D * pan[1], C * pan[1]].map(
        (v) => v * worldPerPx,
      ),
    );
    const cam = camera(az, el, focus, span, (span * H) / W);
    // Project the fixed inspection axis at the uppermost CAD surface.
    if (datum) {
      const m = cam.matrix;
      datum.hidden = split;
      const offset = sections ? sections[3].features[0].offset_mm[0] * factor : 0;
      datum.style.left = (50 * (1 + m[0] * offset + m[8] * surfaceZ + m[12])) + '%';
      datum.style.top = (50 * (1 - m[1] * offset - m[9] * surfaceZ - m[13])) + '%';
    }
    if (cpu) {
      stats.passes = 1;
      return softwareDraw(cam.matrix);
    }
    for (const program of shadowDirty ? [shadow, main] : [main]) {
      const sh = program === shadow;
      gl.bindFramebuffer(gl.FRAMEBUFFER, sh ? fb : null);
      gl.viewport(0, 0, sh ? size : W, sh ? size : H);
      gl.clearColor(0.07, 0.09, 0.12, 1);
      gl.clear(gl.DEPTH_BUFFER_BIT | gl.COLOR_BUFFER_BIT);
      gl.useProgram(program);
      gl.uniformMatrix4fv(
        gl.getUniformLocation(program, 'view'),
        false,
        sh ? lamp.matrix : cam.matrix,
      );
      if (!sh) {
        gl.uniformMatrix4fv(gl.getUniformLocation(program, 'light'), false, lamp.matrix);
        gl.uniform3fv(gl.getUniformLocation(program, 'eye'), cam.eye);
        gl.uniform3fv(gl.getUniformLocation(program, 'sun'), lamp.eye);
      }
      let base = 0;
      for (const [first, count, instances] of batches) {
        [0, 3, 6, 10, 13, 16].forEach((offset,i) =>
          gl.vertexAttribPointer(i+2, i===2 ? 4 : 3, gl.FLOAT, false, 76, base + offset*4));
        gl.drawArraysInstanced(gl.TRIANGLES, first, count, instances);
        base += instances*76;
      }
    }
    shadowDirty = false;
  }
  function packInstances() {
    const groups = new Map([[boxes,[]]]);
    let simplified = 0, triangles = 0, fullTriangles = 0;

    for (const g of model.geoms) {
      let range = boxes;
      if (ranges.has(g)) {
        const profile = ranges.get(g);
        range = detail.get(g);
        if (range !== profile.full) simplified++;
        fullTriangles += profile.full[1]/3;
      } else fullTriangles += boxes[1]/3;
      if (!groups.has(range)) groups.set(range,[]);
      groups.get(range).push(g);
      triangles += range[1]/3;
    }
    batches = [];
    const index = Object.fromEntries(frame.bodies.map(b => [b.index, b]));
    let offset = 0;
    for (const [[first,count],group] of groups) {
      const floorInstance = first===0 ? 1 : 0;
      batches.push([first,count,group.length+floorInstance]);
      for (const g of group) {
        const curved = ranges.has(g);
        const b = index[g.body];
        const pose = curved ? {center: b.position_mm, rotation: b.rotation} : boxPose(b, g);
        const R = pose.rotation;
        const center = pose.center.map(v => v * factor);
        if (split) center[2] += factor * lift.get(model.bodies.find(body => body.index === g.body).name);
        const color = selected.has(g.body) ? [1,0.5,0.19] : g.color;
        offset += 19;
        instances.set([...center,...(curved ? [factor,factor,factor] : g.size_mm.map(v => v * factor)),
          color[0],color[1],color[2],-1,R[0],R[3],R[6],R[1],R[4],R[7],R[2],R[5],R[8]],offset);
      }
    }
    stats = {instances:model.geoms.length, simplified, triangles, fullTriangles,
      drawsPerPass:batches.length};
    uploadChanges();
    instanceDirty = false;
  }
  // Consume the exact GPU batches, including mesh LOD, local rotations,
  // selection colors and exploded offsets. Flat shading omits shadow maps.
  function softwareDraw(m) {
    let row = 0;
    for (const [first,count,n] of batches) {
      for (let i=0; i<n; i++, row+=19) {
        const r = instances.subarray(row, row+19);
        const rotate = (x,y,z) => [0,1,2].map(k => x*r[10+k]+y*r[13+k]+z*r[16+k]);
        function project(j) {
          const v = rotate(geometry[j]*r[3], geometry[j+1]*r[4], geometry[j+2]*r[5]);
          const [x,y,z] = v.map((value,k) => value+r[k]);
          return [0,1,2,3].map(k => m[k]*x+m[k+4]*y+m[k+8]*z+m[k+12]);
        }
        for (let j=first*6; j<(first+count)*6; j+=18) {
          const normal = rotate(geometry[j+3],geometry[j+4],geometry[j+5]);
          const light = .65+.45*Math.max(0,dot(normal,lamp.eye));
          cpu.triangle(project(j),project(j+6),project(j+12),[r[6]*light,r[7]*light,r[8]*light]);
        }
      }
    }
    cpu.flush();
  }
  if (gl) {
    initialize();
    canvas.addEventListener('webglcontextlost', fallback);
    canvas.addEventListener('webglcontextrestored', restore);
  } else fallback();
  let last = null;
  canvas.onpointerdown = (e) => {
    canvas.setPointerCapture(e.pointerId);
    last = e;
  };
  canvas.onpointermove = (e) => {
    if (!last || !canvas.hasPointerCapture(e.pointerId)) return;
    const dx = e.clientX - last.clientX,
      dy = e.clientY - last.clientY;
    if (e.shiftKey || e.buttons === 2) {
      pan[0] += dx;
      pan[1] += dy;
    } else {
      az -= dx * 0.007;
      el = Math.max(0.04, Math.min(1.57, el + dy * 0.007));
    }
    dirty = true;
    last = e;
  };
  canvas.oncontextmenu = (e) => e.preventDefault();
  function scale(v) {
    zoom = Math.max(0.55, Math.min(4, zoom * v));
    dirty = true;
  }
  canvas.onwheel = (e) => {
    e.preventDefault();
    scale(Math.exp(-e.deltaY * 0.001));
  };
  const observer = new ResizeObserver(() => (dirty = true));
  observer.observe(canvas);
  return {
    build,
    draw,
    dispose() {
      if (disposed) return;
      disposed = true;
      observer.disconnect();
      canvas.removeEventListener('webglcontextlost', fallback);
      canvas.removeEventListener('webglcontextrestored', restore);
      canvas.onpointerdown = canvas.onpointermove = canvas.oncontextmenu = canvas.onwheel = null;
      cpu?.dispose();
      geometry = model = frame = instances = uploaded = detail = cpu = null;
      ranges.clear();
      if (!gl || gl.isContextLost()) return;
      gl.deleteBuffer(inst);
      gl.deleteBuffer(vertexData);
      gl.deleteFramebuffer(fb);
      gl.deleteTexture(depth);
      gl.deleteProgram(main);
      gl.deleteProgram(shadow);
      gl.getExtension('WEBGL_lose_context')?.loseContext();
    },
    check() {
      if (disposed || (!cpu && (gl.isContextLost() || gl.getError() !== gl.NO_ERROR))) throw Error('Unable to stage world graphics.');
    },
    stats: () => stats && {...stats},
    scale,
    light(azimuth, elevation) {
      lamp = camera(azimuth, elevation, [0, 0, 100], 1940, 1940);
      dirty = shadowDirty = true;
    },
    frame: (f) => {
      frame = f;
      instanceDirty = true;
      dirty = true;
    },
    explode: () => {
      split = !split;
      instanceDirty = true;
      zoom = 1;
      el = split ? 0.24 : 0.39;
      pan = [0, 0];
      dirty = true;
      return split;
    },
    select: (names) => {
      selected = new Set(model.bodies.filter(b => names.includes(b.name)).map(b => b.index));
      instanceDirty = true;
      dirty = true;
    },
    view: (name) => {
      zoom = 1;
      pan = [0, 0];
      [az, el] = name === 'top' ? [0, 1.57] : [0.48, 0.58];
      dirty = true;
    },
  };
}
