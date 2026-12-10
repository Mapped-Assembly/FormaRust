/** Both hosts must reject a gripper contract whose candidate body is outside host scope. */
import assert from 'node:assert/strict';
import {readFile,writeFile,mkdtemp,rm} from 'node:fs/promises';
import {spawnSync} from 'node:child_process';
import {tmpdir} from 'node:os';
import {join,resolve} from 'node:path';
import {openRuntime} from '../bindings/browser/index.js';
const [fixture,binary]=process.argv.slice(2).map(p=>resolve(p));
const json=async name=>JSON.parse(await readFile(join(fixture,name),'utf8'));
const config=await json('configuration.json'),request=await json('observation.json');
delete request.scope.bodies.cube;
const files=new Map();
for(const path of new Set(['configuration.json','machine-package.json',...config.artifacts.map(a=>a.path)]))
 files.set(path,await readFile(join(fixture,path)));
files.set('observation.json',new TextEncoder().encode(JSON.stringify(request)));
const wasm=await readFile(new URL('../bindings/browser/pkg/forma_wasm_bg.wasm',import.meta.url));
await assert.rejects(()=>openRuntime(files,'machine-package.json',null,{module_or_path:wasm}),/Bilateral contact participants outside observation scope/);
const temporary=await mkdtemp(join(tmpdir(),'forma-scope-'));
try{
 const observation=join(temporary,'observation.json');
 await writeFile(observation,JSON.stringify(request));
 const result=spawnSync(binary,['interactive',join(fixture,'machine-package.json'),observation],{encoding:'utf8',input:'',timeout:30000});
 assert.notEqual(result.status,0);assert.match(result.stderr,/Bilateral contact participants outside observation scope/);
 assert(!result.stdout.includes('"ready":true'));
 console.log(JSON.stringify({native:'rejected',wasm:'rejected',reason:'contact object outside scope',motion_executed:false}));
}finally{await rm(temporary,{recursive:true,force:true});}
