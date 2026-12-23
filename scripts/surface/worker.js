import init,{CadDocument} from 'wasm-binding';

function reject(action,pattern){
  try{action();}catch(err){
    if(pattern.test(String(err)))return String(err);
    throw err;
  }
  throw Error('Invalid operation succeeded');
}
function run(c){
  const doc=new CadDocument(),copy=new CadDocument();
  try{
    const load=(d,nodes,rev=0)=>JSON.parse(d.edit(rev,JSON.stringify({op:'load',nodes}),false));
    const state=load(doc,c.nodes);
    const stock=state.scene.bodies[0]??state.scene.surfaces[0];
    const sample=(u,v)=>JSON.parse(doc.finish_sample(c.owner,'grain',u,v));
    const samples=c.probes.map(([u,v])=>[sample(u,v),JSON.parse(doc.finish_channels(c.owner,'grain',u,v,0.1))]);
    for(const q of c.blocked)reject(()=>sample(...q),/clipped/);
    const tile=doc.finish_tile(c.owner,'grain',c.size,c.span);
    const design={version:1,nodes:state.nodes,detail:c.detail,key:c.key};
    const result={bare:stock,part:stock,tile,samples,design};
    const invalid=structuredClone(c.nodes);
    invalid.at(-1).finish.layers[0].target='missing';
    reject(()=>load(doc,invalid,1),/missing|unknown/i);
    if(c.detail){
      const nodes=structuredClone(c.nodes);
      nodes.push(c.detail);
      result.diagnostic=reject(()=>load(doc,nodes,1),/Unresolved finish/);
      delete nodes.at(-2).finish;
      result.part=load(doc,nodes,1).scene.bodies[0];
      const files=JSON.parse(doc.machine('inspection'));
      result.xml=files['collision-'+c.detail.id+'.xml'];
      result.mass=JSON.parse(files['cad.json']).mass_kg;
      const bad=structuredClone(nodes);
      bad.at(-1).feature.pattern.offset_mm=500;
      result.invalid=reject(()=>load(doc,bad,2),/trim/);
    }else{
      const bad=structuredClone(c.nodes);
      bad.at(-1).finish.layers[0].origin_uv=c.blocked[0];
      result.diagnostic=reject(()=>load(doc,bad,1),/origin/);
    }
    result.step=doc.step();
    const reopened=load(copy,JSON.parse(copy.read_step(result.step)).nodes);
    if(c.detail&&Math.abs(reopened.scene.bodies[0].analytic_volume-c.volume)>1e-6)throw Error('STEP volume drift');
    if(!c.detail&&!reopened.scene.surfaces.length)throw Error('Missing STEP sheet');
    return result;
  }finally{doc.free();copy.free();}
}
self.onmessage=async({data})=>{
  try{
    if(data.binary){
      const bytes=Uint8Array.from(atob(data.binary),c=>c.charCodeAt(0));
      const stream=new Blob([bytes]).stream().pipeThrough(new DecompressionStream('gzip'));
      await init({module_or_path:await new Response(stream).arrayBuffer()});
    }
    const result=run(data.input);
    self.postMessage(result,[result.tile.buffer]);
  }catch(err){self.postMessage({error:String(err)});}
};
