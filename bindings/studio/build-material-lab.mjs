// Package the same offline binding and inspector renderer into a portable comparison.
import {build} from 'esbuild';
import {gzipSync} from 'node:zlib';
import {readFileSync,writeFileSync} from 'node:fs';
import {resolve} from 'node:path';
import {fileURLToPath} from 'node:url';
const studio=fileURLToPath(new URL('.',import.meta.url));
const lab=process.argv[4]==='wear'?'wear-lab':'material-lab';
const root=resolve(process.argv[2]||'bindings/browser/pkg');
const {outputFiles:[app]}=await build({
  entryPoints:[resolve(studio,'workbench/'+lab+'.js')],
  alias:{'wasm-binding':resolve(root,'forma_wasm.js')},
  bundle:true,write:false,minify:true,format:'iife',define:{'import.meta.url':'location.href'},
});
const wasm=gzipSync(readFileSync(resolve(root,'forma_wasm_bg.wasm')),{level:4});
const template=readFileSync(resolve(studio,'workbench/'+lab+'.html'),'utf8');
writeFileSync(process.argv[3]||'target/Finish-Study.html',template
  .replace('WASM_DATA',wasm.toString('base64'))
  .replace('APP_CONTENT',()=>app.text.replaceAll('</script','<\\/script')));
