// Build a self-contained document from trusted web bindings and inert design JSON.
import {build} from 'esbuild';
import {gzipSync} from 'node:zlib';
import {createHash} from 'node:crypto';
import {readFileSync,writeFileSync,readdirSync} from 'node:fs';
import {resolve,dirname} from 'node:path';
import {fileURLToPath} from 'node:url';
import {createRequire} from 'node:module';

const [root,input,output,folder]=process.argv.slice(2);
const studio=dirname(fileURLToPath(import.meta.url));
const bundle=async name=>{
  const result=await build({
    entryPoints:[resolve(studio,'workbench/'+name+'.js')],
    alias:{'wasm-binding':resolve(root,'forma_wasm.js')},
    bundle:true,write:false,minify:true,format:'iife',define:{'import.meta.url':'location.href'},
  });
  return result.outputFiles[0].text.replaceAll(/<\/script/gi,'<\\/script');
};
const design=readFileSync(input);
if(design.length>1000000||!Array.isArray(JSON.parse(design).nodes))throw Error('Expected a workbench design under 1 MB');
const wasm=readFileSync(resolve(root,'forma_wasm_bg.wasm'));
const digest=data=>createHash('sha256').update(data).digest('hex');
const license=readFileSync(resolve(dirname(createRequire(import.meta.url).resolve('three')),'../LICENSE'),'utf8');
const examples=[];
if(folder){
  for(const name of readdirSync(folder).filter(n=>n.endsWith('.forma.json')).sort()){
    const file=resolve(folder,name);
    if(file===resolve(input))continue;
    const raw=readFileSync(file);
    if(raw.length>1000000||!Array.isArray(JSON.parse(raw).nodes))throw Error('Invalid example '+name);
    examples.push([name.split('.')[0],raw.toString('utf8')]);
  }
}
const data={
  EXAMPLES:Buffer.from(JSON.stringify(examples)).toString('base64'),
  BINARY:gzipSync(wasm).toString('base64'),
  RECIPE:design.toString('base64'),
  METADATA:JSON.stringify({format:'forma.finish-html/1',mode:'editable-cad',units:'mm',source:digest(design),wasm:digest(wasm)}),
  WORKER:await bundle('export-worker'),APP:await bundle('export-lab'),LICENSE:license,
};
const template=readFileSync(resolve(studio,'workbench/export-lab.html'),'utf8');
writeFileSync(output,template.replace(/@@(\w+)@@/g,(_,name)=>data[name]));
