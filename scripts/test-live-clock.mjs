/** Exercise pause history and checkpoint continuation across WASM and native MuJoCo. */
import assert from 'node:assert/strict';
import {execFileSync} from 'node:child_process';
import {mkdtemp, readFile, rm, writeFile} from 'node:fs/promises';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {fileURLToPath} from 'node:url';
import {openLive, openRuntime} from '../bindings/browser/index.js';

const root = fileURLToPath(new URL('../', import.meta.url));
const native = process.env.FORMA_NATIVE_BIN || join(root, 'target/debug/forma-service');
const live = (...args) => JSON.parse(execFileSync(native, ['live', ...args], {encoding:'utf8'}));
const inputs = new Map();
for (const name of ['machine-package.json', 'configuration.json', 'observation.json', 'model.xml']) {
  inputs.set(name, new Uint8Array(await readFile(join(root, 'fixtures/projects126/yard', name))));
}
const wasm = await readFile(join(root, 'bindings/browser/pkg/forma_wasm_bg.wasm'));
const dir = await mkdtemp(join(tmpdir(), 'forma-clock-'));
const start = join(dir, 'start.zip'), fork = join(dir, 'fork.zip'), end = join(dir, 'end.zip');
const run = await openRuntime(inputs, 'machine-package.json', null, {module_or_path:wasm});
let resumed, child;
try {
  const {session_id} = run.agent({op:'attach',instance_id:'west',nonce:'clock',revision:0});
  // Stop partway so the unresolved transfer can accept the next command.
  run.agent({op:'goal',session_id,revision:0,position:80});
  for (const tick of [0, 0, 173]) {
    if (tick) run.stepLive(tick);
    const revision = run.snapshot().runtime_revision;
    run.pause();
    assert.equal(run.snapshot().tick,tick);
    run.start();
    assert.equal(run.snapshot().tick,tick);
    assert.equal(run.snapshot().runtime_revision,revision+2);
  }
  // Carry half a timestep across a pause, save, and host change.
  run.advance(0.001);
  run.pause();
  run.start();
  const bytes = run.saveLive([]);
  await writeFile(start,bytes);
  const checked = live('inspect',start);
  assert.equal(checked.tick,173);
  assert.equal(checked.revision,182);
  resumed = await openLive(bytes);
  assert.equal(resumed.snapshot().runtime_revision,checked.revision);
  for (const sim of [run,resumed]) {
    sim.advance(0.001);
    assert.equal(sim.snapshot().tick,174);
    sim.stepLive(2000);
  }
  assert.deepEqual(resumed.integrationState().values,run.integrationState().values);
  const result = live('resume',start,'2000',end);
  const state = resumed.snapshot();
  assert.equal(state.status,'waiting_for_action');
  assert.equal(result.tick,state.tick);
  assert.equal(result.revision,state.runtime_revision);
  assert.deepEqual(result.positions,state.feedback.positions);
  child = await openLive(await readFile(end));
  assert.deepEqual(child.integrationState().values,run.integrationState().values);
  const attach = revision => child.agent({op:'attach',instance_id:'west',nonce:'fresh',revision});
  assert.throws(()=>attach(state.tick));
  const bound = attach(result.revision);
  child.agent({op:'goal',session_id:bound.session_id,revision:result.revision,position:150});
  assert.equal(child.snapshot().tick,result.tick);
  assert.equal(child.snapshot().runtime_revision,result.revision+1);
  child.stepLive(1);
  assert.equal(child.snapshot().tick,result.tick+1);
  const next = join(dir, 'next.zip');
  await writeFile(next,child.saveLive([]));
  const replayed = live('inspect',next);
  assert.equal(replayed.tick,result.tick+1);
  assert.equal(replayed.revision,result.revision+2);
  live('fork',start,fork);
  const branch = live('inspect',fork);
  assert.equal(branch.lineage[0].fork_tick,checked.tick);
  assert.equal(branch.lineage[0].fork_revision,checked.revision);
} finally {
  child?.dispose();
  resumed?.dispose();
  run.dispose();
  await rm(dir,{recursive:true,force:true});
}
