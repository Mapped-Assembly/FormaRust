import assert from 'node:assert/strict';
import {spawnSync} from 'node:child_process';
const run=spawnSync(process.platform==='win32'?'npm.cmd':'npm',['pack','--dry-run','--json'],
 {cwd:new URL('../bindings/browser/',import.meta.url),encoding:'utf8'});
assert.equal(run.status,0,run.stderr);
const files=new Set(JSON.parse(run.stdout)[0].files.map(f=>f.path));
for(const path of ['index.js','integration-state.js','index.d.ts','pkg/forma_wasm.js','pkg/forma_wasm_bg.wasm',
 'pkg/forma_advisory.js','pkg/forma_advisory.d.ts','pkg/forma_advisory_bg.wasm'])
 assert(files.has(path),`Missing installed runtime dependency: ${path}`);
console.log(JSON.stringify({passed:true,files:files.size,integration_state_helper_packaged:true}));
