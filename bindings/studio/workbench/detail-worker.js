import init,{CadDocument} from 'wasm-binding';

self.onmessage=async({data})=>{
  try{
    if(data.binary){
      const bytes=Uint8Array.from(atob(data.binary),c=>c.charCodeAt(0));
      const stream=new Blob([bytes]).stream().pipeThrough(new DecompressionStream('gzip'));
      await init({module_or_path:await new Response(stream).arrayBuffer()});
      self.postMessage({ready:true});
      return;
    }
    const doc=new CadDocument();
    try{
      const {scene}=JSON.parse(doc.edit(0,JSON.stringify(data.command),false));
      const files=JSON.parse(doc.machine('inspection'));
      const mass=JSON.parse(files['cad.json']).mass_kg;
      self.postMessage({scene,mass,step:doc.step(),collision:files['collision-3.xml']});
    }finally{doc.free();}
  }catch(e){self.postMessage({error:String(e)});}
};
