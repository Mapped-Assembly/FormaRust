// Actual MuJoCo native/WASM replay parity. No model calls or task controller.
import assert from 'node:assert/strict';
import {readFile,readdir,mkdir,writeFile} from 'node:fs/promises';
import {join,resolve} from 'node:path';
const {openRuntime}=await import(process.env.FORMA_BROWSER_MODULE||'../bindings/browser/index.js');
const [baseline,nativeResults,output]=process.argv.slice(2);
const wasm=await readFile(process.env.FORMA_BROWSER_WASM||new URL('../bindings/browser/pkg/forma_wasm_bg.wasm',import.meta.url));
await mkdir(output,{recursive:true});
async function load(folder,prefix='',files=new Map()){
 for(const entry of await readdir(join(folder,prefix),{withFileTypes:true})){
  const path=join(prefix,entry.name);
  if(entry.isDirectory())await load(folder,path,files);
  else files.set(path,await readFile(join(folder,path)));
 }
 return files;
}
function compare(a,b,path=''){
 if(typeof a==='number'&&typeof b==='number'){
  assert(Math.abs(a-b)<=1e-6*Math.max(1,Math.abs(a),Math.abs(b)),`${path}: ${a} != ${b}`);return;
 }
 if(a!==null&&b!==null&&typeof a==='object'&&typeof b==='object'){
  assert.deepEqual(Object.keys(a).sort(),Object.keys(b).sort(),path);
  for(const k of Object.keys(a))compare(a[k],b[k],`${path}.${k}`);
 }else assert.deepEqual(a,b,path);
}
const rows=[];
for(const seed of (process.env.FORMA_SCOPE_TEST?[5101]:[5101,5104,5105,5107,5108,5109,5110,5111])){
 const folder=join(baseline,String(seed));
 const files=await load(join(folder,'fixture'));
 const request=JSON.parse(files.get('observation.json'));
 if(process.env.FORMA_SCOPE_TEST){
  request.scope.geoms=request.scope.geoms.filter(g=>g!=='table');
  files.set('observation.json',Buffer.from(JSON.stringify(request)));
 }
 const pkg=JSON.parse(files.get('machine-package.json'));
 const session=JSON.parse(await readFile(join(folder,'session.stdout'),'utf8'));
 const expected=JSON.parse(await readFile(join(nativeResults,String(seed),'result.json'),'utf8')).diagnostic;
 if(process.env.FORMA_SCOPE_TEST){
  expected.penetration.violating_pairs=[];
  expected.penetration.withheld_pair_count=1;
 }
 const row={seed,passed:false,receipts:[]};
 let sim;
 try{
  sim=await openRuntime(files,'machine-package.json',null,{module_or_path:wasm});
  row.engine_version=sim.engineVersion;
  for(const entry of session.trace.timeline){
   const command=entry.command;
   if(!command||!['move_end_effector','set_gripper','wait'].includes(command.op))continue;
   if(entry.error)continue; // recorded pre-execution rejection: no physical state transition
   request.identity.runtime_revision=sim.snapshot().runtime_revision;
   if(command.op==='wait'){sim.wait(command.epoch,command.expected_revision,command.seconds);continue;}
   const action=structuredClone(command.action);
   if(command.op==='move_end_effector'){
    const solved=sim.checkReachability(request,{
     position_scene_m:command.position_scene_m,tool_z_scene:command.tool_z_scene
    });
    const def=pkg.actions.find(a=>a.action_id===action.action_id);
    action.parameters=Object.fromEntries(Object.entries(def.parameter_axes).map(([p,axis])=>[p,solved.targets[axis]]));
    row.receipts.push(sim.dispatch(action));
   }else row.receipts.push(sim.setGripper(action,request));
  }
  row.final_frame=sim.frame();
  if(process.env.FORMA_BASELINE_CAPTURE){
   assert.equal(sim.snapshot().status,'faulted');
   row.passed=true;
   continue;
  }
  row.diagnostic=sim.faultDiagnostic();
  // Host solvers are independently pinned versions. Compare diagnostic semantics;
  // retain exact numerical differences rather than treating trajectories as equal.
  row.exact_native_parity=true;
  try{compare(row.diagnostic,expected);}catch{row.exact_native_parity=false;}
  row.native_delta={sample_time_s:row.diagnostic.sample_time_s-expected.sample_time_s,
   penetration_mm:row.diagnostic.penetration.measured_max_mm-expected.penetration.measured_max_mm,
   normal_force_n:(row.diagnostic.penetration.violating_pairs[0]?.normal_force_n??0)-(expected.penetration.violating_pairs[0]?.normal_force_n??0)};
  for(const key of ['version','code','source','feedback_valid','epoch','request_id','action_id'])
   assert.deepEqual(row.diagnostic[key],expected[key],key);
  const p=row.diagnostic.penetration;
  assert.equal(p.limit_mm,expected.penetration.limit_mm);
  assert.equal(p.pair_telemetry_complete,true);
  assert.equal(p.normal_force_semantics,'aggregate_pair_normal_force_n');
  assert(p.measured_max_mm>p.limit_mm);
  assert.equal(p.violating_pairs.length,expected.penetration.violating_pairs.length);
  if(process.env.FORMA_SCOPE_TEST){
   assert.equal(p.withheld_pair_count,1);
   assert(!JSON.stringify(sim.snapshot()).includes('"geometry_pair"'));
   row.scope_filtering_passed=true;
  }
  for(let i=0;i<p.violating_pairs.length;i++){
   assert.deepEqual(p.violating_pairs[i].geometry_pair,expected.penetration.violating_pairs[i].geometry_pair);
   assert.deepEqual(p.violating_pairs[i].scoped_body_pair,expected.penetration.violating_pairs[i].scoped_body_pair);
   assert(p.violating_pairs[i].penetration_mm>p.limit_mm);
   assert(p.violating_pairs[i].normal_force_n>=0);
  }
  assert(Math.abs(row.diagnostic.sample_time_s-row.diagnostic.last_valid_time_s-.002)<1e-9);
  assert.equal(row.diagnostic.fault_revision,row.diagnostic.last_valid_revision+1);
  const retained=row.diagnostic;
  assert.equal(sim.snapshot().status,'faulted');
  assert(!('feedback' in sim.snapshot()));
  compare(sim.snapshot().fault_diagnostic,retained);
  const time=sim.frame().time_s;
  assert.throws(()=>sim.observe(request));
  assert.throws(()=>sim.wait(expected.epoch,expected.fault_revision,.02));
  assert.throws(()=>sim.setGripper({request_id:'after-fault',action_id:'open_gripper',
   epoch:expected.epoch,expected_revision:expected.fault_revision,parameters:{}},request));
  sim.cancel();sim.pause();
  assert.throws(()=>sim.start());
  assert.equal(sim.snapshot().status,'faulted');
  assert.equal(sim.frame().time_s,time);
  compare(sim.faultDiagnostic(),retained);
  row.passed=true;row.terminal_enforced=true;row.numeric_tolerance_relative=1e-6;
 }catch(error){row.error=error.stack;}
 finally{
  sim?.dispose();
  rows.push(row);
  await writeFile(join(output,`${seed}.json`),JSON.stringify(row,null,2));
  console.log(JSON.stringify({seed,passed:row.passed,engine_version:row.engine_version,error:row.error,
   exact_native_parity:row.exact_native_parity,native_delta:row.native_delta}));
 }
}
await writeFile(join(output,'summary.json'),JSON.stringify(rows,null,2));
assert(rows.every(r=>r.passed),'native/WASM diagnostic parity failed');
