/** Exercise the same declared task on native and WASM MuJoCo, including a real collision. */
import assert from 'node:assert/strict';
import {readFile,readdir,mkdtemp,writeFile,rm} from 'node:fs/promises';
import {spawnSync} from 'node:child_process';
import {createHash} from 'node:crypto';
import {tmpdir} from 'node:os';
import {join,resolve} from 'node:path';
import {fileURLToPath} from 'node:url';
import {openRuntime} from '../bindings/browser/index.js';
const root=fileURLToPath(new URL('../',import.meta.url));
const wasm=await readFile(join(root,'bindings/browser/pkg/forma_wasm_bg.wasm'));
const canonical=value=>Array.isArray(value)?value.map(canonical):value&&typeof value==='object'?Object.fromEntries(Object.keys(value).sort().map(k=>[k,canonical(value[k])])):value;
const hash=bytes=>createHash('sha256').update(bytes).digest('hex');
const temp=await mkdtemp(join(tmpdir(),'forma-execution-'));
async function execute(folder,packageName='machine-package.json',taskName='task.json') {
 const files=new Map();
 async function walk(dir=''){for(const f of await readdir(join(folder,dir),{withFileTypes:true})){const path=join(dir,f.name);if(f.isDirectory())await walk(path);else files.set(path,new Uint8Array(await readFile(join(folder,path))));}}
 await walk();
 const native=spawnSync(process.env.FORMA_NATIVE_BIN||join(root,'target/debug/forma-service'),['execute',join(folder,packageName),join(folder,taskName)],{encoding:'utf8'});
 assert(native.stdout, native.stderr);const nativeReport=JSON.parse(native.stdout);
 const sim=await openRuntime(files,packageName,taskName,{module_or_path:wasm});
 let wasmReport;
 try{sim.start();for(let i=0;i<10000&&sim.snapshot().status==='running';i++){try{sim.advance(.02);}catch(error){assert.equal(sim.snapshot().status,'faulted',String(error));}}wasmReport=sim.snapshot();}
 finally{sim.dispose();}
 assert.equal(wasmReport.status,nativeReport.status);
 assert.deepEqual(wasmReport.receipts.map(r=>r.action_id),nativeReport.receipts.map(r=>r.action_id));
 return {native:nativeReport,wasm:wasmReport};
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
 console.log(JSON.stringify({slide:positive,collision:blocked},null,2));
 if(process.argv[2]){const folder=resolve(process.argv[2]);for(const [p,t] of [['machine-package.json','task-grip-margin.json'],['machine-package-lane-b.json','task-lane-b.json']]){const result=await execute(folder,p,t);assert.equal(result.native.status,'completed');assert.equal(result.native.receipts.length,11);console.log(JSON.stringify({package:p,...result}));}}
}finally{await rm(temp,{recursive:true,force:true});}
