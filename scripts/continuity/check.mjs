// Offline web binding. All probes use the source owner, even after a split.
import assert from 'node:assert/strict';
import {readFileSync as read,writeFileSync as write,readdirSync} from 'node:fs';
import {resolve} from 'node:path';
const [pkg,folder]=process.argv.slice(2);
const {default:init,CadDocument}=await import('data:text/javascript;base64,'+read(resolve(pkg,'forma_wasm.js')).toString('base64'));
await init({module_or_path:read(resolve(pkg,'forma_wasm_bg.wasm'))});
// Decode the actual painted triangles in millimetres. Check supports
// independently of the stock UV probes and the kernel's face tags.
function geometry(glb,m,name){
  const data=new DataView(glb.buffer,glb.byteOffset,glb.byteLength);
  const bin=28+data.getUint32(12,true);
  const sheet=['sleeve','torus'].includes(name);
  const cylinder=['barrel','crossbore'].includes(name);
  let area=0;
  for(const part of m.meshes[0].primitives){
    const a=m.accessors[part.attributes.POSITION],v=m.bufferViews[a.bufferView];
    assert.equal(a.count%3,0);
    const vertex=i=>{
      const offset=bin+v.byteOffset+a.byteOffset+i*v.byteStride;
      const values=Array.from({length:12},(_,k)=>data.getFloat32(offset+4*k,true));
      assert.ok(values.every(Number.isFinite));
      const [x,z,y,nx,ny,nz,tx,ty,tz]=values;
      assert.ok(Math.abs(nx*tx+ny*ty+nz*tz)<1e-5);
      return [1000*x,-1000*y,1000*z];
    };
    for(let i=0;i<a.count;i+=3){
      const tri=[vertex(i),vertex(i+1),vertex(i+2)];
      if(sheet)continue;
      const [[x,y],[b,c],[d,e]]=tri;
      const painted=part.material===0;
      if(cylinder){
        if(painted)assert.ok(tri.every(([x,y])=>Math.abs(Math.hypot(x,y)-20)<1e-4));
        if(name==='barrel'&&tri.every(([x])=>Math.abs(x-11)<1e-4))assert.ok(!painted);
      }else{
        assert.equal(painted,tri.every(p=>Math.abs(p[2]-3)<1e-4));
        if(painted)area+=Math.abs((b-x)*(e-y)-(c-y)*(d-x))/2;
      }
    }
  }
  if(name==='oblique')assert.ok(Math.abs(area-3808)<.002);
  if(name==='taper')assert.ok(Math.abs(area-3820)<.002);
  if(name==='split')assert.ok(Math.abs(area-3750)<.001);
  if(name==='pocket')assert.ok(Math.abs(area-3800)<.001);
}

for(const file of readdirSync(folder).filter(p=>p.endsWith('.forma.json')).sort()){
  const name=file.split('.')[0], {nodes}=JSON.parse(read(resolve(folder,file)));
  const doc=new CadDocument(),copy=new CadDocument();
  const owner=nodes.find(n=>n.finish).id;
  const edit=(d,rev,n)=>JSON.parse(d.edit(rev,JSON.stringify({op:'load',nodes:n}),false));
  const sample=(u,v)=>JSON.parse(doc.finish_sample(owner,'grain',u,v));
  const stack=(u,v)=>JSON.parse(doc.finish_stack(owner,'grain',u,v));
  const bake=d=>d.finish_glb(owner,'grain',192,3*1024*1024);
  const removed=(u,v)=>{
    assert.throws(()=>sample(u,v),/clipped/);
    assert.throws(()=>stack(u,v),/clipped/);
    assert.throws(()=>doc.finish_channels(owner,'grain',u,v,0.1),/clipped/);
  };
  try{
    const state=edit(doc,0,nodes);
    if(name==='side_twist'){
      assert.equal(state.scene.bodies[0].boolean_result.quality,'fitted');
      const rim=35-8*(.84**2+.48**2)/.84;
      sample(.5+(rim-.001)/80,.5);
      removed(.5+(rim+.001)/80,.5);
    }
    if(name==='prism'||name==='recovered'){
      const body=state.scene.bodies[0], report=body.recovered_supports['3'];
      const angle=Math.PI/16;
      const point=[.5+5.95*Math.cos(angle)/80,.5+5.95*Math.sin(angle)/50];
      if(name==='prism'){
        assert.equal(report.support,'prism');
        assert.equal(report.max_error_mm,0);
        sample(...point);
      }else{
        assert.equal(report.support,'cylinder');
        assert.equal(body.boolean_result.quality,'reconstructed');
        assert.equal(body.boolean_result.solver_quality,'exact');
        assert.ok(Math.abs(report.max_error_mm-6*(1-Math.cos(angle)))<1e-9);
        const bad=structuredClone(nodes);
        bad[2].feature.cylinder_tolerance_mm=.01;
        assert.throws(()=>edit(doc,1,bad),/exceeds tolerance/);
        bad[2].feature.triangles.pop();
        assert.throws(()=>edit(doc,1,bad),/Open mesh/);
        removed(...point);
      }
    }
    const swept={conical:129*Math.PI,curved:75*Math.PI,paired:204*Math.PI,
      twist:768*.912,elbow:576,blind_conical:386*Math.PI/3,
      blind_curved:50*Math.PI,blind_twist:1280*(.4-.2*.4**2+.4*.4**3/3)};
    if(Object.hasOwn(swept,name)){
      const info=state.scene.bodies[0].boolean_result;
      assert.equal(info.quality,'exact');
      assert.ok(Math.abs(info.volume_mm3-12000+swept[name])<1e-6);
      assert.ok(doc.step().includes('RATIONAL_B_SPLINE_SURFACE'));
    }
    if(name==='breakout'){
      const info=state.scene.bodies[0].boolean_result;
      assert.equal(info.quality,'fitted');
      // x_left=32+4t+16t(1-t)-9, with t=.8 at the end cap.
      sample(.5+28.759/80,.5);
      removed(.5+28.761/80,.5);
    }
    if(name==='curved'||name==='conical'||name==='paired'){
      const centers={curved:[5.6],conical:[0],paired:[-14.24,16]};
      for(const x of centers[name]){
        removed(.5+(x+4.999)/80,.5);
        sample(.5+(x+5.001)/80,.5);
      }
    }
    if(name==='oblique'||name==='taper'){
      const info=state.scene.bodies[0].boolean_result;
      assert.equal(info.quality,'exact');
      // Independent integrals through z=0..3. The taper scales as .9-.05z.
      const cut=name==='oblique' ? 3*192 : 320*(.9**3-.75**3)/.15;
      assert.ok(Math.abs(info.volume_mm3-(12000-cut))<1e-6);
      if(name==='oblique'){
        sample(.6,.6); // retained material inside the L's bounding box
        removed(.6,.45);
      }
    }
    if(name==='roof'){
      // At y=0 the placed quadratic height is 1 + 3(1 - (x/16)^2).
      const rim=16/Math.sqrt(3);
      removed(.5+(rim-.001)/80,.5);
      sample(.5+(rim+.001)/80,.5);
    }
    // Probe one micron to either side of a true edge, between mesh stations.
    if(['chain','tilted','crossbore'].includes(name)){
      const point=r=>{
        const t=Math.PI/(name==='chain' ? 96 : 48);
        const a=r*Math.cos(t),b=r*Math.sin(t);
        if(name==='chain')return [.5+(a-19)/80,.5+b/50];
        if(name==='tilted')return [.5+(13+2*a)/Math.sqrt(3)/80,.5+b/50];
        return [Math.asin(a/20)/(2*Math.PI),.5+b/42];
      };
      removed(...point(5.999));
      sample(...point(6.001));
      stack(...point(6.001));
    }
    const glb=bake(doc);
    const m=JSON.parse(new TextDecoder().decode(glb.slice(20,20+new DataView(glb.buffer).getUint32(12,true))));
    geometry(glb,m,name);
    assert.equal(m.images.length,3);
    assert.equal(m.meshes[0].primitives.length,owner===1?1:2);
    write(resolve(folder,name+'.glb'),glb);
    write(resolve(folder,name+'.step'),doc.step());
    edit(copy,0,state.nodes);
    assert.ok(Buffer.from(bake(copy)).equals(Buffer.from(glb)));
    if(owner===1){
      const both=name==='torus';
      assert.equal(m.samplers[0].wrapS,10497);
      assert.equal(m.samplers[0].wrapT,both?10497:33071);
      assert.deepEqual(stack(0,.1),stack(1,.1));
      if(both)assert.deepEqual(stack(.25,0),stack(.25,1));
      else {removed(0,.5);removed(1,.5);}
    }else if(name==='barrel'||name==='crossbore'){
      removed(0,.5);sample(.25,.5);
      if(name==='crossbore')removed(.5,.5);
      else sample(.5,.5);
    }else{
      if(name==='chain'){removed(.2625,.5);removed(.6875,.5);}
      else if(name==='side_twist')removed(.95,.5);
      else if(name==='breakout')removed(.9,.5);
      else if(name==='paired')removed(.7,.5);
      else if(name==='curved')removed(.57,.5);
      else removed(name==='tilted' ? .59 : .5,.5);
      const probe=sample(.1,.5);
      assert.deepEqual(JSON.parse(copy.finish_sample(owner,'grain',.1,.5)),probe);
      if(name==='split'){
        assert.equal(state.scene.bodies[0].boolean_result.solid_count,2);
        sample(.9,.5);
        const moved=structuredClone(nodes);
        moved[3].pose.x=10;
        edit(doc,1,moved);
        assert.deepEqual(sample(.1,.5),probe);
        sample(.5,.5);removed(.625,.5);
        doc.edit(2,'{"op":"undo"}',false);
        assert.ok(Buffer.from(bake(doc)).equals(Buffer.from(glb)));
        const bad=structuredClone(nodes);
        bad[2].feature.width=100;
        bad[3].pose.z=1;
        assert.throws(()=>edit(doc,3,bad),/Unresolved finish/);
        assert.ok(Buffer.from(bake(doc)).equals(Buffer.from(glb)));
      }
    }
    console.log(name,glb.length,'OK');
  }catch(e){console.error(name,String(e).slice(0,320));process.exitCode=1;}
  finally{doc.free();copy.free();}
}
