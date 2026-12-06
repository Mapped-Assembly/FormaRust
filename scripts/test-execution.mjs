/** Exercise the same declared task on native and WASM MuJoCo, including a real collision. */
import assert from 'node:assert/strict';
import {readFile,readdir,mkdtemp,writeFile,rm} from 'node:fs/promises';
import {spawnSync} from 'node:child_process';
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
 console.log(JSON.stringify(evidence,null,2));
}finally{await browser?.close();await rm(temp,{recursive:true,force:true});}
