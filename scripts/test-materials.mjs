// Run after scripts/build-browser.sh. Optionally pass a different wasm-bindgen web directory.
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {resolve} from 'node:path';
import {shade} from '../bindings/studio/workbench/finish.js';

const root = resolve(process.argv[2] || 'bindings/browser/pkg');
const {default:init, CadDocument} = await import('data:text/javascript;base64,' +
  readFileSync(root+'/forma_wasm.js').toString('base64'));
await init({module_or_path:readFileSync(root+'/forma_wasm_bg.wasm')});
const cmd = JSON.parse(readFileSync(new URL('../fixtures/surface-recipes/materials.json',import.meta.url)));
const layers = cmd.nodes[1].finish.layers;
const doc = new CadDocument();
const machine = () => JSON.parse(doc.machine('inspection'));
const distance = (a,b) => a.reduce((s,x,i)=>s+Math.abs(x-b[i]),0)/(a.length*0.75);
const near = (a,b) => assert.ok(Math.abs(a-b)<1e-6, a+' versus '+b);
const size = 96;
try {
  doc.edit(0,JSON.stringify(cmd),false);
  const finished = machine();
  const thumbnails=[];
  let leastDifference=Infinity;
  for (const {id} of layers) {
    const tiles = [12,240].map(span=>doc.finish_tile(2,id,size,span));
    const [close,far] = tiles.map(tile=>shade(tile,size,0.23));
    const moved = shade(tiles[0],size,-0.6);
    assert.ok(distance(close,moved)>1);
    assert.ok(distance(close,far)>0);
    for(const other of thumbnails) leastDifference=Math.min(leastDifference,distance(close,other));
    thumbnails.push(close);
    for(let i=0;i<size*size;i++){
      const p=tiles[0].subarray(i*8,i*8+8);
      assert.ok(p.slice(0,5).every(x=>x>=0 && x<=1));
      near(Math.hypot(...p.slice(5)),1);
      near(tiles[1][i*8+7],1);
    }
    const {channels:c}=JSON.parse(doc.finish_channels(2,id,0.51,0.49,0));
    assert.ok(Math.abs(c.height_mm)<=0.1);
    near(Math.hypot(...c.normal_ts),1);
    console.log(id,{closeFar:distance(close,far),movingLight:distance(close,moved),height:c.height_mm});
  }
  console.log('Minimum pairwise RGB difference',leastDifference);
  assert.ok(leastDifference>3);
  assert.throws(()=>doc.finish_tile(2,'grain',257,1),/tile/);
  assert.throws(()=>doc.finish_channels(2,'mold',0,0,NaN),/footprint/);
  const sample=(x,y)=>JSON.parse(doc.finish_channels(2,'tread',0.5+x/80,0.5+y/50,0));
  const before=sample(0,0);
  near(before.channels.height_mm,sample(2*Math.cos(25*Math.PI/180),2*Math.sin(25*Math.PI/180)).channels.height_mm);
  doc.edit(1,JSON.stringify({op:'set',id:2,field:'/pose/yaw',value:90}),false);
  const after=sample(0,0);
  near(before.normal_world[0],after.normal_world[1]);
  near(before.normal_world[1],-after.normal_world[0]);
  doc.edit(2,'{"op":"undo"}',false);
  doc.edit(3,'{"op":"clear_finish","id":2}',false);
  const bare=machine();
  assert.equal(finished['model.xml'],bare['model.xml']);
  const audit=JSON.parse(finished['cad.json']);
  assert.deepEqual(audit.parts,JSON.parse(bare['cad.json']).parts);
  near(audit.parts[0].volume_mm3,12000);
  assert.equal(audit.mass_kg,JSON.parse(bare['cad.json']).mass_kg);
  assert.ok(audit.mass_kg>0);
  assert.match(bare['model.xml'],/contype="0" conaffinity="0"/);
  for (const [i,layer] of layers.entries()) {
    const recipe={version:1,seed:73,layers:[layer]};
    doc.edit(4+i,JSON.stringify({op:'finish',id:2,recipe}),false);
    const single=machine();
    assert.equal(single['model.xml'],bare['model.xml']);
    assert.deepEqual(JSON.parse(single['cad.json']).parts,audit.parts);
  }
  console.log('Unchanged MJCF and mass',audit.mass_kg);
} finally {doc.free();}
