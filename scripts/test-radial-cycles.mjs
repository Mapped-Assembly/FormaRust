// Run the browser ABI against the real pinned MuJoCo engine, with exact tick control.
import assert from 'node:assert/strict';
import {readFile} from 'node:fs/promises';
import init,{RadialCase} from '../bindings/browser/pkg/forma_wasm.js';
import {openRuntime} from '../bindings/browser/index.js';

await init({module_or_path:await readFile(new URL('../bindings/browser/pkg/forma_wasm_bg.wasm',import.meta.url))});
const machine=new RadialCase(1,3600,'nominal');
const files=new Map(['assembly.step','cad.json','configuration.json','machine-package.json','model.xml','task.json']
  .map(key=>[key,machine.file(key)]));
machine.free();
const open=()=>openRuntime(files);
function advance(runtime,ticks){
  while(ticks>0){
    const n=Math.min(ticks,100);
    runtime.advance(n/1000);
    ticks-=n;
  }
}
async function roundTrip(tick,leg,dwell){
  const a=await open(), b=await open();
  try{
    a.repeatShaft(360);
    a.start();
    advance(a,tick);
    assert.throws(()=>a.saveShaft());
    a.queueRate(720);
    a.pause();
    const record=a.saveShaft();
    const cursor=JSON.parse(record.cursor);
    assert.equal(cursor.leg,leg);
    assert.equal(cursor.satisfied!==null,dwell);
    advance(a,40);
    assert.equal(a.progress().tick,tick);
    assert.equal(a.snapshot().receipts.length,0);
    b.restoreShaft(record);
    assert.deepEqual(a.progress(),b.progress());
    assert.deepEqual(a.integrationState(),b.integrationState());
    a.start();b.start();
    for(const ticks of [1,19,100,700,380]){
      advance(a,ticks);
      advance(b,ticks);
      assert.deepEqual(a.progress(),b.progress());
      assert.deepEqual(a.integrationState(),b.integrationState());
    }
    assert.equal(b.progress().cycle.rate,720);
    b.cancel();
    assert.throws(()=>b.start());
    console.log('Restored',tick,'dwell',dwell,'and matched 1200 further ticks');
  }finally{a.dispose();b.dispose();}
}
await roundTrip(500,0,false);
await roundTrip(1100,0,true);
await roundTrip(1645,1,false);
await roundTrip(2290,0,false);
await roundTrip(4560,1,true);

for(const mode of ['weak','missing','limited']){
  const a=await open(), b=await open();
  try{
    a.repeatShaft(360);a.start();advance(a,2290);
    assert.equal(a.progress().cycle.count,1);
    a.injectFault(mode);
    a.pause();
    const checkpoint=a.saveShaft();
    b.injectFault(mode);
    b.restoreShaft(checkpoint);
    for(const run of [a,b]){
      run.start();
      assert.throws(()=>advance(run,10000));
      const p=run.progress();
      assert.equal(p.status,'faulted');
      assert.equal(p.cycle.count,1);
      assert.equal(p.fault.code,mode==='limited'?'axis_envelope':'projection_envelope');
      assert.equal(Math.round(p.fault.sample_time_s*1000),p.tick+1);
      assert.throws(()=>run.saveShaft());
    }
    assert.deepEqual(b.progress(),a.progress());
    assert.deepEqual(b.integrationState(),a.integrationState());
    console.log(mode,'injected at 2290, rejected tick',a.progress().tick+1);
  }finally{a.dispose();b.dispose();}
}

const source=await open();
source.repeatShaft(360);
source.start();advance(source,500);source.pause();
const saved=source.saveShaft();
source.dispose();
for(const damaged of [
  {...saved,pin:'mismatched'},
  {...saved,state:{...saved.state,values:saved.state.values.slice(1)}},
  {...saved,cursor:JSON.stringify({...JSON.parse(saved.cursor),tick:200})},
  {...saved,cursor:JSON.stringify({...JSON.parse(saved.cursor),control:0})},
]){
  const rt=await open();
  try{assert.throws(()=>rt.restoreShaft(damaged));}finally{rt.dispose();}
}
console.log('Mismatched pins, truncated state, wrong tick and control rejected');
