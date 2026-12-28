// Exercise the full design through the web binding, including its detail successor.
import assert from 'node:assert/strict';
import {existsSync,readFileSync,writeFileSync} from 'node:fs';
import {resolve} from 'node:path';
const [pkg,folder]=process.argv.slice(2);
const js=readFileSync(resolve(pkg,'forma_wasm.js')).toString('base64');
const {default:init,CadDocument}=await import('data:text/javascript;base64,'+js);
await init({module_or_path:readFileSync(resolve(pkg,'forma_wasm_bg.wasm'))});
const near=(a,b)=>assert.ok(Math.abs(a-b)<1e-4,a+' versus '+b);

function inspect(c,bytes){
  const header=new DataView(bytes.buffer,bytes.byteOffset,bytes.byteLength);
  assert.equal(header.getUint32(8,true),bytes.length);
  const length=header.getUint32(12,true),start=28+length;
  const manifest=JSON.parse(new TextDecoder().decode(bytes.slice(20,20+length)));
  assert.equal(manifest.images.length,3);
  assert.ok(manifest.images.every(x=>x.mimeType==='image/png'&&x.uri===undefined));
  const primitives=manifest.meshes[0].primitives;
  assert.deepEqual(primitives.map(p=>p.material),c.detail?[0,1]:[0]);
  assert.equal(manifest.materials[0].normalTexture.index,2);
  const target=c.nodes.at(-1).finish.layers[0].target;
  const radii=new Set();
  for(const primitive of primitives){
    const access=name=>manifest.accessors[primitive.attributes[name]];
    const read=(name,i,n)=>{
      const a=access(name),v=manifest.bufferViews[a.bufferView];
      return Array.from({length:n},(_,j)=>header.getFloat32(start+v.byteOffset+a.byteOffset+i*v.byteStride+4*j,true));
    };
    for(let i=0;i<access('POSITION').count;i++){
      const [x,z,ny]=read('POSITION',i,3).map(t=>1000*t);
      const radius=Math.hypot(x,ny);
      radii.add(radius.toFixed(3));
      if(primitive.material!==0)continue;
      const [u,v]=read('TEXCOORD_0',i,2);
      const [nx,nz,minusY]=read('NORMAL',i,3);
      const [tx,tz,ty,sign]=read('TANGENT',i,4);
      near(nx*tx+nz*tz+minusY*ty,0);
      near(Math.hypot(nx,nz,minusY),1);
      near(Math.hypot(tx,tz,ty),1);
      near(sign,-1);
      if(target==='end_cap'){
        near(u,x/(2*c.radius)+.5);near(v,.5+ny/(2*c.radius));
      }else{
        const angle=target==='sheet'?2*Math.atan((2*u-1)*Math.tan(Math.PI/12)):2*Math.PI*u;
        near(Math.cos(angle),nx);near(-Math.sin(angle),minusY);
        near(x,radius*nx);near(ny,radius*minusY);near(z,c.height*(1-v));
        if(target==='sheet')near(radius,c.radius);
      }
    }
  }
  if(c.detail){
    const p=c.detail.feature.pattern;
    const outer=c.radius+(p.direction==='raise'?1:-1)*p.depth_mm;
    assert.ok([...radii].some(r=>Math.abs(Number(r)-outer)<.0011),'Missing physical band');
  }
}

for(const c of JSON.parse(readFileSync(resolve(folder,'suite.json')))){
  const doc=new CadDocument(),copy=new CadDocument();
  try{
    const nodes=structuredClone(c.nodes);
    if(c.detail)nodes.push(c.detail);
    const load=(d,n)=>JSON.parse(d.edit(0,JSON.stringify({op:'load',nodes:n}),false));
    const saved=load(doc,nodes);
    const bake=d=>d.finish_glb(c.owner,'grain',c.size,3*1024*1024);
    const bytes=bake(doc);
    inspect(c,bytes);
    load(copy,saved.nodes);
    assert.ok(Buffer.from(bytes).equals(Buffer.from(bake(copy))),'Reopen changed GLB');
    if(c.floor_radius){
      const sample=JSON.parse(copy.finish_sample(c.owner,'grain',...c.probes[3]));
      near(sample.point_mm[0],c.floor_radius);
    }
    const native=resolve(folder,c.key+'.step');
    if(existsSync(native))assert.equal(doc.step(),readFileSync(native,'utf8'));
    writeFileSync(resolve(folder,c.key+'.web.glb'),bytes);
    console.log(c.key,bytes.length);
  }finally{doc.free();copy.free();}
}
