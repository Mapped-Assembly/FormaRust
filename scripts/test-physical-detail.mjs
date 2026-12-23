// Verify physical detail with the web binding and emit independent geometry test inputs.
import assert from 'node:assert/strict';
import {readFileSync as read} from 'node:fs';
import {resolve} from 'node:path';
const base = resolve(process.argv[2] || 'bindings/browser/pkg');
const {default:init,CadDocument} = await import('data:text/javascript;base64,'+read(base+'/forma_wasm.js').toString('base64'));
await init({module_or_path:read(base+'/forma_wasm_bg.wasm')});
const fixture = path => JSON.parse(read(new URL('../fixtures/'+path+'.json', import.meta.url)));
const near = (a,b) => assert.ok(Math.abs(a-b)<1e-6, a+' versus '+b);
import {mkdirSync,writeFileSync} from 'node:fs';
const out=resolve(process.argv[3] || 'target/detail-results');
mkdirSync(out,{recursive:true});
for(const name of ['cover','engraving','grip']){
  const cmd=fixture('surface-recipes/detail/'+name);
  const d=new CadDocument();
  let rev=0;
  const edit=request=>{
    const state=JSON.parse(d.edit(rev,JSON.stringify(request),false));
    rev=state.revision;
    return state.scene.bodies[0];
  };
  const machine=()=>JSON.parse(d.machine('inspection'));
  const exportSolid=(key,body,expected)=>{
    near(body.analytic_volume,expected);
    const step=d.step();
    const imported=new CadDocument();
    try {
      const {nodes}=JSON.parse(imported.read_step(step));
      const copy=JSON.parse(imported.edit(0,JSON.stringify({op:'load',nodes}),false));
      assert.equal(copy.scene.bodies.length,1);
      near(copy.scene.bodies[0].analytic_volume,expected);
    } finally {imported.free();}
    const files=machine();
    const audit=JSON.parse(files['cad.json']);
    if(name==='cover')near(audit.mass_kg,expected*2.7e-6);
    writeFileSync(out+'/'+key+'.step',step);
    writeFileSync(out+'/'+key+'.xml',files['collision-3.xml']);
    console.log(key,body.analytic_volume,audit.mass_kg);
    return step;
  };
  try {
    if(name==='cover'){
      const stripe=structuredClone(cmd);
      stripe.nodes.pop();
      stripe.nodes[1].finish={version:1,seed:73,layers:[{
        id:'stripe',target:'end_cap',effect:'polymer',angle_deg:0,pitch_mm:1,
        roughness:0.5,coating:{region_mm:[-2,-25,4,50],color:[1,0.5,0]}}]};
      near(edit(stripe).analytic_volume,24000);
      near(JSON.parse(machine()['cad.json']).mass_kg,0.0648);
      near(JSON.parse(d.finish_stack(2,'stripe',0.5,0.5)).alpha,1);
      near(JSON.parse(d.finish_stack(2,'stripe',0.6,0.5)).alpha,0);
    }
    const volume=r=>Math.PI*(r*r*60+(name==='grip'?18:3)*((r+(name==='grip'?1.5:-1.5))**2-r*r));
    const step=exportSolid(name,edit(cmd),name==='cover'?23600:volume(12));
    for(const pattern of [{count:2,spacing_mm:1},{offset_mm:100},{depth_mm:0}]){
      const invalid=structuredClone(cmd);
      Object.assign(invalid.nodes[2].feature.pattern,pattern);
      for(const preview of [true,false])
        assert.throws(()=>d.edit(rev,JSON.stringify(invalid),preview),/intersect|trim|Dimension/);
      assert.equal(d.step(),step);
    }
    const change=name==='cover'?{id:3,field:'/feature/pattern/depth_mm',value:3}
      :{id:1,field:'/feature/radius',value:15};
    exportSolid(name+'-edit',edit({op:'set',...change}),name==='cover'?23400:volume(15));
    edit({op:'undo'});
    assert.equal(d.step(),step);
  } finally {d.free();}
}
