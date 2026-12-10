import assert from 'node:assert/strict';
import loadMujoco from '../bindings/browser/node_modules/@mujoco/mujoco/mujoco.js';
import {integrationState,copyIntegrationState} from '../bindings/browser/integration-state.js';
const mj=await loadMujoco();
const model=mj.MjModel.from_xml_string(`<mujoco><size nuserdata="2"/><worldbody>
<body name="marker" mocap="true" pos="0 0 1"/>
<body name="body"><joint name="joint" type="slide"/><geom size=".02" mass="1"/></body>
</worldbody><equality><weld body1="body" body2="marker" active="false"/></equality>
<actuator><general joint="joint" dyntype="filter" dynprm=".1"/></actuator></mujoco>`);
const live=new mj.MjData(model),scratch=new mj.MjData(model);
try{
 live.time=.125;
 live.qpos[0]=.01;live.qvel[0]=.25;live.ctrl[0]=.37;live.act[0]=.41;
 live.qacc_warmstart[0]=.53;live.qfrc_applied[0]=.67;live.xfrc_applied[6]=.73;
 live.mocap_pos[0]=.83;live.userdata[0]=.97;
 const before=integrationState(mj,model,live);
 assert(before);
 const method=copyIntegrationState(mj,model,live,scratch);
 assert(method);
 assert.deepEqual(integrationState(mj,model,scratch),before);
 mj.mj_step(model,scratch);
 assert.notDeepEqual(integrationState(mj,model,scratch),before);
 assert.deepEqual(integrationState(mj,model,live),before);
 assert.equal(copyIntegrationState({},model,live,scratch),null);
 console.log(JSON.stringify({passed:true,engine:mj.mj_versionString(),copy_method:method,
  state_spec:before.spec,state_length:before.values.length,native_copy_abi_available:typeof mj.mj_copyData==='function',
  checks:['time','qpos','qvel','activation','controls','warmstart','applied_forces','mocap','userdata',
   'full_integration_vector','independent_step','missing_capability_returns_unknown']}));
}finally{scratch.delete();live.delete();model.delete();}
