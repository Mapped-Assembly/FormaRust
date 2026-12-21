// Credential-free matched trials. Every invocation writes an immutable attempt.
import assert from 'node:assert/strict';
import {readFile,readdir,mkdir,writeFile} from 'node:fs/promises';
import {join} from 'node:path';
import {spawn} from 'node:child_process';
import {createInterface} from 'node:readline';
import {openRuntime} from '../bindings/browser/index.js';
const [host,manifest,output,binary]=process.argv.slice(2);
const cases=JSON.parse(await readFile(manifest));
assert.equal(cases.length,13,'P5.4 requires all 13 trajectory cases');
assert.equal(new Set(cases.map(c=>c.id)).size,13,'Duplicate trajectory case');
assert.deepEqual(cases.filter(c=>c.lift).map(c=>c.id).sort(),[
 'carried-payload-collision','held-failure-5101','held-gantry-reference','held-reference-5105',
]);
await mkdir(output,{recursive:false});
async function load(folder,prefix='',files=new Map()){
 for(const e of await readdir(join(folder,prefix),{withFileTypes:true})){
  const path=join(prefix,e.name);
  if(e.isDirectory())await load(folder,path,files);else files.set(path,await readFile(join(folder,path)));
 }return files;
}
const rows=[];
for(const spec of cases){
 const row={id:spec.id,host,spec,passed:false,trace:[]},samples=[];
 let sim,child,call,observe,close;
 try{
   const files=await load(spec.fixture),request=JSON.parse(files.get('observation.json')),config=JSON.parse(files.get('configuration.json')),pkg=JSON.parse(files.get('machine-package.json'));
  if(host==='wasm'){
   sim=await openRuntime(files,'machine-package.json',null,{module_or_path:await readFile(new URL('../bindings/browser/pkg/forma_wasm_bg.wasm',import.meta.url))},f=>samples.push(f));
   observe=async()=>{request.identity.runtime_revision=sim.snapshot().runtime_revision;return sim.observe(request);};
   call=async cmd=>{
    try{
     let result;
     if(cmd.op==='check_trajectory_feasibility')result=sim.checkTrajectoryFeasibility(cmd.goal);
     else if(cmd.op==='plan_trajectory')result=sim.planTrajectory(cmd.goal);
     else if(cmd.op==='observe')result={observation:await observe()};
     else if(cmd.op==='wait'){sim.wait(cmd.epoch,cmd.expected_revision,cmd.seconds);result=sim.snapshot();}
     else if(cmd.op==='set_gripper')result={receipt:sim.setGripper(cmd.action,request)};
     else if(cmd.op==='move_end_effector'){
      const solved=sim.checkReachability(request,{position_scene_m:cmd.position_scene_m,tool_z_scene:cmd.tool_z_scene??null});
      assert(solved.targets,JSON.stringify(solved));
      const def=pkg.actions.find(a=>a.action_id===cmd.action.action_id);
      cmd.action.parameters=Object.fromEntries(Object.entries(def.parameter_axes).map(([p,axis])=>[p,solved.targets[axis]]));
      result={receipt:sim.dispatch(cmd.action)};
     }else result={receipt:sim.dispatch(cmd.action)};
     return {ok:true,result};
    }catch(e){return {ok:false,error:String(e)};}
   };
   close=()=>sim.dispose();
  }else{
   child=spawn(binary,['interactive',join(spec.fixture,'machine-package.json'),join(spec.fixture,'observation.json')]);
   let stderr='';child.stderr.on('data',b=>stderr+=b);
   const lines=createInterface({input:child.stdout})[Symbol.asyncIterator]();
   assert.equal(JSON.parse((await lines.next()).value).ready,true);
   call=async cmd=>{child.stdin.write(JSON.stringify(cmd)+'\n');const next=await lines.next();assert(!next.done,stderr);return JSON.parse(next.value);};
   observe=async()=>{const r=await call({op:'observe'});assert(r.ok,JSON.stringify(r));return r.result.observation;};
   close=()=>child.stdin.end();
  }
  let count=0;
  if(spec.session){
   const recorded=JSON.parse(await readFile(spec.session));
   const timeline=Array.isArray(recorded.trace)?recorded.trace.map(e=>({command:e.command,error:e.reply.error})):recorded.trace.timeline;
   const grip=new Set(pkg.actions.filter(a=>a.handler==='grip').map(a=>a.action_id));
   const end=timeline.findIndex(e=>grip.has(e.command?.action?.action_id)&&!e.error);
   assert(end>=0);
   for(const entry of timeline.slice(0,end+1)){
    if(entry.error||!['dispatch','move_end_effector','set_gripper','wait'].includes(entry.command?.op))continue;
    const cmd=structuredClone(entry.command),obs=await observe();
    if(cmd.action)Object.assign(cmd.action,{epoch:obs.identity.epoch,expected_revision:obs.identity.runtime_revision,request_id:`replay-${count++}`});
    else Object.assign(cmd,{epoch:obs.identity.epoch,expected_revision:obs.identity.runtime_revision});
    const reply=await call(cmd);row.trace.push({command:cmd,reply});
    assert(reply.ok,JSON.stringify(reply));
   }
  }
  async function motion(parameters,op='dispatch',actionId=config.cartesian.action_id){
   const before=await observe();
   const cmd={op,action:{request_id:`trial-${count++}`,epoch:request.identity.epoch,
    expected_revision:before.identity.runtime_revision,action_id:actionId,parameters},record_observations:true};
   const result=await call(cmd);row.trace.push({command:cmd,reply:result});return result;
  }
  for(const parameters of spec.setup??[]){
   const obs=await observe();
   const goal={epoch:obs.identity.epoch,expected_revision:obs.identity.runtime_revision,
    action_id:config.cartesian.action_id,parameters,position_scene_m:null,tool_z_scene:null};
   const prediction=await call({op:'check_trajectory_feasibility',goal});
   assert(prediction.ok&&prediction.result.receipt_status==='completed',JSON.stringify(prediction));
   assert.deepEqual(await observe(),obs);
   const r=await motion(parameters);assert(r.ok&&r.result.receipt.status==='completed',JSON.stringify(r));
   (row.alternative_segments??=[]).push({prediction,actual:r});
  }
  row.before=await observe();
  const state=sim?.integrationState(),scheduler=sim?.snapshot();
  const goal={epoch:request.identity.epoch,expected_revision:row.before.identity.runtime_revision,
   action_id:config.cartesian.action_id,parameters:spec.parameters??{},
   position_scene_m:spec.position_scene_m??null,tool_z_scene:null};
  if(spec.lift)goal.position_scene_m=row.before.tcp_scene_m.map((v,i)=>v+(i===1?0.05:0));
  if(spec.reject==='stale')goal.expected_revision+=1;
  if(spec.reject==='unauthorized')goal.action_id='not-authorized';
  const start=performance.now();
  const prediction=await call({op:'check_trajectory_feasibility',goal});
  row.preview_wall_s=(performance.now()-start)/1000;row.prediction=prediction;
  assert.deepEqual(await call({op:'check_trajectory_feasibility',goal}),prediction);
  if(spec.lift||spec.budget){
   // Evaluate at the exact same observed instant as the matched direct trial.
   // Retain the original direct execution below, even when the plan rejects it.
   const response=await call({op:'plan_trajectory',goal});
   assert(response.ok,JSON.stringify(response.error));
   const plan=response.result;
   await writeFile(join(output,'planner-'+spec.id+'.json'),JSON.stringify({goal,plan}));
   assert.equal(plan.executed,false);
   assert(plan.physics_steps<=30000 && plan.candidates.length<=7);
   assert.equal(plan.physics_steps,plan.candidates.reduce((n,c)=>n+c.physics_steps,0));
   const direct=plan.candidates[0].legs[0];
   assert.equal(direct.status,prediction.result.status);
   assert.equal(direct.physics_steps,prediction.result.physics_steps);
   assert.equal(direct.predicted_grasp_loss,prediction.result.predicted_grasp_loss);
   assert.deepEqual(direct.contacts,prediction.result.contact_changes);
   if(spec.expected_loss||spec.budget){
    assert.notEqual(plan.selected_index,0);
    assert.equal(plan.candidates[0].status,direct.status);
   }
   if(spec.budget)assert.equal(plan.budget_exhausted,true);
   if(plan.status==='plan_found'){
    const chosen=plan.candidates[plan.selected_index];
    assert(chosen.legs.every(l=>l.status==='completed_without_observed_contact_changes'&&!l.predicted_grasp_loss));
    assert.deepEqual(plan.next_action.parameters,chosen.legs[0].parameters);
   }else assert.equal(plan.next_action,null);
   console.log('PLANNER',host,spec.id,'direct',direct.status,'result',plan.status,'steps',plan.physics_steps);
  }
  assert.deepEqual(await observe(),row.before);
  if(sim){assert.deepEqual(sim.integrationState(),state);assert.deepEqual(sim.snapshot(),scheduler);}
  row.nonmutation=true;row.repeat_identical=true;
  if(spec.reject){assert(!prediction.ok);row.passed=true;}
  else{
   assert(prediction.ok,JSON.stringify(prediction));
   const forecast=prediction.result;
   if(spec.budget){
    assert.equal(forecast.status,'preview_budget_exhausted');
    assert.equal(forecast.physics_steps,10000);
    assert.equal(forecast.receipt_status,'unknown');
    assert.equal(forecast.fault_diagnostic,null);
   }else{
    assert.notEqual(forecast.status,'preview_budget_exhausted');
   }
   if(spec.lift){
    assert.equal(row.before.grasp_hold?.status,'holding');
    assert.equal(forecast.holding_at_start,true);
    assert.equal(forecast.receipt_status,'completed');
    assert.equal(forecast.predicted_grasp_loss,spec.expected_loss);
    if(spec.expected_loss)assert.equal(forecast.status,'predicted_grasp_loss');
    if(spec.expected_pair)assert(forecast.contact_changes.some(
     c=>JSON.stringify(c.geometry_pair)===JSON.stringify(spec.expected_pair)
    ),'Expected payload contact was missing');
   }
   if(spec.id==='unreachable-endpoint'){
    assert.equal(forecast.status,'ik_not_established');
    row.actual=await call({op:'move_end_effector',position_scene_m:goal.position_scene_m,tool_z_scene:null,
     action:{request_id:'unreachable-check',epoch:goal.epoch,expected_revision:goal.expected_revision,
      action_id:goal.action_id,parameters:{}}});
    assert(!row.actual.ok);
    assert.deepEqual(await observe(),row.before);
   }else{
    assert(forecast.resolved_parameters,'Missing resolved action for matched execution');
    samples.length=0;
    const started=performance.now();
    row.actual=await motion(prediction.result.resolved_parameters);
    row.actual_wall_s=(performance.now()-started)/1000;
    if(sim){
     row.final_snapshot=sim.snapshot();
     row.actual_fault=sim.faultDiagnostic();
     row.actual_steps=samples.length;
     row.actual_peak_penetration_mm=Math.max(0,...samples.map(s=>s.observations?.max_penetration_mm??0));
     // Compare only the forecast prefix, including any rejected terminal sample.
     assert.equal(Math.min(samples.length,forecast.maximum_physics_steps),forecast.physics_steps);
     for(const change of forecast.contact_changes){
      const key='contact:'+JSON.stringify(change.geometry_pair);
      let peak=0;
      for(let i=0;i<forecast.physics_steps;i++)peak=Math.max(peak,samples[i].observations[key]??0);
      assert(Math.abs(change.peak_sampled_force_n-peak)<=1e-9*Math.max(1,peak),
       `${key} forecast peak ${change.peak_sampled_force_n} N, sampled ${peak} N`);
     }
    }
    const receipt=row.actual.result?.receipt;
    if(receipt?.status!=='faulted')row.after=await observe();
    row.actual_grasp_loss=Boolean(row.after?.grasp_hold?.loss_latched
     ||row.actual.result?.recorded_observations?.some(o=>o.grasp_hold?.loss_latched));
    if(host==='native'&&receipt){
     const dt=Number(files.get('model.xml').toString().match(/timestep=["']([^"']+)/)?.[1]??0.002);
     const sample=receipt.fault_diagnostic?.sample_time_s??receipt.time_s;
     row.actual_steps=Math.round((sample-row.before.time_s)/dt);
     row.actual_step_count_source='elapsed accepted time plus rejected fault sample, divided by model timestep';
    }
    assert(row.actual.ok&&receipt,'Missing execution receipt');
    row.receipt_matches=spec.budget?null:receipt.status===forecast.receipt_status;
    if(prediction.result.status!=='preview_budget_exhausted')assert(row.receipt_matches,JSON.stringify({prediction,actual:row.actual}));
    if(receipt?.status!=='faulted'&&prediction.result.status!=='preview_budget_exhausted')
     assert.equal(row.actual_grasp_loss,prediction.result.predicted_grasp_loss);
    if(prediction.result.status==='predicted_physical_fault')
     assert.equal(receipt?.fault_diagnostic?.code??row.actual_fault?.code,prediction.result.fault_diagnostic.code);
   }
   row.passed=true;
  }
 }catch(e){row.error=String(e);row.stack=e.stack;}
 finally{try{close?.();}catch{}}
 await writeFile(join(output,spec.id+'.json'),JSON.stringify(row,null,2));
 if(samples.length)await writeFile(join(output,spec.id+'-samples.json'),JSON.stringify(samples));
 rows.push(row);console.log(host,spec.id,row.passed,row.prediction?.result?.status,row.error??'');
}
await writeFile(join(output,'summary.json'),JSON.stringify(rows,null,2));
if(rows.some(r=>!r.passed))process.exitCode=1;
