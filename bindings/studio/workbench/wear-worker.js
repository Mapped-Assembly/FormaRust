// This worker is embedded in the HTML so it can run from file:// without a server.
import init,{CadDocument} from 'wasm-binding';
import fixture from '../../../fixtures/surface-recipes/wear.json';
import {shade} from './finish.js';

let cache=new Map();
async function initialize(encoded){
  const bytes=Uint8Array.from(atob(encoded),c=>c.charCodeAt(0));
  const stream=new Blob([bytes]).stream().pipeThrough(new DecompressionStream('gzip'));
  await init({module_or_path:await new Response(stream).arrayBuffer()});
}

// Only retain the two visible documents. Map generation is independent of light and probe.
function material({seed,hole,width,height},wear){
  const key=JSON.stringify([seed,hole,width,height,wear]);
  if(cache.has(key))return cache.get(key);
  const cmd=structuredClone(fixture);
  const node=cmd.nodes[0];
  node.finish.seed=seed;
  node.finish.layers[1].coating.wear_mm=wear;
  if(hole)node.feature.surface.trims[0].points=[[0.2,0.4],[0.3,0.4],[0.3,0.6],[0.2,0.6]];
  const doc=new CadDocument();
  try{
    doc.edit(0,JSON.stringify(cmd),false);
    const map=doc.finish_map(1,'steel',width,height);
    const entry={key,doc,map};
    cache.set(key,entry);
    return entry;
  }catch(error){
    doc.free();
    throw error;
  }
}

function render(state){
  const {u,v,width,height,light,wear}=state;
  const current=[material(state,0),material(state,wear)];
  for(const [key,entry] of cache){
    if(!current.includes(entry)){
      entry.doc.free();
      cache.delete(key);
    }
  }
  return current.map(entry=>{
    if(entry.light!==light){
      entry.pixels=shade(entry.map,width,light*Math.PI/180,height,true);
      entry.light=light;
    }
    let sample=null;
    try{
      sample=JSON.parse(entry.doc.finish_stack(1,'steel',u,v));
    }catch(error){
      if(!String(error).includes('clipped'))throw error;
    }
    return {pixels:entry.pixels,sample};
  });
}
self.onmessage=async({data})=>{
  try{
    if(data.binary){
      await initialize(data.binary);
      self.postMessage({initialized:true});
    }else{
      self.postMessage({state:data,panels:render(data)});
    }
  }catch(error){
    self.postMessage({error:String(error)});
  }
};
