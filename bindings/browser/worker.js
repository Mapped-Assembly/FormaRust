/** Platform clock and message binding. All simulation decisions execute in Rust. */
import {openRuntime} from './index.js';
let runtime,timer,last=0,sent=0;
self.onmessage=async({data})=>{
 try {
  if(data.command==='load'){
   if(runtime)throw Error('One runtime per worker');
   runtime=await openRuntime(data.files,data.packagePath,data.taskPath,
     data.forma?{module_or_path:data.forma}:undefined,undefined,undefined,
     data.mujoco?{wasmBinary:data.mujoco,locateFile:path=>path}:undefined);last=performance.now();
   self.postMessage({model:runtime.model,engineVersion:runtime.engineVersion,snapshot:runtime.snapshot(),frame:runtime.frame()});
   timer=setInterval(()=>{const now=performance.now();try{runtime.advance(Math.min((now-last)/1000,.1));}catch(error){self.postMessage({error:String(error)});}last=now;
    if(now-sent>=1000/60){self.postMessage({snapshot:runtime.snapshot(),frame:runtime.frame()});sent=now;}
   },4);
  }else if(data.command==='dispose'){clearInterval(timer);runtime?.dispose();self.close();}
  else if(['start','pause','cancel'].includes(data.command)){runtime[data.command]();self.postMessage({snapshot:runtime.snapshot(),frame:runtime.frame()});}
  else throw Error('Unsupported runtime command');
 }catch(error){self.postMessage({error:String(error)});}
};
