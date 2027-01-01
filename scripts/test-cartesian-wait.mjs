/** Issue #410: real native/WASM wait, recording, Studio holds, and checkpoints. */
import assert from 'node:assert/strict';
import {createHash} from 'node:crypto';
import {spawn, execFileSync, spawnSync} from 'node:child_process';
import {createInterface} from 'node:readline';
import {once} from 'node:events';
import {mkdtemp, mkdir, readFile, writeFile, rm} from 'node:fs/promises';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {fileURLToPath} from 'node:url';
import {openRuntime, openLive} from '../bindings/browser/index.js';

const root=fileURLToPath(new URL('../',import.meta.url));
const native=process.env.FORMA_NATIVE_BIN || join(root,'target/debug/forma-service');
const wasm=await readFile(join(root,'bindings/browser/pkg/forma_wasm_bg.wasm'));
const dir=await mkdtemp(join(tmpdir(),'forma-wait-'));
const sha=bytes=>createHash('sha256').update(bytes).digest('hex');
const canonical=value=>Array.isArray(value)?value.map(canonical):
  value && typeof value==='object'?Object.fromEntries(Object.keys(value).sort().map(k=>[k,canonical(value[k])])):value;
const live=(...args)=>JSON.parse(execFileSync(native,['live',...args],{encoding:'utf8'}));

async function fixture(dt) {
  const folder=join(dir,String(dt));
  await mkdir(folder);
  const files=new Map();
  for(const name of ['configuration.json','machine-package.json','observation.json','model.xml'])
    files.set(name,await readFile(join(root,'fixtures/grasp-gantry',name)));
  const xml=files.get('model.xml').toString().replace('timestep=".002"',`timestep="${dt}"`);
  files.set('model.xml',Buffer.from(xml));
  const config=JSON.parse(files.get('configuration.json'));
  config.artifacts[0].sha256=sha(xml);
  const configText=JSON.stringify(canonical(config)),pin=sha(configText);
  files.set('configuration.json',Buffer.from(configText));
  const pkg=JSON.parse(files.get('machine-package.json')),request=JSON.parse(files.get('observation.json'));
  pkg.adapter.configuration_sha256=request.identity.configuration_sha256=pin;
  files.set('machine-package.json',Buffer.from(JSON.stringify(pkg)));
  files.set('observation.json',Buffer.from(JSON.stringify(request)));
  for(const [name,bytes] of files)await writeFile(join(folder,name),bytes);
  return {folder,files,request};
}

async function nativeWait(folder,save,dt,ticks,record) {
  const process=spawn(native,['interactive',join(folder,'machine-package.json'),join(folder,'observation.json'),'--save-live',save]);
  const exited=once(process,'exit');
  let stderr='';
  process.stderr.on('data',chunk=>stderr+=chunk);
  const lines=createInterface({input:process.stdout})[Symbol.asyncIterator]();
  try{
    assert.equal(JSON.parse((await lines.next()).value).ready,true,stderr);
    const call=async command=>{
      process.stdin.write(JSON.stringify(command)+'\n');
      const next=await lines.next();
      assert(!next.done,stderr);
      return JSON.parse(next.value);
    };
    const observe=async()=>{const r=await call({op:'observe'});assert(r.ok,JSON.stringify(r));return r.result.observation;};
    const initial=await observe(), identity=initial.identity;
    const command={op:'wait',epoch:identity.epoch,expected_revision:identity.runtime_revision,seconds:2,record_observations:record};
    const r=await call(command);
    assert(r.ok,JSON.stringify(r));
    assert.equal(r.result.observation.identity.runtime_revision,ticks);
    assert.equal(r.result.controls_maintained,true);
    if(record)checkSamples(r.result.recorded_observations,ticks,dt);
    else assert(!('recorded_observations' in r.result));
    // The original revision and a fresh over-limit duration must both reject.
    assert.equal((await call(command)).ok,false);
    assert.equal((await call({...command,expected_revision:ticks,seconds:2+dt})).ok,false);
    assert.deepEqual(await observe(),r.result.observation);
    const sub=await call({...command,expected_revision:ticks,seconds:dt/2});
    assert(sub.ok,JSON.stringify(sub));
    assert.equal(sub.result.observation.identity.runtime_revision,ticks+1);
    if(record)assert.equal(sub.result.recorded_observations.length,1);
    assert.equal((await call({op:'save_live'})).ok,true);
    return sub.result.observation;
  }finally{
    process.stdin.end();
    const [code]=await exited;
    assert.equal(code,0,stderr);
  }
}

function checkSamples(samples,ticks,dt) {
  assert.equal(samples.length,100);
  for(let i=0;i<samples.length;i++){
    const target=Math.ceil((i+1)*ticks/100);
    assert.equal(samples[i].identity.runtime_revision,target);
    assert(Math.abs(samples[i].time_s-target*dt)<1e-10);
  }
}

try {
  for(const [dt,ticks] of [[.002,1000],[.003,666]]){
    const {folder,files,request}=await fixture(dt);
    const a=join(folder,'plain.zip'),b=join(folder,'recorded.zip'),initial=join(folder,'initial.zip'),held=join(folder,'held.zip');
    const plain=await nativeWait(folder,a,dt,ticks,false);
    const recorded=await nativeWait(folder,b,dt,ticks,true);
    assert.deepEqual(plain,recorded);
    assert.deepEqual(live('inspect',a),live('inspect',b));
    const sims=[];
    try{
      let expectedState;
      for(const mode of ['plain','recorded','studio']){
        const controls=[];
        const sim=await openRuntime(files,'machine-package.json',null,{module_or_path:wasm},(_,ctrl)=>controls.push(ctrl));
        sims.push(sim);
        const {epoch,runtime_revision:rev}=sim.readCartesian().identity;
        if(mode==='plain') {
          await writeFile(initial,sim.saveLive([]));
          sim.wait(epoch,rev,2);
        }else if(mode==='recorded') {
          checkSamples(sim.waitRecorded(epoch,rev,2,request),ticks,dt);
        }else{
          const reply=sim.cartesianCommand({op:'hold',revision:rev,samples:100});
          checkSamples(reply.recorded_observations,ticks,dt);
          assert.equal(reply.controls_maintained,true);
        }
        assert.equal(controls.length,ticks,'actual WASM engine calls');
        const before=sim.integrationState();
        assert.throws(()=>sim.wait(epoch,rev,2));
        assert.throws(()=>sim.waitRecorded(epoch,ticks,2+dt,request));
        assert.deepEqual(sim.integrationState(),before);
        assert.equal(controls.length,ticks);
        if(mode==='plain')sim.wait(epoch,ticks,dt/2);
        else assert.equal(sim.waitRecorded(epoch,ticks,dt/2,request).length,1);
        assert.equal(controls.length,ticks+1);
        assert(controls.every(c=>JSON.stringify(c)===JSON.stringify(controls[0])));
        assert.equal(sim.snapshot().tick,ticks+1);
        assert.equal(sim.snapshot().runtime_revision,ticks+1);
        assert(Math.abs(sim.snapshot().feedback.time_s-(ticks+1)*dt)<1e-10);
        if(expectedState)assert.deepEqual(sim.integrationState(),expectedState);
        else expectedState=sim.integrationState();
        const saved=join(folder,mode+'-wasm.zip');
        await writeFile(saved,sim.saveLive([]));
        // Native replay of the independent WASM checkpoint validates the cursor,
        // final joint positions, and full engine integration vector.
        assert.deepEqual(live('inspect',saved),live('inspect',a));
      }
      const reloaded=await openLive(await readFile(b));
      try{assert.deepEqual(reloaded.integrationState(),expectedState);}
      finally{reloaded.dispose();}
      const hold=live('hold',initial,String(ticks),held);
      assert.equal(hold.tick,ticks);
      assert.equal(hold.revision,ticks);
      const invalid=join(folder,'rejected.zip');
      assert.notEqual(spawnSync(native,['live','hold',initial,String(ticks+1),invalid]).status,0);
      console.log(JSON.stringify({dt,ticks,recorded_samples:100,sub_tick:1,native_wasm_checkpoint:'matched',actual_wasm_calls:ticks+1}));
    }finally{for(const sim of sims)sim.dispose();}
  }
}finally{await rm(dir,{recursive:true,force:true});}
