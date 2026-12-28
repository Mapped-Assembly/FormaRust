// Compile the benchmark against the supplied local wasm-bindgen web package.
import {build} from 'esbuild';
import {gzipSync} from 'node:zlib';
import {readFileSync,writeFileSync} from 'node:fs';
import {resolve} from 'node:path';
import {fileURLToPath} from 'node:url';
const [pkg,out]=process.argv.slice(2);
const root=fileURLToPath(new URL('../../scripts/surface/',import.meta.url));
const read=name=>readFileSync(resolve(root,name),'utf8');
const worker=await build({
  entryPoints:[resolve(root,'worker.js')], alias:{'wasm-binding':resolve(pkg,'forma_wasm.js')},
  bundle:true,write:false,minify:true,format:'iife',define:{'import.meta.url':'location.href'},
});
const values={
  WASM:gzipSync(readFileSync(resolve(pkg,'forma_wasm_bg.wasm'))).toString('base64'),
  WORKER:worker.outputFiles[0].text, APP:read('viewer.js'),
  SUITE:readFileSync(resolve(out,'suite.json'),'utf8'),
};
writeFileSync(resolve(out,'Surface-Bench.html'),read('viewer.html')
  .replace(/@@(\w+)@@/g,(_,key)=>values[key].replaceAll(/<\/script/gi,'<\\/script')));
