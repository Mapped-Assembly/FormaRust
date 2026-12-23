// Verify the Rust GLB web binding without network or renderer.
import assert from 'node:assert/strict';
import {readFileSync as read} from 'node:fs';
import {resolve} from 'node:path';
const base = resolve(process.argv[2] || 'bindings/browser/pkg');
const {default:init,CadDocument} = await import('data:text/javascript;base64,'+read(base+'/forma_wasm.js').toString('base64'));
await init({module_or_path:read(base+'/forma_wasm_bg.wasm')});
const fixture = path => JSON.parse(read(new URL('../fixtures/'+path+'.json', import.meta.url)));
const near = (a,b) => assert.ok(Math.abs(a-b)<1e-6, a+' versus '+b);
import {writeFileSync} from 'node:fs';
const source=fixture('surface-recipes/portable');
const doc=new CadDocument();
const bake=(budget=524288)=>doc.finish_glb(1,'steel',512,budget);
const meta=bytes=>JSON.parse(new TextDecoder().decode(bytes.subarray(20,20+new DataView(bytes.buffer).getUint32(12,true))));
try {
  doc.edit(0,JSON.stringify(source),false);
  const original=bake();
  const info=meta(original).asset.extras;
  assert.equal(info.width,256);
  assert.equal(info.height,154);
  assert.ok(info.textureBytes<=524288);
  assert.throws(()=>bake(1),/budget/);
  assert.throws(()=>doc.finish_glb(1,'steel',513,1e6),/resolution/);
  assert.throws(()=>doc.finish_glb(1,'absent',256,1e6),/layer/);
  const m=meta(original);
  const data=new DataView(original.buffer);
  const start=28+data.getUint32(12,true);
  const pos=m.accessors[0];
  const offset=start+m.bufferViews[pos.bufferView].byteOffset;
  for(let i=0;i<pos.count;i++){
    const f=j=>data.getFloat32(offset+48*i+j*4,true);
    near(f(10),f(0)/0.1);
    near(f(11),1+f(2)/0.06);
    near(f(4),1);
    near(f(6),1);
    near(f(9),-1);
  }
  if(process.argv[3]) writeFileSync(process.argv[3],original);
  const updated=JSON.parse(doc.edit(1,JSON.stringify({op:'set',id:1,field:'/finish/layers/0/angle_deg',value:75}),false));
  const changed=bake();
  assert.notDeepEqual(changed,original);
  doc.edit(2,'{"op":"undo"}',false);
  assert.deepEqual(bake(),original);
  doc.edit(3,JSON.stringify({op:'load',nodes:updated.nodes}),false);
  assert.deepEqual(bake(),changed);
  const metal=fixture('surface-recipes/brush');
  doc.edit(4,JSON.stringify(metal),false);
  const cap=meta(doc.finish_glb(2,'grain',64,50000));
  assert.deepEqual(cap.meshes[0].primitives.map(p=>p.material),[0,1]);
  const side=fixture('surface-recipes/detail/grip');
  side.nodes.pop();
  side.nodes[1].finish=metal.nodes[1].finish;
  for(const layer of side.nodes[1].finish.layers)layer.target='cylinder';
  doc.edit(5,JSON.stringify(side),false);
  const cyl=doc.finish_glb(2,'grain',64,50000);
  const view=new DataView(cyl.buffer);
  for(let i=0;i<meta(cyl).accessors[0].count;i+=3){
    const u=[0,1,2].map(j=>view.getFloat32(28+view.getUint32(12,true)+(i+j)*48+40,true));
    assert.ok(Math.max(...u)-Math.min(...u)<0.1);
  }
  console.log(info,original.length,'bytes. Edits, invalid input, UVs, cylinder seam and reopen passed.');
}finally{doc.free();}
