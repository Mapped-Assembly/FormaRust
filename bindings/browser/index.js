/** MuJoCo ABI and asset I/O only. Rust owns time, controls, action gates and receipts. */
import init, {Runtime,guided_turn,bind_model,check_neutral,verify_asset,prepare_model} from './pkg/forma_wasm.js';
import loadMujoco from '@mujoco/mujoco';
import {integrationState,copyIntegrationState} from './integration-state.js';
const slice=(array,index,count,scale=1)=>Array.from(array.slice(index,index+count),v=>v*scale);

// MuJoCo 4.1 returns a new Embind vector for every access to data.contact.
// Each vector.get() also returns a copy. Release both within this sample.
function forEachContact(state,limit,visit){
 const count=Math.min(state.ncon,limit);
 if(!count)return;
 const contacts=state.contact;
 try{
  for(let i=0;i<count;i++){
   const contact=contacts.get(i);
   try{visit(contact,i);}finally{contact.delete();}
  }
 }finally{contacts.delete();}
}

function hasSolverWarning(state){
 // The warning vector belongs to MjData. Only the get() results are owned.
 const warnings=state.warning;
 for(let i=0;i<warnings.size();i++){
  const warning=warnings.get(i);
  try{if(warning.number)return true;}finally{warning.delete();}
 }
 return false;
}

/** Load a complete pinned package from a Map of relative filenames to bytes. */
export async function openRuntime(files, packagePath='machine-package.json', taskPath='task.json', wasmOptions, diagnosticObserver, resume, engineOptions, stepTiming) {
 await init(wasmOptions);
 const json=path=>JSON.parse(new TextDecoder().decode(files.get(path)));
  const pkg=json(packagePath),task=taskPath?json(taskPath):null,config=json('configuration.json');
 const mj=engineOptions?await loadMujoco(engineOptions):await loadMujoco();let model,data,runtime;
 try {
  for(const artifact of config.artifacts){
   const path=artifact.path;
   const bytes=files.get(path);if(!bytes)throw Error(`Missing artifact: ${path}`);verify_asset(path,bytes,artifact.sha256);

  }
  const prepared=JSON.parse(prepare_model(JSON.stringify(config),new TextDecoder().decode(files.get(config.model))));
  mj.FS.mkdirTree('/scene');for(const [name,source] of Object.entries(prepared.assets))mj.FS.writeFile('/scene/'+name,files.get(source));
  mj.FS.writeFile('/scene/model.xml',prepared.xml);
  model=mj.MjModel.from_xml_path('/scene/model.xml');data=new mj.MjData(model);
   // The JS binding may stringify a null native name pointer. Check the model's
   // address first so unnamed entities use the same stable IDs as the native ABI.
   const name=(type,id)=>{
    const address=model[{1:'name_bodyadr',3:'name_jntadr',5:'name_geomadr',6:'name_siteadr',19:'name_actuatoradr'}[type]][id];
    return address<0||model.names[address]===0?`${type}_${id}`:mj.mj_id2name(model,type,id);
   };
  const bodyNames=Array.from({length:model.nbody},(_,i)=>name(1,i));
  const geomNames=Array.from({length:model.ngeom},(_,i)=>name(5,i));
  const siteNames=Array.from({length:model.nsite},(_,i)=>name(6,i));
  const metadata={joint_names:Array.from({length:model.njnt},(_,i)=>name(3,i)),actuator_names:Array.from({length:model.nu},(_,i)=>name(19,i))};
  for(const key of ['jnt_type','jnt_qposadr','jnt_dofadr','jnt_limited','jnt_range','actuator_trntype','actuator_trnid','actuator_dyntype','actuator_gaintype','actuator_biastype','actuator_gainprm','actuator_biasprm','actuator_gear','actuator_ctrllimited','actuator_ctrlrange','actuator_forcelimited','actuator_forcerange'])metadata[key]=Array.from(model[key]);
  const bindings=JSON.parse(bind_model(JSON.stringify(config),JSON.stringify(metadata)));
  for(const b of bindings){data.qpos[b.q]=b.neutral*b.factor;data.ctrl[b.a]=b.neutral*b.factor;}
  mj.mj_forward(model,data);
  check_neutral(JSON.stringify(config),JSON.stringify(metadata),JSON.stringify(bindings),new Float64Array(data.qfrc_bias));
   const initialPositions=Array.from(data.xpos),force=new mj.DoubleBuffer(6),velocity=new mj.DoubleBuffer(6);
  const feedback=(state=data)=>{
   const observations={max_penetration_mm:0,contact_pairs_complete:1,body_contact_pairs_complete:1,penetration_pairs_complete:1};
   for(const g of geomNames)observations[`geom:${g}:normal_force_n`]=0;
   // Rust sorts names by UTF-8 byte order (equivalent to Unicode scalar order).
   const compareNames=(a,b)=>{
    const aa=Array.from(a,c=>c.codePointAt(0)),bb=Array.from(b,c=>c.codePointAt(0));
    for(let j=0;j<Math.min(aa.length,bb.length);j++)if(aa[j]!==bb[j])return aa[j]-bb[j];
    return aa.length-bb.length;
   };
   const addPair=(prefix,names,normal)=>{
    names.sort(compareNames);
    const key=prefix+JSON.stringify(names);
    observations[key]=(observations[key]??0)+normal;
   };
   forEachContact(state,state.ncon,(c,i)=>{
    mj.mj_contactForce(model,state,i,force);
    observations.max_penetration_mm=Math.max(observations.max_penetration_mm,-c.dist*1000);
    const normal=Math.max(0,force.GetView()[0]),ids=[c.geom1,c.geom2];
    const names=ids.map(g=>geomNames[g]);
    if(names.every(n=>typeof n==='string')){
     addPair('contact:',names,normal);
     const depth=Math.max(0,-c.dist*1000);
     if(depth>0){const key='penetration_pair_mm:'+JSON.stringify(names);observations[key]=Math.max(observations[key]??0,depth);}
     const bodies=ids.map(g=>bodyNames[model.geom_bodyid[g]]);
     if(bodies.every(n=>typeof n==='string'))addPair('body_contact:',bodies,normal);
     else observations.body_contact_pairs_complete=0;
    }else{
     observations.contact_pairs_complete=0;
     observations.body_contact_pairs_complete=0;
     observations.penetration_pairs_complete=0;
    }
    for(const g of ids)if(g>=0)observations[`geom:${geomNames[g]}:normal_force_n`]+=normal;
   });
   // Match native feedback's order of operations, including the last bit
   // of travel for a part rotating off-axis.
   for(let i=1;i<model.nbody;i++){
    let squared=0;
    for(let k=0;k<3;k++){
     const position=state.xpos[i*3+k],delta=position-initialPositions[i*3+k];
     observations[`body:${bodyNames[i]}:${'xyz'[k]}_mm`]=position*1000;
     squared+=delta*delta;
    }
    observations[`body:${bodyNames[i]}:travel_mm`]=Math.sqrt(squared)*1000;
   }
    for(let i=1;i<model.nbody;i++)for(let k=0;k<9;k++)observations[`body:${bodyNames[i]}:rotation_${k}`]=state.xmat[i*9+k];
    for(let i=1;i<model.nbody;i++){
     mj.mj_objectVelocity(model,state,1,i,velocity,false);
     const v=velocity.GetView();
     observations[`body:${bodyNames[i]}:linear_speed_m_s`]=Math.sqrt(v[3]*v[3]+v[4]*v[4]+v[5]*v[5]);
     observations[`body:${bodyNames[i]}:angular_speed_rad_s`]=Math.sqrt(v[0]*v[0]+v[1]*v[1]+v[2]*v[2]);
    }
   for(let i=0;i<model.nsite;i++){for(let k=0;k<3;k++)observations[`site:${siteNames[i]}:${'xyz'[k]}_mm`]=state.site_xpos[i*3+k]*1000;for(let k=0;k<9;k++)observations[`site:${siteNames[i]}:rotation_${k}`]=state.site_xmat[i*9+k];}
   const joints=[];for(let j=0;j<model.njnt;j++)if(model.jnt_limited[j]&&[2,3].includes(model.jnt_type[j]))joints.push([state.qpos[model.jnt_qposadr[j]],model.jnt_range[j*2],model.jnt_range[j*2+1],model.jnt_type[j]===3?Math.PI/180:.001]);
   let fault=null;if(!Array.from(state.qpos).every(Number.isFinite)||!Array.from(state.qvel).every(Number.isFinite))fault='Nonfinite native state';
   if(hasSolverWarning(state))fault='MuJoCo solver warning';
   return {time_s:state.time,positions:Object.fromEntries(bindings.map(b=>[b.id,state.qpos[b.q]/b.factor])),observations,joints,fault};
  };
   // Optional wall-clock attribution for benchmarks. Scratch previews are excluded.
   const stepData=(state,controls)=>{
   const profile=stepTiming && state===data;
   const before=profile?performance.now():0;
   const values=JSON.parse(controls);for(const b of bindings)state.ctrl[b.a]=values[b.id]*b.factor;
   mj.mj_step(model,state);mj.mj_forward(model,state);
   const advanced=profile?performance.now():0;
   const serialized=JSON.stringify(feedback(state));
   if(profile)stepTiming(advanced-before,performance.now()-advanced,serialized.length);
   return serialized;
   };
       // Optional trusted-host recorder sees detached diagnostic samples, including rejected
       // samples. It cannot edit the serialized feedback passed to the Rust scheduler.
       const step=controls=>{
        const serialized=stepData(data,controls);
        diagnosticObserver?.(JSON.parse(serialized), controls);
        return serialized;
       };
   const text=path=>new TextDecoder().decode(files.get(path));
   runtime=task?new Runtime(text(packagePath),text(taskPath),text('configuration.json'),model.opt.timestep,JSON.stringify(feedback()),step):
     Runtime.interactive(text(packagePath),text('configuration.json'),text('observation.json'),model.opt.timestep,JSON.stringify(feedback()),step,
      JSON.stringify(Object.fromEntries(geomNames.map((g,i)=>[g,bodyNames[model.geom_bodyid[i]]]))));
   // Only restore into a newly validated machine. Forward derives the display
   // frame without stepping. Reinstall the saved solver state before resuming.
   let guided;
   if(resume){
    const {manifest,checkpoint}=resume;
    if(config.cad_source_sha256!==manifest.cad_source_sha256)throw Error('CAD source pin mismatch');
    const saved=JSON.parse(checkpoint).simulation,values=saved.integration;
    const spec=mj.mjtState.mjSTATE_INTEGRATION.value;
    if(!task||task.factory||mj.mj_versionString()!=='4.1.0'||spec!==32767||
       !Array.isArray(values)||values.length!==mj.mj_stateSize(model,spec)||!values.every(Number.isFinite))
      throw Error('Incompatible MuJoCo integration state');
    mj.mj_setState(model,data,values,spec);
    mj.mj_forward(model,data);
    if(data.ncon)throw Error('Contact checkpoint unsupported');
    mj.mj_setState(model,data,values,spec);
    const actual=integrationState(mj,model,data);
    if(!actual||actual.values.some((x,i)=>x!==values[i]))throw Error('Incomplete integration restore');
    for(const b of bindings){
     if(Math.abs(data.ctrl[b.a]-saved.controls[b.id]*b.factor)>1e-10)
      throw Error('Controller and actuator disagree');
    }
    guided=runtime.restore_job(JSON.stringify(manifest),checkpoint,JSON.stringify(feedback()));
   }
   const pin=pkg.adapter.configuration_sha256,meshes={},geoms=[],bodies=[];
  for(let i=1;i<model.nbody;i++)bodies.push({index:i,parent:model.body_parentid[i],name:bodyNames[i]});
  for(let i=0;i<model.ngeom;i++){
   if(![0,1,2].includes(model.geom_group[i]))continue;
   const type=model.geom_type[i],mesh=model.geom_dataid[i];
   if(type===7&&!meshes[mesh])meshes[mesh]={positions:slice(model.mesh_vert,model.mesh_vertadr[mesh]*3,model.mesh_vertnum[mesh]*3,1000),indices:slice(model.mesh_face,model.mesh_faceadr[mesh]*3,model.mesh_facenum[mesh]*3)};
   geoms.push({id:geomNames[i],body:model.geom_bodyid[i],type,mesh_id:String(mesh),position_mm:slice(model.geom_pos,i*3,3,1000),quaternion:slice(model.geom_quat,i*4,4),size_mm:slice(model.geom_size,i*3,3,1000),color:model.geom_matid[i]>=0?slice(model.mat_rgba,model.geom_matid[i]*4,4):slice(model.geom_rgba,i*4,4)});
  }
  const trajectory=(goal,plan)=>{
     const requestText=text('observation.json'),request=JSON.parse(requestText);
     const scratch=new mj.MjData(model);
     let fkData=null;
     try{
      const copyMethod=copyIntegrationState(mj,model,data,scratch);
      if(!copyMethod)return {status:'unavailable',executed:false,preview_only:true,path_verified:false,reason:'Complete scratch integration-state copy unavailable'};
      fkData=new mj.MjData(model);
      const fk=values=>{
       const site=siteNames.indexOf(request.scope.tcp_site);
       if(site<0)throw Error('Missing TCP site in compiled model');
       if(!copyIntegrationState(mj,model,data,fkData))throw Error('Complete scratch integration-state copy unavailable');
       for(const [id,value] of Object.entries(JSON.parse(values))){
        const b=bindings.find(b=>b.id===id);if(!b)throw Error('Unknown Cartesian axis');fkData.qpos[b.q]=value;
       }
       mj.mj_kinematics(model,fkData);
       return JSON.stringify({position:slice(fkData.site_xpos,site*3,3),tool_z:[0,1,2].map(i=>fkData.site_xmat[site*9+i*3+2])});
      };
      const reset=()=>{
       // Integration-state copies omit warning counters from previous candidates.
       mj.mj_resetData(model,scratch);
       if(!copyIntegrationState(mj,model,data,scratch))throw Error('Complete scratch integration-state copy unavailable');
      };
      const result=JSON.parse(runtime.check_trajectory_feasibility(requestText,JSON.stringify(goal),fk,
       controls=>stepData(scratch,controls),plan?reset:undefined));
      result.integration_state_copy=copyMethod;
      return result;
     }finally{fkData?.delete();scratch.delete();}
    };
  let disposed=false;
  return {
   model:{format:'forma.physics-scene',units:'mm',up_axis:'Z',handedness:'right',configuration_sha256:pin,bodies,meshes,geoms},
    engineVersion:mj.mj_versionString(),
    // A bounded external load on one simulated axis, never a commanded pose.
    ...(resume?{
     guidedTurn:()=>guided?JSON.parse(guided):null,
     answerTurn(submission,recover=false){
      if(!guided)throw Error('No guided turn');
      guided=guided_turn(guided,submission?JSON.stringify(submission):undefined,recover);
     },
     saveJob(previous){
      if(data.ncon)throw Error('Wait until contact ends before saving');
      const state=integrationState(mj,model,data);
      if(!state)throw Error('Missing complete integration state');
      return runtime.save_job(JSON.stringify(resume.manifest),previous,guided,JSON.stringify(state.values));
     },
     applyLoad(axis,value){
     const b=bindings.find(b=>b.id===axis);
     if(!b||JSON.parse(runtime.snapshot()).status!=='paused'||
        !Number.isFinite(value)||Math.abs(value)>5)throw Error('Invalid simulation load');
     data.qfrc_applied[b.d]+=value;
    }}:{}),
    integrationState:()=>integrationState(mj,model,data),
   start:()=>runtime.start(),pause:()=>runtime.pause(),cancel:()=>runtime.cancel(),advance:seconds=>runtime.advance(seconds),snapshot:()=>JSON.parse(runtime.snapshot()),
    faultDiagnostic:()=>JSON.parse(runtime.fault_diagnostic()),
    observe:request=>JSON.parse(runtime.observe(JSON.stringify(request))),
    dispatch:action=>JSON.parse(runtime.dispatch(JSON.stringify(action))),
    setGripper:(action,request)=>JSON.parse(runtime.set_gripper(JSON.stringify(action),JSON.stringify(request))),
    settle:(epoch,revision)=>JSON.parse(runtime.settle(epoch,BigInt(revision))),
    wait:(epoch,revision,seconds)=>runtime.wait(epoch,BigInt(revision),seconds),
    checkTrajectoryFeasibility:goal=>trajectory(goal,false),
    planTrajectory:goal=>trajectory(goal,true),
    checkGraspFeasibility:(goal)=>{
     // The observation request was pinned at runtime creation, not supplied by the agent.
     const requestText=text('observation.json'),request=JSON.parse(requestText);
     const scratch=new mj.MjData(model);
     let dynamicData=null;
     try{
      const site=siteNames.indexOf(request.scope.tcp_site);
      if(site<0)throw Error('Missing TCP site in compiled model');
      const roots=new Set();
      for(let j=0;j<model.njnt;j++)if(bindings.some(b=>b.q===model.jnt_qposadr[j]))roots.add(model.jnt_bodyid[j]);
      const robotBodies=bodyNames.filter((_,i)=>{
       let ancestor=i;
       while(ancestor!==0){if(roots.has(ancestor))return true;ancestor=model.body_parentid[ancestor];}
       return false;
      });
       const fk=values=>{
        if(!copyIntegrationState(mj,model,data,scratch))throw Error('Complete scratch integration-state copy unavailable');
       for(const [id,value] of Object.entries(JSON.parse(values))){
        const b=bindings.find(b=>b.id===id);if(!b)throw Error('Unknown Cartesian axis');scratch.qpos[b.q]=value;
       }
       mj.mj_kinematics(model,scratch);
       return JSON.stringify({position:slice(scratch.site_xpos,site*3,3),tool_z:[0,1,2].map(i=>scratch.site_xmat[site*9+i*3+2])});
      };
       const collision=values=>{
        if(!copyIntegrationState(mj,model,data,scratch))throw Error('Complete scratch integration-state copy unavailable');
       for(const [id,value] of Object.entries(JSON.parse(values))){
        const b=bindings.find(b=>b.id===id);if(!b)throw Error('Unknown preview axis');scratch.qpos[b.q]=value*b.factor;
       }
       mj.mj_forward(model,scratch);
       const contacts=[];
       let complete=scratch.ncon<=4096&&!hasSolverWarning(scratch);
       forEachContact(scratch,4096,contact=>{
        const ids=[contact.geom1,contact.geom2];
        if(!ids.every(g=>g>=0&&g<geomNames.length)||!Number.isFinite(contact.dist)){complete=false;return;}
        contacts.push({geoms:ids.map(g=>geomNames[g]),bodies:ids.map(g=>bodyNames[model.geom_bodyid[g]]),distance_m:contact.dist});
       });
       return JSON.stringify({complete,contacts,robot_bodies:robotBodies});
      };
      // A complete engine copy is required for a dynamic prediction. Never silently
      // substitute qpos-only state if this browser build lacks the ABI function.
       let dynamicStep,copyMethod=null;
       if(goal.dynamic){
        dynamicData=new mj.MjData(model);
        copyMethod=copyIntegrationState(mj,model,data,dynamicData);
        if(copyMethod)dynamicStep=controls=>stepData(dynamicData,controls);
       }
       const result=JSON.parse(runtime.check_grasp_feasibility(requestText,JSON.stringify(goal),fk,collision,dynamicStep));
       if(result.dynamic)result.dynamic.integration_state_copy=copyMethod;
       return result;
     }finally{scratch.delete();dynamicData?.delete();}
    },
    checkReachability:(request,goal)=>{
     const scratch=new mj.MjData(model);
     try{
      scratch.qpos.set(data.qpos);
      const site=siteNames.indexOf(request.scope.tcp_site);
      if(site<0)throw Error('Missing TCP site in compiled model');
      return JSON.parse(runtime.check_reachability(JSON.stringify(request),JSON.stringify(goal),values=>{
       for(const [id,value] of Object.entries(JSON.parse(values))){
        const binding=bindings.find(b=>b.id===id);if(!binding)throw Error('Unknown Cartesian axis');
        scratch.qpos[binding.q]=value;
       }
       mj.mj_kinematics(model,scratch);
       return JSON.stringify({position:slice(scratch.site_xpos,site*3,3),tool_z:[0,1,2].map(i=>scratch.site_xmat[site*9+i*3+2])});
      }));
     }finally{scratch.delete();}
    },
   frame:()=>({provenance:'simulated-ground-truth',configuration_sha256:pin,time_s:data.time,bodies:bodies.map(b=>({index:b.index,position_mm:slice(data.xpos,b.index*3,3,1000),rotation:slice(data.xmat,b.index*9,9)}))}),
    dispose:()=>{if(!disposed){disposed=true;runtime.free();force.delete();velocity.delete();data.delete();model.delete();}}
  };
 }catch(e){runtime?.free();data?.delete();model?.delete();throw e;}
}

/** Browser handle: commands go to the Rust runtime worker; snapshots are read-only. */
export function openWorkerRuntime(files,packagePath,taskPath,embedded){
 return new Promise((resolve,reject)=>{
  const worker=embedded?new Worker(embedded.workerUrl):new Worker(new URL('./worker.js',import.meta.url),{type:'module'});let current,frame,ready=false,error;
  worker.onerror=e=>{error=e.message;if(!ready){worker.terminate();reject(Error(error));}};
  worker.onmessage=({data})=>{
   if(data.error){error=data.error;if(!ready){worker.terminate();reject(Error(error));}return;}
   current=data.snapshot;frame=data.frame;
   if(data.model){ready=true;resolve({model:data.model,engineVersion:data.engineVersion,
    start:()=>worker.postMessage({command:'start'}),pause:()=>worker.postMessage({command:'pause'}),cancel:()=>worker.postMessage({command:'cancel'}),
    snapshot:()=>({...current,error:error??current.error}),frame:()=>frame,dispose:()=>worker.terminate()});}
  };
  worker.postMessage({command:'load',files,packagePath,taskPath,forma:embedded?.forma,mujoco:embedded?.mujoco});
 });
}

/** Initialize WASM once for synchronous document switches and input events. */
export async function sceneFactory(){
 await init();
 const {Scene}=await import('./pkg/forma_wasm.js');
 return (document,id)=>new Scene(JSON.stringify(document),id);
}

/** Load the existing Rust scene editor through the same WASM binary. */
export async function openScene(document,id){
 return (await sceneFactory())(document,id);
}
