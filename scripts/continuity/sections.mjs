// Compare the same editable inputs and STEP topology on both hosts.
import assert from 'node:assert/strict';
import {readFileSync as read,writeFileSync as write} from 'node:fs';
import {resolve} from 'node:path';
const [pkg,folder]=process.argv.slice(2);
const {default:init,CadDocument}=await import('data:text/javascript;base64,'+read(resolve(pkg,'forma_wasm.js')).toString('base64'));
await init({module_or_path:read(resolve(pkg,'forma_wasm_bg.wasm'))});
for(const name of ['boss','void','corners','tilted']){
  const doc=new CadDocument();
  const load=(nodes,revision=0)=>JSON.parse(doc.edit(revision,JSON.stringify({op:'load',nodes}),false));
  try{
    const {nodes}=JSON.parse(read('fixtures/sections/'+name+'.json'));
    const path=resolve(folder,name);
    const body=load(nodes).scene.bodies[0];
    const native=JSON.parse(read(path+'.native.json')).scene.bodies[0];
    const step=doc.step();
    const entities=s=>s.match(/#[0-9]+\s*=\s*[A-Z_0-9]*/g);
    assert.deepEqual(entities(step),entities(read(path+'.native.step','utf8')));
    assert.ok(Math.abs(body.volume-native.volume)<1e-6);
    if(name==='tilted'){
      const info=body.recovered_supports['3'];
      assert.equal(info.support,'cylinder');
      assert.ok(Math.abs(info.max_error_mm-6*(1-Math.cos(Math.PI/16)))<1e-8);
      assert.equal(body.boolean_result.quality,'reconstructed');
      nodes[2].feature.cylinder_tolerance_mm=.01;
      assert.throws(()=>load(nodes,1),/exceeds tolerance/);
    }else if(name==='corners'){
      const sizes=nodes[2].feature.axial_radii;
      sizes[0]=1;
      assert.throws(()=>load(nodes,1),/Rim radius/);
      sizes.pop();
      sizes[0]=2;
      assert.throws(()=>load(nodes,1),/one axial radius/);
    }else{
      assert.equal(body.boolean_result.quality,'exact');
      assert.equal(step.includes('BREP_WITH_VOIDS'),name==='void');
      const expected=name==='void'?40000-1280*14/15:12000+93*Math.PI;
      assert.ok(Math.abs(body.boolean_result.volume_mm3-expected)<1e-7);
    }
    assert.equal(doc.step(),step);
    write(path+'.web.step',step);
    console.log(name,'OK');
  }catch(e){console.error(name,String(e).slice(0,360));process.exitCode=1;}
  finally{doc.free()}
}
