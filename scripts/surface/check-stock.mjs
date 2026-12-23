// Optional #191 integration check. Only the intact extrusion owns the finish.
import assert from 'node:assert/strict';
import {readFileSync,writeFileSync} from 'node:fs';
import {resolve} from 'node:path';
const [pkg,folder]=process.argv.slice(2);
const js=readFileSync(resolve(pkg,'forma_wasm.js')).toString('base64');
const {default:init,CadDocument}=await import('data:text/javascript;base64,'+js);
await init({module_or_path:readFileSync(resolve(pkg,'forma_wasm_bg.wasm'))});
for(const c of JSON.parse(readFileSync(resolve(folder,'suite.json')))){
  const doc=new CadDocument();
  try{
    doc.edit(0,JSON.stringify({op:'load',nodes:c.nodes}),false);
    const bake=()=>doc.finish_glb(c.owner,'grain',c.size,3*1024*1024);
    if(!c.detail){
      assert.throws(bake,/planar|curved|sheet|affine|flat/i);
      console.log(c.key,'non-planar chart rejected');
      continue;
    }
    const bytes=bake();
    const header=new DataView(bytes.buffer);
    assert.equal(header.getUint32(8,true),bytes.length);
    const manifest=JSON.parse(new TextDecoder().decode(bytes.slice(20,20+header.getUint32(12,true))));
    assert.equal(manifest.images.length,3);
    assert.ok(manifest.images.every(x=>x.mimeType==='image/png'&&x.uri===undefined));
    assert.deepEqual(manifest.meshes[0].primitives.map(p=>p.material),[0,1]);
    assert.equal(manifest.materials[0].normalTexture.index,2);
    assert.ok(manifest.meshes[0].primitives[0].attributes.TEXCOORD_0!==undefined);
    writeFileSync(resolve(folder,c.key+'-stock.glb'),bytes);
    console.log(c.key,bytes.length);
  }finally{doc.free();}
}
