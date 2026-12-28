// Exercise the typed callback independently of MuJoCo, including rejected packets.
import assert from 'node:assert/strict';
import {readFile} from 'node:fs/promises';
import init, {Runtime} from '../bindings/browser/pkg/forma_wasm.js';

const read = name => readFile(new URL('../fixtures/runtime-slide/'+name,import.meta.url),'utf8');
const pkg = await read('machine-package.json');
const config = await read('configuration.json');
const task = await read('task.json');
await init({module_or_path:await readFile(new URL('../bindings/browser/pkg/forma_wasm_bg.wasm',import.meta.url))});
const pair = 'contact:["a","b"]';
function runtime(step) {
  step.formaBufferV1 = {axes:['slide'], observations:['z','a'], joints:1, pairs:[pair]};
  return new Runtime(pkg,task,config,.001,JSON.stringify({
    time_s:0,positions:{slide:0},observations:{a:0,z:0},fault:null,joints:[[0,0,1,.001]],
  }),step);
}
let tick = 0, previous;
const words = new Float64Array(11);
const run = runtime(controls=>{
  assert(controls instanceof Float64Array);
  if (previous) assert.equal(previous,controls);
  previous=controls;
  tick++;
  words.set([tick/1000,0,controls[0],.001,0,1,.001,tick,-tick,0,4]);
  return tick%2 ? words : words.subarray(0,9);
});
try {
  run.start();
  for (let i=1;i<=8;i++) {
    run.advance(.001);
    words.fill(999); // No mutable alias to Rust's accepted sample.
    const f=JSON.parse(run.snapshot()).feedback;
    assert.deepEqual(f.observations,i%2 ? {a:-i,z:i,[pair]:4} : {a:-i,z:i});
    assert.deepEqual(f.joints,[[.001,0,1,.001]]);
  }
} finally {run.free();}

for(const malformed of [
  ()=>new Float64Array(8), ()=>new Float64Array(10),
  ()=>Float64Array.of(.001,0,0,.001,0,1,.001,1,2,999,3),
  ()=>Float64Array.of(.001,0,0,.001,0,1,.001,1,2,0,3,0,4),
  ()=>Float64Array.of(.001,0,0,.001,0,1,.001,NaN,2),
  ()=>Float64Array.of(.001,2,0,.001,0,1,.001,1,2),
  ()=>new Uint8Array(9),
]) {
  const r=runtime(malformed);
  try {
    r.start();
    assert.throws(()=>r.advance(.001));
    const report=JSON.parse(r.snapshot());
    assert.equal(report.status,'faulted');
    assert.equal(report.feedback.time_s,0);
    assert.deepEqual(report.receipts,[]);
  } finally {r.free();}
}
console.log('Typed feedback, dynamic contacts, storage reuse and rejected packets passed');
