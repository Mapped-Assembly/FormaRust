/** Copy the engine-declared complete integration state, never a qpos-only fallback.
 * mjSTATE_INTEGRATION includes velocities, activation, controls, warm start,
 * applied forces, equality flags, mocap, user/plugin state, and version-specific
 * history/plastic state. A scratch mjData owns its own allocations.
 */
export function integrationState(mj,model,data){
 const spec=mj.mjtState?.mjSTATE_INTEGRATION?.value;
 if(!Number.isInteger(spec)||typeof mj.mj_stateSize!=='function'||
    typeof mj.mj_getState!=='function'||typeof mj.mj_setState!=='function')return null;
 const buffer=new mj.DoubleBuffer(mj.mj_stateSize(model,spec));
 try{
  mj.mj_getState(model,data,buffer,spec);
  return {spec,values:Array.from(buffer.GetView())};
 }finally{buffer.delete();}
}
export function copyIntegrationState(mj,model,source,destination){
 if(typeof mj.mj_copyData==='function'){
  mj.mj_copyData(destination,model,source);
  return 'mj_copyData';
 }
 const state=integrationState(mj,model,source);
 if(!state)return null;
 mj.mj_setState(model,destination,state.values,state.spec);
 // mj_step recomputes derived fields. Calling mj_forward here would overwrite
 // the copied solver warm start before the first canonical scheduler step.
 return 'mjSTATE_INTEGRATION';
}
