// Recorded pre-closure cases, no inference. All predictions run before live closure.
import assert from 'node:assert/strict';
import {readFile,readdir,mkdir,writeFile} from 'node:fs/promises';
import {join} from 'node:path';
import {gunzipSync} from 'node:zlib';
import {performance} from 'node:perf_hooks';
import {openRuntime} from '../bindings/browser/index.js';
import {Runtime} from '../bindings/browser/pkg/forma_wasm.js';
const [casePath,output]=process.argv.slice(2);
const cases=JSON.parse(await readFile(casePath,'utf8'));
const wasm=await readFile(new URL('../bindings/browser/pkg/forma_wasm_bg.wasm',import.meta.url));
await mkdir(output,{recursive:false});
async function load(folder,prefix='',files=new Map()){
 for(const entry of await readdir(join(folder,prefix),{withFileTypes:true})){
  const path=join(prefix,entry.name);
  if(entry.isDirectory())await load(folder,path,files);
  else files.set(path,await readFile(join(folder,path)));
 }
 return files;
}
const rows=[];
for(const spec of cases){
 const row={id:spec.id,expected:spec.expected,passed:false,trace:[]};
 let sim;
 try{
  const files=await load(spec.fixture),request=JSON.parse(files.get('observation.json'));
  const config=JSON.parse(files.get('configuration.json')),pkg=JSON.parse(files.get('machine-package.json'));
  const raw=await readFile(spec.session);
  const session=JSON.parse(spec.session.endsWith('.gz')?gunzipSync(raw):raw);
  const timeline=Array.isArray(session.trace)?session.trace.map(e=>({
   command:e.command,error:e.reply.error,result:e.reply.result
  })):session.trace.timeline;
  sim=await openRuntime(files,'machine-package.json',null,{module_or_path:wasm});
  row.engine=sim.engineVersion;
  const closeIds=new Set(pkg.actions.filter(a=>a.handler==='grip').map(a=>a.action_id));
  const invocations=new Map();
  function run(command){
   const existing=invocations.get(command.action?.request_id);
   if(existing){
    assert.deepEqual(command,existing.command);
    const before=sim.integrationState();
    const receipt=command.op==='set_gripper'?sim.setGripper(existing.action,request):sim.dispatch(existing.action);
    assert.deepEqual(sim.integrationState(),before,'duplicate command must not step physics');
    return receipt;
   }
   const cmd=structuredClone(command);
   const revision=sim.snapshot().runtime_revision;
   request.identity.runtime_revision=revision;
   if(cmd.action)cmd.action.expected_revision=revision;
   if(cmd.op==='move_end_effector'){
    const solved=sim.checkReachability(request,{position_scene_m:cmd.position_scene_m,tool_z_scene:cmd.tool_z_scene});
    const def=pkg.actions.find(a=>a.action_id===cmd.action.action_id);
    cmd.action.parameters=Object.fromEntries(Object.entries(def.parameter_axes).map(([p,axis])=>[p,solved.targets[axis]]));
    invocations.set(cmd.action.request_id,{command:structuredClone(command),action:structuredClone(cmd.action)});
    return sim.dispatch(cmd.action);
   }
   if(cmd.action)invocations.set(cmd.action.request_id,{command:structuredClone(command),action:structuredClone(cmd.action)});
   if(cmd.op==='dispatch')return sim.dispatch(cmd.action);
   if(cmd.op==='set_gripper')return sim.setGripper(cmd.action,request);
   if(cmd.op==='wait'){sim.wait(cmd.epoch,revision,cmd.seconds);return {status:sim.snapshot().status};}
  }
  const closeIndex=timeline.findIndex(e=>closeIds.has(e.command?.action?.action_id)&&!e.error);
  assert(closeIndex>=0);
  let stop=closeIndex,approach;
  if(spec.query_before_approach){
   stop=timeline.slice(0,closeIndex).findLastIndex(e=>e.command?.action?.action_id===config.cartesian.action_id&&!e.error);
   assert(stop>=0);
   approach=timeline[stop].command;
  }
  const close=timeline[closeIndex].command;
  for(const entry of timeline.slice(0,stop)){
   const cmd=entry.command;
   if(!cmd||entry.error)continue;
   if(['move_end_effector','set_gripper','dispatch','wait'].includes(cmd.op)){
    row.trace.push({command:cmd,receipt:run(cmd)});
   }
  }
  assert(close,'recording has no executed closure');
  request.identity.runtime_revision=sim.snapshot().runtime_revision;
  const observation=sim.observe(request);
  const before={state:sim.integrationState(),scheduler:sim.snapshot(),frame:sim.frame(),observation};
  assert(before.state,'full state readback required for validation');
  const goal={epoch:observation.identity.epoch,expected_revision:observation.identity.runtime_revision,
   object_id:spec.object_id,position_scene_m:observation.tcp_scene_m,tool_z_scene:null,
   open_action_id:spec.open_action_id??'open_gripper',open_parameters:spec.open_parameters??{},
   close_action_id:close.action.action_id,close_parameters:close.action.parameters,dynamic:true,
   ...spec.proposal_overrides};
  if(approach){
   assert.equal(approach.op,'move_end_effector');
   goal.position_scene_m=approach.position_scene_m;
   goal.tool_z_scene=approach.tool_z_scene;
  }
  row.preview_origin=approach?'before_final_approach':'before_closure';
  const start=performance.now();
  row.prediction=sim.checkGraspFeasibility(goal);
  row.latency_s=(performance.now()-start)/1000;
  row.goal=goal;
  assert.deepEqual(sim.checkGraspFeasibility(goal),row.prediction);
  for(const bad of [{expected_revision:goal.expected_revision+1},{epoch:'invalid'},
   {object_id:'not-authorized'},{open_action_id:'not-authorized'},{close_parameters:{'not-a-parameter':1}}]){
   assert.throws(()=>sim.checkGraspFeasibility({...goal,...bad}));
  }
  assert.deepEqual({state:sim.integrationState(),scheduler:sim.snapshot(),frame:sim.frame(),
   observation:sim.observe(request)},before);
  row.read_only_full_state=true;row.repeat_identical=true;row.invalid_query_rejections=5;
  if(rows.length===0){
   // Low-level trusted host regression: absence of a dynamic step must be explicit unknown.
   const original=JSON.parse(files.get('observation.json'));
   const runtime=Runtime.interactive(files.get('machine-package.json').toString(),files.get('configuration.json').toString(),JSON.stringify(original),
    .002,JSON.stringify(before.scheduler.feedback),()=>{throw Error('must not step');},'{}');
   try{
    const g={...goal,expected_revision:0};
    const fk=()=>JSON.stringify({position:[g.position_scene_m[0],-g.position_scene_m[2],g.position_scene_m[1]],tool_z:[0,0,1]});
    const collision=()=>JSON.stringify({complete:true,contacts:[],robot_bodies:[]});
    const unavailable=JSON.parse(runtime.check_grasp_feasibility(JSON.stringify(original),JSON.stringify(g),fk,collision,undefined));
    assert.equal(unavailable.dynamic.status,'unavailable');
    row.missing_dynamic_capability=unavailable.dynamic;
    for(const change of [
     {...original,scope:{...original.scope,gripper_axes:original.scope.axes}},
     {...original,frame:{...original.frame,translation_m:[1,0,0]}}
    ])assert.throws(()=>runtime.check_grasp_feasibility(JSON.stringify(change),JSON.stringify(g),fk,collision,undefined));
    row.full_trusted_request_enforced=true;
   }finally{runtime.free();}
  }
  if(spec.matched_execution){
   const solved=row.prediction.ik?.targets;
   if(!solved){
    row.actual={status:'not_executed_unknown_ik'};
    row.passed=true;
    throw Error('Unknown IK proposal; no live execution authorized');
   }
   const arm=pkg.actions.find(a=>a.action_id===config.cartesian.action_id);
   const parameters=Object.fromEntries(Object.entries(arm.parameter_axes).map(([p,axis])=>[p,solved[axis]]));
   row.matched_stages=[];
   for(const command of [
    {op:'set_gripper',action:{request_id:'matched-0',epoch:goal.epoch,action_id:goal.open_action_id,parameters:goal.open_parameters}},
    {op:'dispatch',action:{request_id:'matched-1',epoch:goal.epoch,action_id:config.cartesian.action_id,parameters}},
    {op:'set_gripper',action:{request_id:'matched-2',epoch:goal.epoch,action_id:goal.close_action_id,parameters:goal.close_parameters}}
   ]){
    const receipt=run(command);row.matched_stages.push(receipt);
    if(receipt.status!=='completed')break;
   }
   row.actual=row.matched_stages.at(-1);
   const dynamic=row.prediction.dynamic;
   if(dynamic?.status==='predicted_physical_fault'){
    assert.equal(row.actual.status,'faulted');
    const clean=d=>Object.fromEntries(Object.entries(d).filter(([k])=>k!=='request_id'));
    assert.deepEqual(clean(dynamic.stages.at(-1).fault_diagnostic),clean(row.actual.fault_diagnostic));
    row.matched_fault_diagnostic_exact=true;
   }else if(dynamic?.status==='completed_candidate_closure'){
    assert.equal(row.actual.status,'completed');
    row.matched_completed_closure=true;
   }
  }else row.actual=run(close);
  row.actual_diagnostic=sim.faultDiagnostic();
  row.passed=true;
 }catch(error){row.error=error.stack;}
 finally{sim?.dispose();}
 rows.push(row);
 await writeFile(join(output,`${spec.id}.json`),JSON.stringify(row,null,2));
 await writeFile(join(output,'summary.json'),JSON.stringify(rows,null,2));
 console.log(JSON.stringify({id:row.id,passed:row.passed,geometry:row.prediction?.status,
  dynamic:row.prediction?.dynamic?.status,actual:row.actual?.status,latency_s:row.latency_s,error:row.error}));
}
assert(rows.every(r=>r.passed),'WASM experiment assertions failed; preserve all results');
