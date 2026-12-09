/** Exercise the same declared task on native and WASM MuJoCo, including a real collision. */
import assert from 'node:assert/strict';
import {readFile,readdir,mkdtemp,writeFile,rm} from 'node:fs/promises';
import {spawnSync,spawn} from 'node:child_process';
import {createInterface} from 'node:readline';
import {createHash} from 'node:crypto';
import {tmpdir} from 'node:os';
import {join,resolve} from 'node:path';
import {fileURLToPath,pathToFileURL} from 'node:url';
const root=process.env.FORMA_INSTALLED_BUNDLE?resolve(process.env.FORMA_INSTALLED_BUNDLE):fileURLToPath(new URL('../',import.meta.url));
const runtime=join(root,process.env.FORMA_INSTALLED_BUNDLE?'runtime':'bindings/browser');
const {openRuntime}=await import(pathToFileURL(join(runtime,'index.js')));
const wasm=await readFile(join(runtime,'pkg/forma_wasm_bg.wasm'));
const canonical=value=>Array.isArray(value)?value.map(canonical):value&&typeof value==='object'?Object.fromEntries(Object.keys(value).sort().map(k=>[k,canonical(value[k])])):value;
const hash=bytes=>createHash('sha256').update(bytes).digest('hex');
const temp=await mkdtemp(join(tmpdir(),'forma-execution-'));
const evidence={};
let browser,page;
const requests=[],errors=[];
if(process.env.FORMA_BROWSER_URL){
 const {chromium}=await import(process.env.FORMA_PLAYWRIGHT_MODULE||'@playwright/test');
 browser=await chromium.launch({headless:true,args:['--no-sandbox','--use-angle=swiftshader','--enable-unsafe-swiftshader']});
 page=await browser.newPage({viewport:{width:1100,height:760}});
 page.on('pageerror',error=>errors.push(error.message));
 page.on('request',request=>requests.push(request.url()));
 await page.route('**/*',route=>new URL(route.request().url()).origin===new URL(process.env.FORMA_BROWSER_URL).origin?route.continue():route.abort());
}
async function execute(folder,packageName='machine-package.json',taskName='task.json') {
 const files=new Map();
 async function walk(dir=''){for(const f of await readdir(join(folder,dir),{withFileTypes:true})){const path=join(dir,f.name);if(f.isDirectory())await walk(path);else files.set(path,new Uint8Array(await readFile(join(folder,path))));}}
 await walk();
 const env={...process.env};if(process.env.FORMA_INSTALLED_BUNDLE)delete env.LD_LIBRARY_PATH;
 const native=spawnSync(process.env.FORMA_NATIVE_BIN||join(root,process.env.FORMA_INSTALLED_BUNDLE?'bin/forma-service'+(process.platform==='win32'?'.exe':''):'target/debug/forma-service'),['execute',join(folder,packageName),join(folder,taskName)],{encoding:'utf8',env,cwd:temp});
 assert(native.stdout, native.stderr);const nativeReport=JSON.parse(native.stdout);
 const sim=await openRuntime(files,packageName,taskName,{module_or_path:wasm});
 let wasmReport;
 try{sim.start();for(let i=0;i<10000&&sim.snapshot().status==='running';i++){try{sim.advance(.02);}catch(error){assert.equal(sim.snapshot().status,'faulted',String(error));}}wasmReport={...sim.snapshot(),engine_version:sim.engineVersion};}
 finally{sim.dispose();}
 assert.equal(wasmReport.status,nativeReport.status);
 assert.deepEqual(wasmReport.receipts.map(r=>r.action_id),nativeReport.receipts.map(r=>r.action_id));
 for(let i=0;i<nativeReport.receipts.length;i++){
  for(const [axis,value] of Object.entries(nativeReport.receipts[i].positions))
   assert(Math.abs(wasmReport.receipts[i].positions[axis]-value)<.2,`Receipt ${i}, ${axis}: native/WASM disagreement`);
  assert.deepEqual(Object.keys(wasmReport.receipts[i].observations).sort(),Object.keys(nativeReport.receipts[i].observations).sort());
 }
 let browserReport;
 if(page){
  await page.goto(new URL('/?runtime=wasm',process.env.FORMA_BROWSER_URL).href);
  await page.getByLabel('Package filename').fill(packageName);
  await page.getByLabel('Task filename').fill(taskName);
  await page.getByLabel('Package folder').setInputFiles(folder);
  await page.getByRole('button',{name:'Run',exact:true}).click({timeout:60000});
  await page.waitForFunction(()=>['completed','faulted'].includes(JSON.parse(document.querySelector('[data-testid="execution-snapshot"]')?.textContent||'{}').status),null,{timeout:60000});
  browserReport=JSON.parse(await page.getByTestId('execution-snapshot').textContent());
  if(process.env.FORMA_EXECUTION_EVIDENCE){
   await writeFile(join(process.env.FORMA_EXECUTION_EVIDENCE,`${requests.length}-reports.json`),JSON.stringify({native:nativeReport,wasm:wasmReport,browser:browserReport},null,2));
   await page.screenshot({path:join(process.env.FORMA_EXECUTION_EVIDENCE,`${requests.length}-${browserReport.status}.png`)});
  }
  assert.equal(browserReport.status,nativeReport.status);
  assert.deepEqual(browserReport.receipts.map(r=>r.action_id),nativeReport.receipts.map(r=>r.action_id));
  for(let i=0;i<nativeReport.receipts.length;i++){
   assert.equal(browserReport.receipts[i].status,nativeReport.receipts[i].status);
   assert.deepEqual(Object.keys(browserReport.receipts[i].observations).sort(),Object.keys(nativeReport.receipts[i].observations).sort());
   for(const [axis,value] of Object.entries(nativeReport.receipts[i].positions))
    assert(Math.abs(browserReport.receipts[i].positions[axis]-value)<.2,`Browser receipt ${i}, ${axis}`);
  }
  // MuJoCo 3.3.7 (native) and the existing 4.1.0 WASM engine have different
  // contact equilibria. Faulted runs must satisfy the fixture's rejection
  // bounds below, not an invented successful-position tolerance.
  if(nativeReport.status==='completed'){
   for(const [axis,value] of Object.entries(nativeReport.feedback.positions))
    assert(Math.abs(browserReport.feedback.positions[axis]-value)<.2,`Browser physical mismatch: ${axis}: ${browserReport.feedback.positions[axis]} vs ${value}`);
  }else assert.equal(browserReport.error?.replace(/^Error: /,''),nativeReport.error);
 }
 return {native:nativeReport,wasm:wasmReport,...browserReport?{browser:browserReport}:{}};
}
try {
 const fixture=join(root,'fixtures/runtime-slide');
 const positive=await execute(fixture);assert.equal(positive.native.status,'completed');assert.equal(positive.native.receipts.length,1);
 for(const r of Object.values(positive))assert(Math.abs(r.feedback.positions.slide-40)<.1);
 // The stage starts 10 mm from a fixed wall. A 40 mm command must not teleport through it.
 const config=JSON.parse(await readFile(join(fixture,'configuration.json')));
 const pkg=JSON.parse(await readFile(join(fixture,'machine-package.json')));
 const task=JSON.parse(await readFile(join(fixture,'task.json')));
 const xml=(await readFile(join(fixture,'model.xml'),'utf8')).replace('<worldbody>','<worldbody><geom name="wall" type="box" pos=".07 0 .2" size=".01 .1 .1"/>');
 config.artifacts[0].sha256=hash(xml);
 const pin=hash(JSON.stringify(canonical(config)));pkg.adapter.configuration_sha256=pin;task.configuration_sha256=pin;
 for(const [name,data] of Object.entries({'configuration.json':config,'machine-package.json':pkg,'task.json':task}))await writeFile(join(temp,name),JSON.stringify(data));
 await writeFile(join(temp,'model.xml'),xml);
 const blocked=await execute(temp);assert.equal(blocked.native.status,'faulted');
 for(const r of Object.values(blocked)){assert.equal(r.receipts.length,0);assert(r.feedback.positions.slide<12);assert(r.feedback.observations.max_penetration_mm>0);}
 Object.assign(evidence,{slide:positive,collision:blocked});
 // Independent multi-axis cell: separate rotary and linear bodies, no slide fixture reuse.
 const cell=join(temp,'indexing-cell');
 const {mkdir}=await import('node:fs/promises');
 await mkdir(cell);
 const model='<mujoco><compiler angle="radian"/><option timestep="0.002"/><worldbody><body name="index_table" pos="0 0 .3"><joint name="turn" type="hinge" axis="0 0 1" range="-1.57 1.57"/><geom name="table" type="box" size=".08 .04 .02" mass="1"/></body><body name="transfer" pos=".5 0 .3"><joint name="feed" type="slide" axis="0 1 0" range="0 .15"/><geom name="carriage" type="box" size=".04 .04 .02" mass="1"/></body></worldbody><actuator><position name="turn_motor" joint="turn" kp="20" kv="1" ctrllimited="true" ctrlrange="-1.57 1.57"/><position name="feed_motor" joint="feed" kp="1000" kv="40" ctrllimited="true" ctrlrange="0 .15"/></actuator></mujoco>';
 const definition={machine_id:'indexing-cell',axes:[
  {axis_id:'azimuth',label:'Index angle',unit:'degree',minimum:-80,maximum:80,neutral:0,max_rate:60},
  {axis_id:'feed',label:'Transfer',unit:'mm',minimum:0,maximum:150,neutral:0,max_rate:100}
 ]};
 const cellConfig={format:'forma.mujoco-joints',version:1,definition,model:'model.xml',artifacts:[{path:'model.xml',sha256:hash(model)}],bindings:{azimuth:{joint:'turn',actuator:'turn_motor',control:'position'},feed:{joint:'feed',actuator:'feed_motor',control:'position'}},physical_limits:null};
 const cellPin=hash(JSON.stringify(canonical(cellConfig)));
 const action=(action_id,targets,conditions=[])=>({action_id,handler:'move',parameters:{},parameter_axes:{},targets,rates:{azimuth:60,feed:100},tool_parameters:[],completion:{source:'simulated',positions:true,tolerance:.2,conditions,dwell_s:.1,timeout_s:4}});
 const cellPackage={format:'forma.machine-package',version:1,definition,adapter:{configuration_sha256:cellPin},actions:[
  action('index',{azimuth:45}),
  action('transfer',{feed:70},[{observation:'body:transfer:y_mm',operator:'gte',value:69}]),
  action('return',{azimuth:-30,feed:0})
 ]};
 const cellTask={format:'forma.native-runtime-task',version:1,machine_id:definition.machine_id,configuration_sha256:cellPin,actions:['index','transfer','return'].map(action_id=>({action_id,parameters:{}}))};
 for(const [name,data] of Object.entries({'configuration.json':cellConfig,'machine-package.json':cellPackage,'task.json':cellTask}))await writeFile(join(cell,name),JSON.stringify(data));
 await writeFile(join(cell,'model.xml'),model);
 const indexed=await execute(cell);
 for(const report of Object.values(indexed)){
  assert.equal(report.status,'completed');
  assert.deepEqual(report.receipts.map(r=>r.action_id),['index','transfer','return']);
  assert(Math.abs(report.receipts[0].positions.azimuth-45)<=.2);
  assert(Math.abs(report.receipts[0].positions.feed)<=.2);
  assert(Math.abs(report.receipts[1].positions.azimuth-45)<=.2);
  assert(report.receipts[1].observations['body:transfer:y_mm']>=69);
  assert(Math.abs(report.feedback.positions.azimuth+30)<=.2);
  assert(Math.abs(report.feedback.positions.feed)<=.2);
 }
 // Impossible observation: the subsequent action must never execute.
 cellPackage.actions[1].completion.conditions[0].value=200;
 await writeFile(join(cell,'machine-package.json'),JSON.stringify(cellPackage));
 const gated=await execute(cell);
 for(const report of Object.values(gated)){
  assert.equal(report.status,'faulted');
  assert.deepEqual(report.receipts.map(r=>r.action_id),['index']);
  assert(Math.abs(report.feedback.positions.azimuth-45)<=.2);
  assert(report.feedback.observations['body:transfer:y_mm']<200);
 }
 Object.assign(evidence,{indexingCell:indexed,impossibleFeedback:gated});
 if(process.argv[2]){const folder=resolve(process.argv[2]);for(const [p,t] of [['machine-package.json','task-grip-margin.json'],['machine-package-lane-b.json','task-lane-b.json']]){const result=await execute(folder,p,t);assert.equal(result.native.status,'completed');assert.equal(result.native.receipts.length,11);console.log(JSON.stringify({package:p,...result}));}}
 if(page){
  assert.deepEqual(errors,[]);
  assert(requests.some(url=>url.includes('.wasm')),'Browser did not load packaged WASM');
  assert(!requests.some(url=>url.includes('/v1/')||url.includes('/api/')),'Physical task unexpectedly used an HTTP runtime');
 }
 // P2: exercise the public observation boundary against real, moving MuJoCo
 // bodies, a named TCP and a sustained physical contact. No mock Feedback.
 // The installed-bundle consumer may be an older release without this API.
 if(!process.env.FORMA_INSTALLED_BUNDLE){
  const folder=join(temp,'observation-cell');
  await mkdir(folder);
  const xml='<mujoco><option timestep="0.002"/><worldbody><geom name="floor" type="plane" size="2 2 .1"/><body name="stage" pos="0 0 .2"><joint name="slide" type="slide" axis="1 0 0" range="0 .2"/><geom name="stage_geom" type="box" size=".05 .05 .02" mass="1"/><site name="tcp" pos=".01 0 .03"/></body><body name="payload" pos=".5 0 .05"><freejoint/><geom name="payload_geom" type="box" size=".05 .05 .05" mass=".1"/></body><body name="hidden" pos="1 0 .1"><geom name="hidden_geom" type="box" size=".02 .02 .02"/></body></worldbody><actuator><position name="drive" joint="slide" kp="1000" kv="40" ctrllimited="true" ctrlrange="0 .2"/></actuator></mujoco>';
  const configuration={format:'forma.mujoco-joints',version:1,definition:{machine_id:'observation-cell',axes:[{axis_id:'slide',unit:'mm',minimum:0,maximum:200,neutral:0,max_rate:100}]},model:'model.xml',artifacts:[{path:'model.xml',sha256:hash(xml)}],bindings:{slide:{joint:'slide',actuator:'drive',control:'position'}},physical_limits:null};
  const pin=hash(JSON.stringify(canonical(configuration)));
  const pkg={format:'forma.machine-package',version:1,definition:configuration.definition,adapter:{configuration_sha256:pin},actions:[{action_id:'translate',handler:'move',parameters:{},parameter_axes:{},targets:{slide:40},rates:{slide:100},tool_parameters:[],completion:{source:'simulated',positions:true,tolerance:.1,conditions:[],dwell_s:.2,timeout_s:4}}]};
  const task={format:'forma.native-runtime-task',version:1,machine_id:'observation-cell',configuration_sha256:pin,actions:[{action_id:'translate',parameters:{}}]};
  const asset=(id,dimensions_xyz_m)=>({id,source_digest:hash(id),dimensions_xyz_m,project_revision:null});
  const instance=(id,asset_id)=>({id,name:id,asset_id,cloud_version_id:null,parent_id:null,transform:{translation_m:[0,0,0],rotation_xyz_deg:[0,0,0]},visible:true});
  const scene={schema_version:'0.1.0',id:'observation-cell',revision:0,coordinates:{units:'m',up_axis:'Y',handedness:'right'},room_width_depth_height_m:[3,3,3],assets:[asset('stage-asset',[.1,.1,.04]),asset('payload-asset',[.1,.1,.1]),asset('hidden-asset',[.04,.04,.04])],instances:[instance('stage-object','stage-asset'),instance('payload-object','payload-asset'),instance('hidden-object','hidden-asset')],regions:[],source_oi:null};
  const request={scene,identity:{epoch:'e2e-fixture',runtime_revision:0,scene_revision:0,configuration_sha256:pin},frame:{model_frame:'mujoco-world',scene_frame:'scene-world',rotation:[[1,0,0],[0,0,1],[0,-1,0]],translation_m:[0,0,0]},scope:{bodies:{'stage-object':'stage','payload-object':'payload'},axes:['slide'],geoms:['floor','payload_geom','stage_geom'],tcp_site:'tcp',gripper_axes:[]}};
  const files=new Map();
  for(const [name,value] of Object.entries({'configuration.json':configuration,'machine-package.json':pkg,'task.json':task,'observation.json':request})){
   const bytes=Buffer.from(JSON.stringify(value));files.set(name,bytes);await writeFile(join(folder,name),bytes);
  }
  files.set('model.xml',Buffer.from(xml));await writeFile(join(folder,'model.xml'),xml);
  const native=spawnSync(process.env.FORMA_NATIVE_BIN||join(root,'target/debug/forma-service'),['execute',join(folder,'machine-package.json'),join(folder,'task.json'),join(folder,'observation.json')],{encoding:'utf8',env:process.env,cwd:temp});
  assert.equal(native.status,0,native.stderr);const report=JSON.parse(native.stdout);assert.equal(report.status,'completed');
  const sim=await openRuntime(files,'machine-package.json','task.json',{module_or_path:wasm});
  let initial,final,wasmReport;
  try{
   initial=sim.observe(request);assert.equal(initial.time_s,0);
   sim.start();for(let i=0;i<10000&&sim.snapshot().status==='running';i++)sim.advance(.02);
   wasmReport=sim.snapshot();assert.equal(wasmReport.status,'completed');
   final=sim.observe({...request,identity:{...request.identity,runtime_revision:1}});
   assert.equal(sim.snapshot().feedback.time_s,final.time_s,'Read must not step physics');
   assert.throws(()=>sim.observe({...request,identity:{...request.identity,configuration_sha256:'0'.repeat(64)}}));
  }finally{sim.dispose();}
  for(const [label,obs,feedback] of [['native',report.observation,report.feedback],['wasm',final,wasmReport.feedback]]){
   assert(obs,label);assert.equal(obs.source,'simulated_feedback');assert.equal(obs.time_s,feedback.time_s);
   assert(Math.abs(obs.axes.slide.position-40)<.1,label);
   assert(Math.abs(obs.objects['stage-object'].body_origin_scene_m[0]-.04)<.0001,label);
   assert(Math.abs(obs.tcp_scene_m[0]-.05)<.0001,label);
   assert(Math.abs(obs.tcp_scene_m[1]-.23)<.0001,label);
   assert(Math.abs(Math.abs(obs.tcp_rotation_scene_xyzw[0])-Math.SQRT1_2)<1e-6,label);
   assert(!('hidden-object' in obs.objects),label);
   assert(!('hidden_geom' in obs.normal_force_n),label);
   const contact=obs.contact_pairs.findIndex(pair=>pair.includes('floor')&&pair.includes('payload_geom'));
   assert(contact>=0,label+' missing real floor contact');assert(obs.contact_pair_force_n[contact]>0,label);
   assert.equal(obs.grasped_object,null,label);assert.deepEqual(obs.capabilities.motion_tools,[]);
  }
  assert(Math.abs(initial.tcp_scene_m[0]-.01)<1e-6);
  assert(final.time_s>initial.time_s);
  evidence.embodiedObservation={native:report.observation,wasmInitial:initial,wasmFinal:final};
  // P3: use the same native MuJoCo instance for successive parameterized actions.
  // These are test-client decisions, not model-selected actions.
  configuration.interactive_actions=['joint_target','impossible'];
  const interactivePin=hash(JSON.stringify(canonical(configuration)));
  pkg.adapter.configuration_sha256=interactivePin;
  pkg.actions=[
   {...pkg.actions[0],action_id:'joint_target',parameters:{target:{minimum:0,maximum:200}},parameter_axes:{target:'slide'},targets:{}},
   {...pkg.actions[0],action_id:'impossible',parameters:{target:{minimum:0,maximum:200}},parameter_axes:{target:'slide'},targets:{},completion:{...pkg.actions[0].completion,conditions:[{observation:'body:stage:x_mm',operator:'gte',value:1000}],timeout_s:1}}
  ];
  request.identity.configuration_sha256=interactivePin;
  for(const [name,value] of Object.entries({'configuration.json':configuration,'machine-package.json':pkg,'observation.json':request}))await writeFile(join(folder,name),JSON.stringify(value));
  const child=spawn(process.env.FORMA_NATIVE_BIN||join(root,'target/debug/forma-service'),['interactive',join(folder,'machine-package.json'),join(folder,'observation.json')],{stdio:['pipe','pipe','inherit'],env:process.env});
  const lines=createInterface({input:child.stdout})[Symbol.asyncIterator]();
  const next=async()=>{const line=await lines.next();assert(!line.done,'Interactive process exited');return JSON.parse(line.value);};
  const protocol=[];
  const send=async command=>{
   child.stdin.write(JSON.stringify(command)+'\n');
   let timer;
   try{
    const response=await Promise.race([next(),new Promise((_,reject)=>{timer=setTimeout(()=>reject(new Error('Interactive response deadline exceeded')),30000);})]);
    protocol.push({command,response});return response;
   }finally{clearTimeout(timer);}
  };
  const call=async command=>{const reply=await send(command);assert(reply.ok,reply.error);return reply.result;};
  const trace=[];
  try{
   assert((await next()).ready);
   const before=await call({op:'observe'});
   const command=(id,revision,target,action_id='joint_target')=>({op:'dispatch',action:{request_id:id,epoch:request.identity.epoch,expected_revision:revision,action_id,parameters:{target}}});
   assert.equal(before.observation.time_s,0);
   const invalid=await send(command('invalid',0,201));assert.equal(invalid.ok,false);
   assert.equal((await send(command('negative',0,-1))).ok,false);
   const wrongEpoch=command('wrong-epoch',0,40);wrongEpoch.action.epoch='stale-epoch';
   assert.equal((await send(wrongEpoch)).ok,false);
   assert.equal((await send(command('unknown-action',0,40,'unregistered'))).ok,false);
   assert.deepEqual(await call({op:'observe'}),before,'Rejected requests changed physical state');
   const first=command('first',0,40);
   const a=await call(first);assert.equal(a.receipt.status,'completed');
   const after=await call({op:'observe'});
   assert(Math.abs(after.observation.axes.slide.position-40)<.1);
   assert(Math.abs(after.observation.tcp_scene_m[0]-.05)<.0001);
   assert(after.observation.time_s>=.4,'40 mm commanded travel bypassed 100 mm/s rate');
   const retry=await call(first);assert.deepEqual(retry,a);
   assert.equal((await send(command('first',0,50))).ok,false,'Changed duplicate must be rejected');
   assert.equal((await send(command('stale',0,60))).ok,false);
   assert.equal((await call({op:'observe'})).observation.time_s,after.observation.time_s);
   const b=await call(command('second',after.observation.identity.runtime_revision,63));
   assert.equal(b.receipt.status,'completed');
   const second=await call({op:'observe'});
   assert(second.observation.time_s>after.observation.time_s);
   assert(second.observation.time_s-after.observation.time_s>=.23-1e-8);
   assert(Math.abs(second.observation.axes.slide.position-63)<.1);
   const failed=await call(command('impossible',second.observation.identity.runtime_revision,80,'impossible'));
   assert.equal(failed.receipt.status,'timed_out');
   const failedObservation=await call({op:'observe'});
   assert(failedObservation.observation.time_s>second.observation.time_s);
   const recovery=await call(command('recovery',failedObservation.observation.identity.runtime_revision,20));
   assert.equal(recovery.receipt.status,'completed');
   const recovered=await call({op:'observe'});
   assert(Math.abs(recovered.observation.axes.slide.position-20)<.1);
   assert(recovered.observation.time_s>failedObservation.observation.time_s);
   for(const result of [a,b,failed,recovery]){
    assert.equal(result.feedback_valid,true);
    assert(result.feedback.positions.slide>=0&&result.feedback.positions.slide<=200);
    for(const [position,minimum,maximum,unit] of result.feedback.joints)assert(position>=minimum-.5*unit&&position<=maximum+.5*unit);
   }
   await call({op:'cancel'});
   assert.equal((await send(command('cancelled',recovered.observation.identity.runtime_revision+1,30))).ok,false);
   trace.push(before,a,after,b,second,failed,failedObservation,recovery,recovered);
  }finally{child.stdin.end();child.kill();}
  const badRate=structuredClone(pkg);badRate.actions[0].rates.slide=101;
  await writeFile(join(folder,'bad-rate.json'),JSON.stringify(badRate));
  const rateRejection=spawnSync(process.env.FORMA_NATIVE_BIN||join(root,'target/debug/forma-service'),['interactive',join(folder,'bad-rate.json'),join(folder,'observation.json')],{encoding:'utf8',env:process.env,input:'',timeout:30000});
  assert.notEqual(rateRejection.status,0);assert.match(rateRejection.stderr,/rate exceeds axis limits/);
  evidence.interactiveActions=trace;
  if(process.env.FORMA_EXECUTION_EVIDENCE){
   const liveFolder=join(process.env.FORMA_EXECUTION_EVIDENCE,'interactive-cell');await mkdir(liveFolder,{recursive:true});
   for(const name of ['model.xml','configuration.json','machine-package.json','observation.json'])await writeFile(join(liveFolder,name),await readFile(join(folder,name)));
  }
  if(process.env.FORMA_EXECUTION_EVIDENCE)await writeFile(join(process.env.FORMA_EXECUTION_EVIDENCE,'interactive-actions.json'),JSON.stringify(trace,null,2));
  if(process.env.FORMA_EXECUTION_EVIDENCE)await writeFile(join(process.env.FORMA_EXECUTION_EVIDENCE,'interactive-protocol.json'),JSON.stringify({protocol,invalidRate:{exit_code:rateRejection.status,stderr:rateRejection.stderr}},null,2));
  if(process.env.FORMA_EXECUTION_EVIDENCE)await writeFile(join(process.env.FORMA_EXECUTION_EVIDENCE,'embodied-observation.json'),JSON.stringify(evidence.embodiedObservation,null,2));
 }
 console.log(JSON.stringify(evidence,null,2));
}finally{await browser?.close();await rm(temp,{recursive:true,force:true});}
