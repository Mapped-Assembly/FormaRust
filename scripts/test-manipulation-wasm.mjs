/** Scripted reference client; the WASM Rust core owns all IK, action gates and physics stepping. */
import assert from 'node:assert/strict';
import {readFile,writeFile} from 'node:fs/promises';
import {resolve,join} from 'node:path';
import {openRuntime} from '../bindings/browser/index.js';
const [fixture,output]=process.argv.slice(2).map(p=>resolve(p));
const load=async name=>JSON.parse(await readFile(join(fixture,name),'utf8'));
const config=await load('configuration.json'),pkg=await load('machine-package.json'),request=await load('observation.json');
const files=new Map();
for(const path of new Set(['configuration.json','machine-package.json','observation.json',...config.artifacts.map(a=>a.path)])){
 files.set(path,await readFile(join(fixture,path)));
}
const wasm=await readFile(new URL('../bindings/browser/pkg/forma_wasm_bg.wasm',import.meta.url));
let runtime,initial,final;
const trace=[];
try{
 runtime=await openRuntime(files,'machine-package.json',null,{module_or_path:wasm});
 const observe=()=>{const observation=runtime.observe(request);trace.push({op:'observe',observation});return observation;};
 initial=observe();let state=initial,sequence=0;
 const dispatch=(action_id,parameters={})=>{
  const action={request_id:`wasm-${sequence++}`,epoch:state.identity.epoch,expected_revision:state.identity.runtime_revision,action_id,parameters};
  const receipt=action_id==='arm_joints'?runtime.dispatch(action):runtime.setGripper(action,request);
  trace.push({op:action_id==='arm_joints'?'dispatch':'set_gripper',action,receipt});
  assert.equal(receipt.status,'completed');state=observe();
 };
 const move=point=>{
  const goal={position_scene_m:point,tool_z_scene:[0,1,0]};
  const solved=runtime.checkReachability(request,goal);trace.push({op:'check_reachability',goal,solved});
  assert.deepEqual(runtime.observe(request),state,'Scratch IK changed live state');
  const definition=pkg.actions.find(a=>a.action_id===config.cartesian.action_id);
  const parameters=Object.fromEntries(Object.entries(definition.parameter_axes).map(([p,axis])=>[p,solved.targets[axis]]));
  dispatch(definition.action_id,parameters);
  assert(Math.hypot(...state.tcp_scene_m.map((v,i)=>v-point[i]))<=.002);
 };
 const wait=seconds=>{runtime.wait(state.identity.epoch,state.identity.runtime_revision,seconds);state=observe();};
 const position=()=>state.objects.cube.body_origin_scene_m;
 const forces=()=>state.gripper_contact_force_n.cube;
 const source=position(),target=initial.objects.target.body_origin_scene_m;
 assert.throws(()=>runtime.checkReachability(request,{position_scene_m:[10,10,10],tool_z_scene:[0,1,0]}));
 assert.deepEqual(runtime.observe(request),state);
 dispatch('open_gripper');
 move([source[0],.07,source[2]]);move([source[0],.015,source[2]]);
 dispatch('close_gripper',{position:0});assert(Math.min(...forces())>=.01);
 move([source[0],.07,source[2]]);
 for(let i=0;i<10;i++){wait(.05);assert(position()[1]-source[1]>.035);assert(Math.min(...forces())>=.01);}
 move([target[0],.07,target[2]]);assert(Math.min(...forces())>=.01);
 move([target[0],.015,target[2]]);dispatch('open_gripper');move([target[0],.07,target[2]]);
 let settled=0;
 for(let i=0;i<100&&settled<.5;i++){
  wait(.02);const object=state.objects.cube;
  const good=Math.max(...forces())<.01&&object.linear_speed_m_s<.01&&object.angular_speed_rad_s<.1
   &&Math.abs(position()[1]-.015)<.008&&Math.hypot(position()[0]-target[0],position()[2]-target[2])<.025;
  settled=good?settled+.02:0;
 }
 assert(settled>=.5);final=state;
 await writeFile(output,JSON.stringify({passed:true,host:'wasm',engine:runtime.engineVersion,initial,final,settled_s:settled,trace},null,2));
 console.log('PASS WASM contact/lift/retention/release/settling');
}catch(error){
 await writeFile(output,JSON.stringify({passed:false,error:String(error),host:'wasm',initial,final,trace},null,2));
 throw error;
}finally{runtime?.dispose();}
