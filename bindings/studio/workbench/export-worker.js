import init,{CadDocument} from 'wasm-binding';

// Retain one successful bake. The serialized source covers placement, trims,
// dimensions, layer order and seeds. Never key on a document-local revision.
let cached;
self.onmessage=async({data})=>{
  try{
    if(data.binary){
      const bytes=Uint8Array.from(atob(data.binary),c=>c.charCodeAt(0));
      const stream=new Blob([bytes]).stream().pipeThrough(new DecompressionStream('gzip'));
      await init({module_or_path:await new Response(stream).arrayBuffer()});
      self.postMessage({ready:true});
      return;
    }
    const {design,owner,budget,resolution}=data;
    const start=performance.now();
    const key=JSON.stringify([design.nodes,owner,budget,resolution]);
    const hit=key===cached?.key;
    if(!hit){
      const doc=new CadDocument();
      try{
        const {nodes}=JSON.parse(doc.edit(0,JSON.stringify({op:'load',nodes:design.nodes}),false));
        const layer=nodes.find(n=>n.id===owner)?.finish?.layers[0];
        if(!layer)throw Error('Select an owner with a finish');
        const bytes=doc.finish_glb(owner,layer.id,resolution,budget);
        let step,reason;
        try{step=doc.step();}catch(err){reason=String(err);}
        cached={key,bytes,step,reason};
      }finally{doc.free();}
    }
    self.postMessage({bytes:cached.bytes,step:cached.step,reason:cached.reason,hit,ms:performance.now()-start});
  }catch(error){self.postMessage({error:String(error)});}
};
