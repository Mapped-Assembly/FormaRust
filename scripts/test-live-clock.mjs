/** Exercise pause history and checkpoint continuation across WASM and native MuJoCo. */
import assert from 'node:assert/strict';
import {execFileSync} from 'node:child_process';
import {mkdtemp, readFile, rm, writeFile} from 'node:fs/promises';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {fileURLToPath} from 'node:url';
import {Runtime} from '../bindings/browser/pkg/forma_wasm.js';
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
  const initial = run.snapshot().feedback;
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
  const bytes = run.saveLive([150]);
  await writeFile(start,bytes);
  const checked = live('inspect',start);
  assert.equal(checked.tick,173);
  assert.equal(checked.revision,182);
  assert.deepEqual(checked.remaining,[150]);
  // A native zero-step round trip must preserve the fractional clock too.
  const copy = join(dir,'copy.zip');
  live('resume',start,'0',copy);
  resumed = await openLive(await readFile(copy));
  assert.deepEqual(resumed.integrationState().values,run.integrationState().values);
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
  // Native consumes the saved waypoint. Compare with explicit WASM dispatch.
  const continued = join(dir,'continued.zip');
  const issued = live('next',end,'1',continued);
  assert.deepEqual(issued.remaining,[]);
  assert.equal(issued.tick,replayed.tick);
  assert.equal(issued.revision,replayed.revision);
  const restored = await openLive(await readFile(continued));
  try {
    assert.deepEqual(restored.integrationState().values,child.integrationState().values);
  } finally {
    restored.dispose();
  }
  live('fork',start,fork);
  const branch = live('inspect',fork);
  assert.equal(branch.lineage[0].fork_tick,checked.tick);
  assert.equal(branch.lineage[0].fork_revision,checked.revision);
  console.log({checkpoint:[checked.tick,checked.revision], completed:[result.tick,result.revision],
    next:[issued.tick,issued.revision], stateWords:child.integrationState().values.length});

  // A revision cannot stand in for a physical inventory timestamp.
  child.stepLive(2000);
  const delivered = child.snapshot();
  assert.equal(delivered.status,'waiting_for_action');
  const confirm = tick => JSON.parse(child.liveInventory(JSON.stringify({reconcile:{
    operation:'confirm',owner:'west',transfer:'pull-1',expected_revision:1,tick
  }})));
  assert.equal(confirm(delivered.runtime_revision).error.code,'TIME');
  assert.equal(confirm(delivered.tick).ok,true);
  assert.equal(child.snapshot().tick,delivered.tick);
  const shipment = join(dir,'shipment.zip');
  await writeFile(shipment,child.saveLive([]));
  assert.equal(live('inspect',shipment).tick,delivered.tick);
  console.log({shipment:delivered.tick,revision:delivered.runtime_revision});
  checkRejectedStep(initial);
} finally {
  child?.dispose();
  resumed?.dispose();
  run.dispose();
  await rm(dir,{recursive:true,force:true});
}

function checkRejectedStep(initial) {
  // Inject one bad clock sample through the public WASM callback. The real
  // solver tests above do not deliberately return invalid timestamps.
  const feedback = time_s => JSON.stringify({...initial,time_s});
  const text = name => new TextDecoder().decode(inputs.get(name));
  let calls = 0;
  const probe = Runtime.interactive(text('machine-package.json'),text('configuration.json'),
    text('observation.json'),0.002,feedback(0),()=>feedback(++calls === 1 ? 0.002 : 0.006),'{}');
  try {
    const agent = request => JSON.parse(probe.agent_command(JSON.stringify(request)));
    const {session_id} = agent({op:'attach',instance_id:'west',nonce:'probe',revision:0});
    agent({op:'goal',session_id,revision:0,position:150});
    const snapshot = () => JSON.parse(probe.snapshot());
    const ticks = [snapshot().tick];
    probe.pause();
    ticks.push(snapshot().tick);
    probe.start();
    ticks.push(snapshot().tick);
    probe.live_steps(1);
    ticks.push(snapshot().tick);
    assert.deepEqual(ticks,[0,0,0,1]);
    assert.throws(()=>probe.live_steps(1));
    const rejected = snapshot();
    assert.equal(rejected.status,'faulted');
    assert.equal(rejected.tick,1);
    assert.equal(rejected.feedback_valid,false);
    assert.equal(rejected.fault_diagnostic.code,"physics_clock");
    assert.equal(rejected.fault_diagnostic.last_valid_time_s,0.002);
    assert.equal(rejected.runtime_revision,5);
    probe.live_steps(1);
    assert.equal(calls,2);
    assert.deepEqual(snapshot(),rejected);
    console.log({ticks,calls,accepted:rejected.tick,fault:rejected.fault_diagnostic.code});
  } finally {
    probe.free();
  }
}
