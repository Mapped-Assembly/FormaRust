// No inference: same recorded configuration and canonical Rust controller in WASM.
import assert from 'node:assert/strict';
import {readFile,readdir,mkdir,writeFile} from 'node:fs/promises';
import {join} from 'node:path';
import {gunzipSync} from 'node:zlib';
import {openRuntime} from '../bindings/browser/index.js';
const [manifest,output]=process.argv.slice(2),rows=[];
const wasm=await readFile(new URL('../bindings/browser/pkg/forma_wasm_bg.wasm',import.meta.url));
await mkdir(output,{recursive:false});
async function load(folder,prefix='',files=new Map()){
 for(const e of await readdir(join(folder,prefix),{withFileTypes:true})){
  const path=join(prefix,e.name);
  if(e.isDirectory())await load(folder,path,files);
  else files.set(path,await readFile(join(folder,path)));
 }return files;
}
for(const spec of JSON.parse(await readFile(manifest))){
 const row={...spec,host:'wasm',passed:false,trace:[]};let sim;
 try{
  const files=await load(spec.fixture),request=JSON.parse(files.get('observation.json'));
  const config=JSON.parse(files.get('configuration.json')),pkg=JSON.parse(files.get('machine-package.json'));
  const raw=await readFile(spec.session),session=JSON.parse(spec.session.endsWith('.gz')?gunzipSync(raw):raw);
  const timeline=Array.isArray(session.trace)?session.trace.map(e=>({command:e.command,result:e.reply.result,error:e.reply.error})):session.trace.timeline;
   const samples=[];
   sim=await openRuntime(files,'machine-package.json',null,{module_or_path:wasm},
    spec.record_samples?sample=>samples.push(sample):undefined);
  const closeIds=new Set(pkg.actions.filter(a=>a.handler==='grip').map(a=>a.action_id));
  const index=timeline.findIndex(e=>closeIds.has(e.command?.action?.action_id)&&!e.error);
  const invocations=new Map();
  const observe=()=>{request.identity.runtime_revision=sim.snapshot().runtime_revision;return sim.observe(request);};
  function run(original){
   if(!['move_end_effector','set_gripper','dispatch','wait'].includes(original.op))return;
   const cmd=structuredClone(original),revision=sim.snapshot().runtime_revision;
   request.identity.runtime_revision=revision;
   if(cmd.action)cmd.action.expected_revision=revision;
   const prior=invocations.get(cmd.action?.request_id);
   if(prior){assert.deepEqual(original,prior.original);cmd.action=prior.action;}
   else if(cmd.op==='move_end_effector'){
    const solved=sim.checkReachability(request,{position_scene_m:cmd.position_scene_m,tool_z_scene:cmd.tool_z_scene});
    assert(solved.targets,JSON.stringify(solved));
    const def=pkg.actions.find(a=>a.action_id===cmd.action.action_id);
    cmd.action.parameters=Object.fromEntries(Object.entries(def.parameter_axes).map(([p,axis])=>[p,solved.targets[axis]]));
   }
   if(cmd.action)invocations.set(cmd.action.request_id,{original:structuredClone(original),action:structuredClone(cmd.action)});
   let result;
   if(cmd.op==='set_gripper')result=sim.setGripper(cmd.action,request);
   else if(cmd.op==='wait'){
    try{sim.wait(request.identity.epoch,revision,cmd.seconds);}
    catch(error){
     if(sim.snapshot().status!=='faulted')throw error;
     result={status:'faulted',error:String(error),fault_diagnostic:sim.faultDiagnostic()};
    }
    result??={status:sim.snapshot().status};
   }
   else result=sim.dispatch(cmd.action);
   row.trace.push({command:cmd,receipt:result});
   if(sim.snapshot().status!=='faulted')row.trace.at(-1).observation=observe();
   return result;
  }
  for(const e of timeline.slice(0,index))if(e.command&&!e.error)run(e.command);
  if(spec.preclosure_pose){
   const moved=run({op:'move_end_effector',position_scene_m:spec.preclosure_pose,tool_z_scene:null,
    action:{request_id:'negative-pose',epoch:request.identity.epoch,action_id:config.cartesian.action_id,parameters:{}}});
   assert.equal(moved.status,'completed');
  }
  const before=observe(),state=sim.integrationState(),scheduler=sim.snapshot();
  row.preclosure=before;
  const close=timeline[index].command;
  const goal={epoch:request.identity.epoch,expected_revision:sim.snapshot().runtime_revision,
   object_id:spec.object_id,position_scene_m:before.tcp_scene_m,tool_z_scene:null,
   open_action_id:'open_gripper',open_parameters:{},close_action_id:close.action.action_id,
   close_parameters:close.action.parameters,dynamic:true};
   if(!spec.skip_preview){
    row.prediction=sim.checkGraspFeasibility(goal);
    assert.deepEqual(sim.checkGraspFeasibility(goal),row.prediction);
    assert.deepEqual(sim.integrationState(),state);assert.deepEqual(sim.snapshot(),scheduler);
    assert.deepEqual(observe(),before);
    row.preview_read_only=true;row.preview_repeat_identical=true;
   }
  if(spec.matched){
   run({op:'set_gripper',action:{request_id:'match-0',epoch:goal.epoch,action_id:'open_gripper',parameters:{}}});
   const arm=pkg.actions.find(a=>a.action_id===config.cartesian.action_id);
   run({op:'dispatch',action:{request_id:'match-1',epoch:goal.epoch,action_id:arm.action_id,
    parameters:Object.fromEntries(Object.entries(arm.parameter_axes).map(([p,axis])=>[p,row.prediction.ik.targets[axis]]))}});
  }
  row.closure_start=observe();
  const receipt=run(close);
  row.closure=receipt;row.closure_status=receipt.status;
  row.closure_completion=sim.snapshot().receipts.find(r=>r.action_id===receipt.action_id&&r.time_s===receipt.time_s);
  row.closure_duration_s=receipt.time_s-row.closure_start.time_s;
  row.measurements=receipt.closure_measurements;
  if(spec.matched){
   const d=row.prediction.dynamic;
   if(d.status==='completed_candidate_closure')assert.equal(receipt.status,'completed');
   if(d.status==='predicted_physical_fault'){
    assert.equal(receipt.status,'faulted');
    const clean=d=>Object.fromEntries(Object.entries(d).filter(([k])=>k!=='request_id'));
    assert.deepEqual(clean(d.stages.at(-1).fault_diagnostic),clean(receipt.fault_diagnostic));
   }
   if(d.status==='preview_action_not_completed')assert.equal(receipt.status,d.stages.at(-1).status);
   if(d.status!=='preview_budget_exhausted'){
    assert.deepEqual(receipt.closure_measurements,d.stages.at(-1).closure_measurements);
    assert.deepEqual(receipt.contact_control,d.stages.at(-1).contact_control);
    row.matched_measurements_exact=true;
   }
   row.matched_prediction_verified=d.status!=='preview_budget_exhausted';
  }
  Object.assign(row,{lift_status:'not_attempted',lift_success:false,retention_status:'not_attempted',retention_success:false});
   if(receipt.status==='completed'){
    row.postclosure=observe();
    if(spec.generation==='v3'){assert(row.postclosure.grasp_hold);assert.equal(row.postclosure.grasp_hold.stable_grasp_verified,false);}
    if(spec.release_cycle){
     const released=run({op:'set_gripper',action:{request_id:'explicit-release',epoch:goal.epoch,action_id:'open_gripper',parameters:{}}});
     assert.equal(released.status,'completed');assert.equal(observe().grasp_hold,null);
     const regrasp=structuredClone(close);regrasp.action.request_id='explicit-regrasp';
     row.regrasp=run(regrasp);assert.equal(row.regrasp.status,'completed');
     assert.equal(observe().grasp_hold.status,'holding');row.release_regrasp_verified=true;
    }
   const pose=[...observe().tcp_scene_m];pose[1]+=.05;
   const lift=run({op:'move_end_effector',position_scene_m:pose,tool_z_scene:null,
    action:{request_id:'validation-lift',epoch:goal.epoch,action_id:config.cartesian.action_id,parameters:{}}});
   row.lift=lift;row.lift_status=lift.status;
    if(lift.status==='completed'){
     row.postlift=observe();
    const initial=row.closure_start.objects[spec.object_id].body_origin_scene_m[1];
    const rise=observe().objects[spec.object_id].body_origin_scene_m[1]-initial;
    row.lift_rise_m=rise;row.lift_success=rise>=.03;
    row.retention=run({op:'wait',seconds:1.0});
    row.retention_status=row.retention.status==='faulted'?'faulted':'completed';
    if(row.retention_status!=='faulted'){
     const final=observe().objects[spec.object_id].body_origin_scene_m[1]-initial;
     row.retained_rise_m=final;row.retention_success=row.lift_success&&final>=.03&&Math.abs(final-rise)<=.01;
    }
   }
   }else if(receipt.status==='timed_out')row.post_timeout_wait=run({op:'wait',seconds:.2});
   row.execution_duration_s=sim.snapshot().feedback?.time_s-row.closure_start.time_s;
   if(spec.record_samples)await writeFile(join(output,spec.id+'-samples.json'),JSON.stringify(samples));
  row.passed=true;
 }catch(e){row.error=String(e);}
 finally{sim?.dispose();}
 await writeFile(join(output,spec.id+'.json'),JSON.stringify(row));
 delete row.trace;rows.push(row);
 await writeFile(join(output,'summary.json'),JSON.stringify(rows,null,2));
 console.log(JSON.stringify(Object.fromEntries(['id','passed','closure_status','lift_status','lift_success','retention_success','measurements','error'].map(k=>[k,row[k]]))));
}
assert(rows.every(r=>r.passed),'Preserve failed experiment attempts');
