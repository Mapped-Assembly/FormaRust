// Replay the native crank_mass trace through the same WASM document as Studio.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { initSync, CadDocument } from '../bindings/browser/pkg/forma_wasm.js';
import loadMujoco from '../bindings/browser/node_modules/@mujoco/mujoco/mujoco.js';

initSync({ module: readFileSync('bindings/browser/pkg/forma_wasm_bg.wasm') });
const mj = await loadMujoco();
const cases = JSON.parse(readFileSync(process.argv[2], 'utf8'));

// Compile both MJCF exports with the same engine. Compare principal moments
// and their orientation since MuJoCo diagonalizes the full local tensor.
function crank(xml) {
  const model = mj.MjModel.from_xml_string(xml);
  try {
    const id = mj.mj_name2id(model, mj.mjtObj.mjOBJ_BODY.value, 'part_15');
    assert(id > 0);
    return {
      mass: model.body_mass[id],
      inertia: Array.from(model.body_inertia.slice(3 * id, 3 * id + 3)),
      axes: Array.from(model.body_iquat.slice(4 * id, 4 * id + 4)),
    };
  } finally {
    model.delete();
  }
}

function verify(nodes, part, native) {
  const doc = new CadDocument();
  try {
    doc.edit(0, JSON.stringify({ op: 'load', nodes }), false);
    const files = JSON.parse(doc.machine('inspection'));
    const inspected = JSON.parse(files['cad.json']).parts.find(p => p.node === 15);
    const joint = crank(JSON.parse(doc.joint_model()).xml);
    assert.equal(inspected.material, part.material);
    assert(Math.abs(inspected.mass_kg - part.mass_kg) < 1e-10);
    assert(Math.abs(joint.mass - inspected.mass_kg) < 1e-10);
    assert(Math.abs(joint.mass - native.mass) < 1e-10);
    for (let i = 0; i < 3; i++) assert(Math.abs(joint.inertia[i] - native.inertia[i]) < 1e-15);
    const dot = joint.axes.reduce((sum, v, i) => sum + v * native.axes[i], 0);
    assert(Math.abs(1 - Math.abs(dot)) < 1e-10);
    return JSON.parse(files['design.forma.json']).nodes;
  } finally {
    doc.free();
  }
}

assert(cases.length >= 5);
for (const { nodes, part, model } of cases) {
  const native = crank(model.xml);
  const saved = verify(nodes, part, native);
  assert.deepEqual(saved, nodes);
  verify(saved, part, native);
  console.log(part.material, native.mass, native.inertia);
}
