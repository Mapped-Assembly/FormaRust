// Run the web binding offline. The circle formula is independent of the Rust integrator.
import assert from 'node:assert/strict';
import {readFileSync as read} from 'node:fs';
import {resolve} from 'node:path';
const base = resolve(process.argv[2] || 'bindings/browser/pkg');
const {default:init,CadDocument} = await import('data:text/javascript;base64,'+read(base+'/forma_wasm.js').toString('base64'));
await init({module_or_path:read(base+'/forma_wasm_bg.wasm')});
const fixture = path => JSON.parse(read(new URL('../fixtures/'+path+'.json', import.meta.url)));
const near = (a,b) => assert.ok(Math.abs(a-b)<1e-6, a+' versus '+b);
const doc = new CadDocument();
let revision=0;
function edit(command) {
  const state=JSON.parse(doc.edit(revision,JSON.stringify(command),false));
  revision=state.revision;
  return state;
}
const sample=(u,v=0.5,id=1)=>JSON.parse(doc.finish_sample(id,'grain',u,v));
try {
  const plane=fixture('surface-recipes/brush');
  plane.nodes[1].pose={yaw:90};
  plane.nodes[1].finish.layers[0].angle_deg=0;
  edit(plane);
  near(sample(0.525,0.5,2).point_mm[1],2);
  near(sample(0.525,0.5,2).turns-sample(0.5,0.5,2).turns,1);
  plane.nodes[0].feature={kind:'circle',x:0,y:0,radius:16};
  for(const l of plane.nodes[1].finish.layers){l.target='cylinder'; l.origin_uv=[0,0.5];}
  edit(plane);
  for(const r of [16,18]){
    if(r===18) edit({op:'set',id:1,field:'/feature/radius',value:r});
    const du=1/(2*Math.PI*r);
    near(sample(du,0.5,2).turns-sample(1-du,0.5,2).turns,1);
  }
  for (const radius of [120,150]) for(const tol of [0.2,0.05]){
    const plate=fixture('surface-recipes/plate');
    const surface=plate.nodes[0].feature.surface;
    surface.tolerance_mm=tol;
    for(const p of surface.net.flat())for(const i of [0,1])p[i]*=radius/120;
    const state=edit(plate);
    const u=0.5+0.5*Math.tan(1/radius)/Math.tan(Math.PI/12);
    near(sample(u).turns-sample(0.5).turns,1);
    near(sample(1).distance_mm,radius*Math.PI/6);
    assert.throws(()=>sample(0.65),/clipped/);
    edit({op:'trim',id:1,loop_id:7,points:[[0.75,0.44],[0.85,0.44],[0.85,0.56],[0.75,0.56]]});
    assert.throws(()=>sample(0.8),/clipped/);
    sample(0.65);
    assert.throws(()=>edit({op:'trim',id:1,loop_id:7,points:[[0.4,0.4],[0.6,0.4],[0.6,0.6],[0.4,0.6]]}),/origin/);
    console.log({radius,tol,faces:state.scene.surfaces[0].mesh.length,pitch:sample(u).distance_mm});
  }
  // The central cutter leaves two possible end caps. Never guess from triangle order.
  const fork=fixture('surface-recipes/brush');
  fork.nodes.push(
    {id:3,feature:{kind:'rectangle',x:0,y:0,width:4,height:60}},
    {id:4,feature:{kind:'extrude',profile:3,height:5},pose:{z:-1}},
    {id:5,feature:{kind:'boolean',left:2,right:4,mode:'cut',exact:true}},
  );
  assert.throws(()=>edit(fork),/Unresolved finish/);
  delete fork.nodes[1].finish;
  const split=edit(fork);
  assert.equal(split.scene.bodies[0].boolean_result.solid_count,2);
  const {nodes}=fixture('surface177/sleeve');
  nodes[0].finish=fixture('surface-recipes/plate').nodes[0].finish;
  nodes[0].finish.layers[0].origin_uv=[0,0.1];
  edit({op:'load',nodes});
  near(sample(0,0.1).phase,sample(1,0.1).phase);
  assert.throws(()=>sample(1),/clipped/);
  edit({op:'delete',id:1});
  assert.throws(()=>sample(0.5),/Deleted/);
} finally {doc.free();}
