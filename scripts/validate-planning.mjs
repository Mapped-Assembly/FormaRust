// Exercise the public runtime APIs with a goal only. No waypoint hints or inference.
import assert from 'node:assert/strict';
import {spawn} from 'node:child_process';
import {readFile, readdir, writeFile} from 'node:fs/promises';
import {join} from 'node:path';
import {createInterface} from 'node:readline';
import {openRuntime} from '../bindings/browser/index.js';

const [root,binary]=process.argv.slice(2);
const manifest=JSON.parse(await readFile(join(root,'cases.json')));

async function native(folder){
 const child=spawn(binary,['interactive',join(folder,'machine-package.json'),join(folder,'observation.json')],{stdio:['pipe','pipe','inherit']});
 const lines=createInterface({input:child.stdout})[Symbol.asyncIterator]();
 const read=async()=>JSON.parse((await lines.next()).value);
 const call=async cmd=>{
  child.stdin.write(JSON.stringify(cmd)+'\n');
  const response=await read();
  if(!response.ok)throw Error(JSON.stringify(response.error));
  return response.result;
 };
 assert((await read()).ready);
 return {
  observe:async()=>(await call({op:'observe'})).observation,
  settle:async id=>call({op:'settle',epoch:id.epoch,expected_revision:id.runtime_revision}),
  plan:goal=>call({op:'plan_trajectory',goal}),
  move:async action=>(await call({op:'dispatch',action})).receipt,
  close:()=>child.stdin.end(),
 };
}
async function wasm(folder){
 const files=new Map();
 for(const name of await readdir(folder))files.set(name,await readFile(join(folder,name)));
 const request=JSON.parse(files.get('observation.json'));
 const module_or_path=await readFile(new URL('../bindings/browser/pkg/forma_wasm_bg.wasm',import.meta.url));
 const sim=await openRuntime(files,'machine-package.json',null,{module_or_path});
 return {
  observe:()=>sim.observe(request),
  settle:async id=>sim.settle(id.epoch,id.runtime_revision),
  state:()=>[sim.integrationState(),sim.snapshot()],
  plan:async goal=>sim.planTrajectory(goal),
  move:action=>sim.dispatch(action),
  close:()=>sim.dispose(),
 };
}

for(const [host,open] of Object.entries({native,wasm})){
 for(const id of ['gantry-unobstructed','obstructed-intermediate']){
  const {fixture,parameters}=manifest.find(c=>c.id===id);
  const config=JSON.parse(await readFile(join(fixture,'configuration.json')));
  const runtime=await open(fixture);
  const trace=[];
  try{
   const initial=(await runtime.observe()).identity;
   const result=await runtime.settle(initial);
   assert.equal(result.status,'settled');
   assert(result.support_candidates.length>0);
   assert(result.steady_s>=0.1 && result.physics_steps<=10000);
   await assert.rejects(()=>runtime.settle(initial));
   assert.equal((await runtime.observe()).identity.runtime_revision,result.runtime_revision);
   let reached=false;
   for(let i=0;i<5&&!reached;i++){
    const before=await runtime.observe(),state=runtime.state?.();
    const goal={epoch:before.identity.epoch,expected_revision:before.identity.runtime_revision,
     action_id:config.cartesian.action_id,parameters};
    const plan=await runtime.plan(goal);
    trace.push({before,goal,plan});
    console.log(host,id,i,plan.status,plan.physics_steps,plan.candidates.map(c=>c.status),plan.next_action);
    assert.deepEqual(await runtime.observe(),before);
    assert.deepEqual(runtime.state?.(),state);
    assert.equal(plan.executed,false);
    assert.equal(plan.path_verified,false);
    assert(plan.physics_steps<=30000 && plan.candidates.length<=7);
    assert.equal(plan.status,'plan_found');
    if(i===0){
     if(id==='obstructed-intermediate'){
      assert.equal(plan.candidates[0].status,'predicted_physical_fault');
      assert(plan.selected_index>0);
      assert.notDeepEqual(plan.next_action.parameters,parameters);
     }else assert.equal(plan.selected_index,0);
    }
    const chosen=plan.candidates[plan.selected_index];
    assert.deepEqual(chosen.legs.at(-1).parameters,parameters);
    assert.deepEqual(plan.next_action.parameters,chosen.legs[0].parameters);
    const receipt=await runtime.move({...plan.next_action,request_id:'leg-'+i});
    trace.at(-1).receipt=receipt;
    assert.equal(receipt.status,'completed');
    const after=await runtime.observe();
    trace.at(-1).after=after;
    assert(after.identity.runtime_revision>before.identity.runtime_revision);
    await assert.rejects(()=>runtime.plan(goal));
    reached=chosen.legs.length===1;
    if(reached){
     assert(Math.abs(after.tcp_scene_m[0]-parameters.u/1000)<0.001);
     assert(Math.abs(after.tcp_scene_m[1]-parameters.w/1000)<0.001);
     assert(Math.abs(after.tcp_scene_m[2]+parameters.v/1000)<0.001);
    }
   }
   assert(reached);
   console.log('PLANNING PASS',host,id,'executed legs',trace.length);
  }finally{
   runtime.close();
   await writeFile(join(root,host+'-'+id+'-plan.json'),JSON.stringify(trace));
  }
 }
}
