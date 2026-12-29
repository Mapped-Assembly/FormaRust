// Optional provenance check. Run once in Aegis 11's closure before its first frame.
window.capture363 = () => {
  Hn = true;
  fi(0); // closed visor
  const bytes = array => {
    const data = new Uint8Array(array.buffer, array.byteOffset, array.byteLength);
    let result = "";
    for (let i = 0; i < data.length; i += 8192)
      result += String.fromCharCode(...data.subarray(i, i + 8192));
    return btoa(result);
  };
  return sn.map(p => {
    p.group.position.set(0, 0, 0);
    p.group.quaternion.identity();
    const setPose = (mode, phase) => {
      kn = mode;
      gn = phase;
      Zr(p);
    };
    setPose("stand", .08);
    const skin = p.pilot.find(m => m.isSkinnedMesh && m.material.map);
    const index = p.surfaces11?.saved ?? skin.geometry.index.array;
    const attr = skin.geometry.attributes;
    const xyz = new Float32Array(3 * attr.position.count);
    for (let i = 0; i < attr.position.count; i++)
      N().fromBufferAttribute(attr.position, i).toArray(xyz, 3*i);
    const files = {
      "skin.xyz": bytes(xyz), "skin.indices": bytes(index),
      "skin.bones": bytes(attr.skinIndex.array), "skin.weights": bytes(attr.skinWeight.array)
    };
    const surfaces = [], decals = [];
    for (const [part, link] of p.links.entries()) {
      const {id, o} = link;
      if (p.bones[id] !== o.parent) throw Error("unexpected joint frame");
      const bin = p.bins.findIndex(group => group.includes(link));
      const slot = p.bins[bin].indexOf(link);
      const [front, rear] = p.jobs.map(j => j[bin]);
      if (front.cuts[slot] !== rear.cuts[slot]) throw Error("different cuts");
      for (const [child, mesh] of o.children.entries()) {
        const key = {unit:id, part, child};
        if (mesh.userData.decal) { decals.push(key); continue; }
        if (mesh.geometry.index) throw Error("indexed armor");
        // Pull the actual assembly-space Z split plane back to child coordinates.
        const m = front.load.children[slot].matrix.clone().multiply(mesh.matrix).elements;
        const split = [m[2], m[6], m[10], m[14]-front.cuts[slot]];
        const local = o.matrix.clone().multiply(mesh.matrix).elements;
        const stream = mesh.geometry.attributes.position;
        const file = 'part' + part + '.' + child + '.xyz';
        files[file] = bytes(stream.array);
        surfaces.push({...key, file, triangles:stream.count/3, local, split});
      }
    }
    // Reference world data comes directly from Three.js before any masking.
    const sample = (mode, phase, a, b) => {
      setPose(mode, phase);
      const triangle = ([unit, face]) => {
        if (unit === 17) return [0,1,2].map(k => skin.getVertexPosition(index[3*face+k],N())
          .applyMatrix4(skin.matrixWorld).toArray());
        const m = p.links.find(l => l.id === unit).o.children[0];
        return [0,1,2].map(k => N().fromBufferAttribute(m.geometry.attributes.position,3*face+k)
          .applyMatrix4(m.matrixWorld).toArray());
      };
      return {mode, phase, a, b, world:[triangle(a),triangle(b)]};
    };
    const cases = p.i === 0 ? [
      sample("stand", .08, [14,111], [2,44]),
      sample("run", .50, [9,151], [2,898]),
    ] : [
      sample("walk", .08, [9,88], [1,172]),
      sample("run", .50, [9,30], [2,1031]),
      sample("run", .50, [17,4646], [1,125]),
    ];
    const checkpoints = [["stand",.08], ["walk",.08], ["run",.5], ["squat",.5]].map(([mode,phase]) => {
      setPose(mode, phase);
      const joints = p.bones.map(b => b.getWorldPosition(N()).toArray());
      // One mixed-weight point per arm joint, chosen without using rendered indices.
      const skin_points = [];
      for (const id of [8,9,10,14,15,16]) {
        const i = attr.skinIndex.array.findIndex((b,k) => b === id &&
          attr.skinWeight.array[k] > .1 && attr.skinWeight.array[k] < .9);
        if (i < 0) throw Error("missing arm weights");
        const vertex = Math.floor(i/4);
        skin_points.push([vertex,skin.getVertexPosition(vertex,N()).applyMatrix4(skin.matrixWorld).toArray()]);
      }
      return {mode, phase, joints, skin_points};
    });
    return {files, rig:{joints:p.J.map(v=>v.toArray()), scale:p.group.scale.x, base:p.base,
                        surfaces, decals}, cases, checkpoints};
  });
};
