// Offline smoke test against the generated wasm-bindgen Node package.
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {createRequire} from 'node:module';
import {resolve} from 'node:path';

const {CadDocument} = createRequire(import.meta.url)(resolve(process.argv[2]));
const fixture = JSON.parse(readFileSync(new URL('../fixtures/surface-recipes/brush.json', import.meta.url)));
const doc = new CadDocument();
const edit = (rev, cmd, preview = false) => JSON.parse(doc.edit(rev, JSON.stringify(cmd), preview));
try {
  const first = edit(0, fixture);
  const phase = doc.finish_phase(2, 'grain');
  assert.equal(phase, 0.9431704373564571);
  const recipe = structuredClone(first.nodes[1].finish);
  const cmd = {op:'finish', id:2, recipe};
  recipe.layers[0].mask = 'glaze';
  assert.throws(() => edit(1, cmd), /earlier layer/);
  delete recipe.layers[0].mask;
  recipe.layers[1].angle_deg = 15;
  const preview = edit(1, cmd, true);
  const second = edit(1, cmd);
  assert.deepEqual(second.nodes, preview.nodes);
  assert.equal(doc.finish_phase(2, 'grain'), phase);
  assert.deepEqual(edit(2, {op:'undo'}).nodes, first.nodes);
  assert.deepEqual(edit(3, {op:'redo'}).nodes, second.nodes);
  assert.deepEqual(edit(4, {op:'load',nodes:second.nodes}).nodes, second.nodes);
  const step = doc.step();
  const bare = edit(5, {op:'clear_finish',id:2});
  assert.deepEqual(bare.scene, first.scene);
  assert.equal(doc.step(), step);
  console.log({phase,volume:bare.scene.bodies[0].volume,revision:bare.revision});
} finally {
  doc.free();
}
