// The page supplies a fork and a program, never reference samples or an outcome.
import {openLive} from '../browser/index.js';

let owner, advance, busy=false, done=false;
self.onmessage=async ({data})=>{
  if(busy||done)return;
  busy=true;
  try {
    const initial=data.op==='load';
    if(initial){
      if(owner)throw Error('Use a fresh worker for each delivery.');
      owner=await openLive(data.bytes,{module_or_path:data.forma},
        {wasmBinary:data.mujoco,locateFile:name=>name});
      const snap=owner.snapshot();
      const edge=snap.lineage?.at(-1);
      if(!edge || edge.run_id!==data.run || edge.parent_sha256!==data.parent ||
         edge.fork_tick!==data.tick || snap.runtime_revision!==edge.fork_revision ||
         owner.engineVersion!=='4.1.0') throw Error('Mismatched fork or engine.');
      advance=owner.delivery(data.gate,data.goals);
    }else if(data.op!=='advance'||!Number.isInteger(data.count)||data.count<1||data.count>100){
      throw Error('Expected a bounded delivery step.');
    }
    const sample=advance(initial?0:data.count);
    const frame=owner.frame();
    const reply={sample,frame};
    if(initial)reply.model=owner.model;
    if(sample.result){
      done=true;
      reply.checkpoint=owner.saveLive([]);
    }
    self.postMessage(reply,done?[reply.checkpoint.buffer]:[]);
  }catch(e){
    done=true;
    self.postMessage({error:String(e)});
  }finally{busy=false;}
};
