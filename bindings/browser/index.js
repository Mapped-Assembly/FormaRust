/** MuJoCo ABI and asset I/O only. Rust owns time, controls, action gates and receipts. */
import init, {Runtime,GuardedRuntime,DeliveryTrial,LivePackage,LiveFiles,guided_turn,bind_model,check_neutral,verify_asset,prepare_model} from './pkg/forma_wasm.js';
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

function geomColor(model,i) {
 const material=model.geom_matid[i];
 return material>=0?slice(model.mat_rgba,material*4,4):slice(model.geom_rgba,i*4,4);
}

// One row per compiled geom, including hidden rows to preserve diagnostic
// indices. Only requested for HTML. Never copy mesh buffers into the archive.
function htmlGeometry(model,pin) {
 const roles=10; // MuJoCo 4.1 mjNTEXROLE
 const geoms=Array.from({length:model.ngeom},(_,i)=>{
  const material=model.geom_matid[i],kind=model.geom_type[i];
  return {group:model.geom_group[i],body:model.geom_bodyid[i],kind,
   size:slice(model.geom_size,3*i,3),color:geomColor(model,i),
   textured:material>=0 && model.mat_texid.subarray(material*roles,(material+1)*roles).some(id=>id>=0),
   mesh_faces:kind===7 ? model.mesh_facenum[model.geom_dataid[i]] ?? 0 : 0};
 });
 return {configuration_sha256:pin,geoms};
}

/** Share mesh extraction and live rigid transforms with the free-rotor lab.
 * MuJoCo can fuse fixed components into the world for single-joint models. */
export function physicsScene(model,data,bodyNames,geomNames,pin,includeWorld=false){
  const meshes={},geoms=[],bodies=[];
  for(let i=includeWorld?0:1;i<model.nbody;i++)bodies.push({index:i,parent:model.body_parentid[i],name:bodyNames[i]});
  for(let i=0;i<model.ngeom;i++){
   if(![0,1,2].includes(model.geom_group[i]))continue;
   const type=model.geom_type[i],mesh=model.geom_dataid[i];
   if(type===7&&!meshes[mesh])meshes[mesh]={positions:slice(model.mesh_vert,model.mesh_vertadr[mesh]*3,model.mesh_vertnum[mesh]*3,1000),indices:slice(model.mesh_face,model.mesh_faceadr[mesh]*3,model.mesh_facenum[mesh]*3)};
   geoms.push({id:geomNames[i],body:model.geom_bodyid[i],type,mesh_id:String(mesh),position_mm:slice(model.geom_pos,i*3,3,1000),quaternion:slice(model.geom_quat,i*4,4),size_mm:slice(model.geom_size,i*3,3,1000),color:geomColor(model,i)});
  }
  return {
   model:{format:'forma.physics-scene',units:'mm',up_axis:'Z',handedness:'right',configuration_sha256:pin,bodies,meshes,geoms},
   frame:()=>({provenance:'simulated-ground-truth',configuration_sha256:pin,time_s:data.time,bodies:bodies.map(b=>({index:b.index,position_mm:slice(data.xpos,b.index*3,3,1000),rotation:slice(data.xmat,b.index*9,9)}))}),
  };
}

function liveInputs(files) {
 const inputs = new LiveFiles();
 try {
  for (const [path,bytes] of files) inputs.add(path,bytes);
  return inputs;
 } catch (error) {
  inputs.free();
  throw error;
 }
}

/** Check a new workcell folder with the same profile used for reopening. */
export async function validateWorkcell(files, wasmOptions) {
 await init(wasmOptions);
 liveInputs(files).validate();
}

// A measurement-only checkpoint has no mechanical state or graphics.
// Keep the archive alive until the worker relinquishes clock ownership.
function openMeasurements(archive, initial) {
  let state = JSON.parse(initial);
  const model = {format:'forma.measurements', configuration_sha256:state.target.configuration_sha256};
  function stepLive(count=1) {
    archive.study_steps(count);
    state = JSON.parse(archive.study_snapshot());
  }
  // Pacing only. The model increments by whole days, never by elapsed seconds.
  let elapsed=0;
  return {
    model,frame:()=>state.study,stepLive,engineVersion:state.engine,axes:[],assets:[],
    snapshot:()=>({...state}),
    advance(seconds) {
      elapsed+=seconds;
      if (elapsed>=.75) {
        elapsed-=.75;
        stepLive();
      }
    },
    htmlGeometry:()=>null,
    saveLive(steps) {
      if (steps.length) throw Error('A study has no pending machine commands.');
      return archive.save_study();
    },
    dispose:()=>archive.free(),
  };
}

/** Stage a checkpoint in a disposable worker before publishing its first frame. */
export async function openLive(bytes, wasmOptions, engineOptions, policy) {
 await init(wasmOptions);
 const archive = new LivePackage(bytes);
 let candidate, retained=false;
 try {
  const study = archive.study_snapshot();
  if (study) {
    if (policy) throw Error('A material study cannot accept machine commands.');
    candidate = openMeasurements(archive, study);
    retained=true;
    return candidate;
  }
  const files = new Map(JSON.parse(archive.names())
    .map(name => [name,archive.file(name)]));
  candidate = await openRuntime(files,'machine-package.json',null,undefined,undefined,undefined,engineOptions ? {...engineOptions} : undefined);
  candidate.restoreLive(archive);
  if (candidate.cartesian) candidate.cartesian.world_sha256 = archive.world_sha256();
  if (policy) {
    // Start an independent trial from a verified first goal. No stored session
    // or existing action may be adopted as the local agent's authority.
    const verified = candidate.snapshot();
    if (verified.lineage?.length || archive.tick() !== 0 || verified.requests.length !== 1 ||
        verified.requests[0].target?.instance_id !== policy.instance)
      throw Error('Local policy requires the initial selected-machine checkpoint.');
    candidate.dispose();
    candidate = await openRuntime(files,'machine-package.json',null,undefined,undefined,undefined,engineOptions ? {...engineOptions} : undefined);
    const binding = candidate.agent({op:'attach',instance_id:policy.instance,
      nonce:crypto.randomUUID(),revision:candidate.snapshot().runtime_revision});
    const session_id = binding.session_id;
    const reading = candidate.agent({op:'observe',session_id});
    candidate.agent({op:'goal',session_id,revision:reading.revision,position:policy.position});
    candidate.stopPolicy = () => candidate.agent({op:'stop',session_id});
  }
  candidate.pendingProgram = JSON.parse(archive.pending());
  return candidate;
 } catch (error) {
  candidate?.dispose();
  throw error;
 } finally { if (!retained) archive.free(); }
}

/** Load a complete pinned package from a Map of relative filenames to bytes. */
export async function openRuntime(files, packagePath='machine-package.json', taskPath='task.json', wasmOptions, diagnosticObserver, resume, engineOptions, stepTiming) {
 return loadMachine(files,packagePath,taskPath,wasmOptions,engineOptions,{diagnosticObserver,resume,stepTiming});
}

/** Start a task that can advance only by independently verified fixed ticks. */
export async function openGuardedRuntime(files, guard, wasmOptions, engineOptions) {
 const guardText=JSON.stringify(guard);
 if(!guardText)throw Error('A motion guard is required');
 return loadMachine(files,'machine-package.json','task.json',wasmOptions,engineOptions,{guardText});
}

async function loadMachine(files,packagePath,taskPath,wasmOptions,engineOptions,{diagnosticObserver,resume,stepTiming,guardText}) {
 await init(wasmOptions);
 const text=path=>new TextDecoder().decode(files.get(path));
 const json=path=>JSON.parse(text(path));
 const configText=text('configuration.json');
 const pkg=json(packagePath),task=taskPath?json(taskPath):null,config=JSON.parse(configText);
 const mj=engineOptions?await loadMujoco(engineOptions):await loadMujoco();
 let model,data,runtime,scratchData,force,velocity,disposed=false;
 function dispose(){
  if(disposed)return;
  disposed=true;
  runtime?.free();force?.delete();velocity?.delete();scratchData?.delete();data?.delete();model?.delete();
 }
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
  const metadata={joint_bodies:Array.from(model.jnt_bodyid,i=>bodyNames[i]),joint_names:Array.from({length:model.njnt},(_,i)=>name(3,i)),actuator_names:Array.from({length:model.nu},(_,i)=>name(19,i))};
  const guidedGeometry = config.live_assembly || config.live_assay || config.live_routing || config.live_production;
  if(config.truck_dispatch || config.transfer_contacts || config.live_program || config.live_process || guidedGeometry){
    Object.assign(metadata,{body_names:bodyNames,geom_names:geomNames,neq:model.neq,ntendon:model.ntendon,gravity:Array.from(model.opt.gravity)});
    for(const key of ['geom_contype','geom_conaffinity','body_parentid','body_pos','body_quat','qpos0','jnt_bodyid','jnt_axis','jnt_pos','geom_bodyid','geom_type','geom_size','geom_pos','geom_quat'])metadata[key]=Array.from(model[key]);
  }
  if(guidedGeometry){
    Object.assign(metadata,{npair:model.npair,nexclude:model.nexclude,nmocap:model.nmocap});
    for(const key of ['qpos_spring','jnt_stiffness','jnt_stiffnesspoly','body_gravcomp','body_mass','dof_frictionloss'])metadata[key]=Array.from(model[key]);
  }
  if(config.live_program){
    Object.assign(metadata,{site_names:siteNames});
    for(const key of ['site_bodyid','site_pos','wrap_type','wrap_objid','tendon_stiffness','tendon_stiffnesspoly',
      'tendon_damping','tendon_dampingpoly','tendon_frictionloss','tendon_armature','tendon_lengthspring',
      'tendon_limited'])metadata[key]=Array.from(model[key]);
  }
  if(config.instance_controls)metadata.body_parents=Object.fromEntries(bodyNames.slice(1).map((body,i)=>[body,bodyNames[model.body_parentid[i+1]]]));
  for(const key of ['jnt_type','jnt_qposadr','jnt_dofadr','jnt_limited','jnt_range','actuator_trntype','actuator_trnid','actuator_dyntype','actuator_gaintype','actuator_biastype','actuator_gainprm','actuator_biasprm','actuator_gear','actuator_ctrllimited','actuator_ctrlrange','actuator_forcelimited','actuator_forcerange'])metadata[key]=Array.from(model[key]);
  const bindings=JSON.parse(bind_model(JSON.stringify(config),JSON.stringify(metadata)));
  for(const b of bindings){
    if(!b.velocity)data.qpos[b.q]=b.neutral*b.factor;
    data.ctrl[b.a]=b.neutral*b.factor;
  }
  mj.mj_forward(model,data);
  check_neutral(JSON.stringify(config),JSON.stringify(metadata),JSON.stringify(bindings),new Float64Array(data.qfrc_bias));
   const initialPositions=Array.from(data.xpos);
   force=new mj.DoubleBuffer(6);velocity=new mj.DoubleBuffer(6);
  // One slot table per runtime. All live and scratch steps exchange Float64Array
  // packets. Construct named objects only for initial state, restores and recorders.
  const dense=['max_penetration_mm','contact_pairs_complete','body_contact_pairs_complete','penetration_pairs_complete'];
  // Read the unwrapped passive hinge position verified by bind_model.
  const spindle=config.live_process?.equipment.roll;
  const angle=spindle?metadata.jnt_qposadr[metadata.joint_bodies.indexOf(spindle)]:null;
  if(angle!=null)dense.push(`body:${spindle}:angle_rad`);
  for(const g of geomNames)dense.push(`geom:${g}:normal_force_n`);
  for(let i=1;i<model.nbody;i++){
    for(const k of 'xyz')dense.push(`body:${bodyNames[i]}:${k}_mm`);
    dense.push(`body:${bodyNames[i]}:travel_mm`);
    for(let k=0;k<9;k++)dense.push(`body:${bodyNames[i]}:rotation_${k}`);
    dense.push(`body:${bodyNames[i]}:linear_speed_m_s`,`body:${bodyNames[i]}:angular_speed_rad_s`);
  }
  for(const site of siteNames){
    for(const k of 'xyz')dense.push(`site:${site}:${k}_mm`);
    for(let k=0;k<9;k++)dense.push(`site:${site}:rotation_${k}`);
  }
  const limited=[];
  for(let j=0;j<model.njnt;j++)if(model.jnt_limited[j]&&[2,3].includes(model.jnt_type[j]))
    limited.push([model.jnt_qposadr[j],model.jnt_range[j*2],model.jnt_range[j*2+1],model.jnt_type[j]===3?Math.PI/180:.001]);
  const layout={axes:bindings.map(b=>b.id),observations:dense,joints:limited.length,pairs:[]};
  const start=2+bindings.length+4*limited.length, end=start+dense.length;
  let packet=new Float64Array(end);
  const pairSlots=new Map(), signature=new Map(), active=new Map();
  const geomBodies=Array.from(model.geom_bodyid,g=>bodyNames[g]);
  function pairSlot(key){
    if(!pairSlots.has(key))pairSlots.set(key,layout.pairs.push(key)-1);
    return pairSlots.get(key);
  }
  // Native sorts contact IDs by Unicode scalar order. Encode each pair once,
  // including names with quotes or non-BMP characters.
  function ordered(a,b){
    const x=Array.from(a,c=>c.codePointAt(0)),y=Array.from(b,c=>c.codePointAt(0));
    let i=0;
    while(i<x.length && x[i]===y[i])i++;
    return JSON.stringify(i===x.length || (i<y.length && x[i]<y[i]) ? [a,b] : [b,a]);
  }
  function pair(a,b){
    const id=Math.min(a,b)*geomNames.length+Math.max(a,b);
    if(!signature.has(id)){
      const g=ordered(geomNames[a],geomNames[b]);
      signature.set(id,[pairSlot('contact:'+g),pairSlot('penetration_pair_mm:'+g),
        pairSlot('body_contact:'+ordered(geomBodies[a],geomBodies[b]))]);
    }
    return signature.get(id);
  }
  function pack(state){
    const warned=hasSolverWarning(state);
    const q=state.qpos, v=state.qvel;
    packet[0]=state.time;
    packet[1]=warned?2:(!q.every(Number.isFinite)||!v.every(Number.isFinite)?1:0);
    let k=2;
    for(const b of bindings)packet[k++]=(b.velocity?v[b.d]:q[b.q])/b.factor;
    for(const [addr,lo,hi,factor] of limited){
      packet[k++]=q[addr];packet[k++]=lo;packet[k++]=hi;packet[k++]=factor;
    }
    packet[k++]=0;packet[k++]=1;packet[k++]=1;packet[k++]=1;
    if(angle!=null)packet[k++]=q[angle];
    const forces=k;
    packet.fill(0,k,k+geomNames.length);
    k+=geomNames.length;
    active.clear();
    forEachContact(state,state.ncon,(c,i)=>{
      mj.mj_contactForce(model,state,i,force);
      const normal=Math.max(0,force.GetView()[0]), depth=Math.max(0,-c.dist*1000);
      const a=c.geom1,b=c.geom2;
      packet[start]=Math.max(packet[start],depth);
      if(a>=0)packet[forces+a]+=normal;
      if(b>=0)packet[forces+b]+=normal;
      if(a<0||b<0){
        packet[start+1]=packet[start+2]=packet[start+3]=0;
        return;
      }
      const [contact,penetration,body]=pair(a,b);
      active.set(contact,(active.get(contact)??0)+normal);
      active.set(body,(active.get(body)??0)+normal);
      if(depth>0)active.set(penetration,Math.max(active.get(penetration)??0,depth));
    });
    // Materializing the Embind contact vector can grow MuJoCo's WASM
    // memory. Earlier typed views are then detached, even in the same tick.
    const p=state.xpos, R=state.xmat;
    for(let i=1;i<bodyNames.length;i++){
      let squared=0;
      for(let j=i*3;j<i*3+3;j++){
        const position=p[j], delta=position-initialPositions[j];
        packet[k++]=position*1000;
        squared+=delta*delta;
      }
      packet[k++]=Math.sqrt(squared)*1000;
      for(let j=i*9;j<i*9+9;j++)packet[k++]=R[j];
      mj.mj_objectVelocity(model,state,1,i,velocity,false);
      const vel=velocity.GetView();
      packet[k++]=Math.sqrt(vel[3]*vel[3]+vel[4]*vel[4]+vel[5]*vel[5]);
      packet[k++]=Math.sqrt(vel[0]*vel[0]+vel[1]*vel[1]+vel[2]*vel[2]);
    }
    if(siteNames.length){
      const pos=state.site_xpos,rot=state.site_xmat;
      for(let i=0;i<siteNames.length;i++){
        for(let j=i*3;j<i*3+3;j++)packet[k++]=pos[j]*1000;
        for(let j=i*9;j<i*9+9;j++)packet[k++]=rot[j];
      }
    }
    if(k!==end)throw Error('Feedback slot mismatch');
    const length=end+2*active.size;
    if(packet.length<length){
      const larger=new Float64Array(length);
      larger.set(packet);packet=larger;
    }
    for(const [id,value] of active){packet[k++]=id;packet[k++]=value;}
    return packet.length===k?packet:packet.subarray(0,k);
  }
  function unpack(words){
    const positions={},observations={},joints=[];
    for(let i=0;i<bindings.length;i++)positions[bindings[i].id]=words[2+i];
    for(let i=2+bindings.length;i<start;i+=4)joints.push(Array.from(words.subarray(i,i+4)));
    for(let i=start;i<end;i++)observations[dense[i-start]]=words[i];
    for(let i=end;i<words.length;i+=2)observations[layout.pairs[words[i]]]=words[i+1];
    return {time_s:words[0],positions,observations,joints,
      fault:[null,'Nonfinite native state','MuJoCo solver warning'][words[1]]};
  }
  const feedback=()=>unpack(pack(data));
  function stepper(state){
    const profile=stepTiming && state===data;
    const advance=controls=>{
      const before=profile?performance.now():0;
      const ctrl=state.ctrl;
      for(let i=0;i<bindings.length;i++)ctrl[bindings[i].a]=controls[i]*bindings[i].factor;
      mj.mj_step(model,state);mj.mj_forward(model,state);
      const advanced=profile?performance.now():0;
      const words=pack(state);
      if(profile)stepTiming(advanced-before,performance.now()-advanced,words.byteLength);
      if(diagnosticObserver && state===data){
        diagnosticObserver(unpack(words),Object.fromEntries(bindings.map((b,i)=>[b.id,controls[i]])));
      }
      return words;
    };
    advance.formaBufferV1=layout;
    return advance;
  }
  if(guardText){
    runtime=new GuardedRuntime(text(packagePath),text(taskPath),configText,model.opt.timestep,JSON.stringify(feedback()),guardText);
    scratchData=new mj.MjData(model);
    function publish(){
      // Rust has accepted this exact integration and scheduler. Install the
      // matching data without forwarding or re-running the physics step.
      const previous=data;data=scratchData;scratchData=previous;
    }
    function checkpointSpec(){
      const spec=mj.mjtState?.mjSTATE_INTEGRATION?.value;
      if(mj.mj_versionString()!=='4.1.0'||spec!==32767)throw Error('Incompatible guarded MuJoCo ABI');
      return spec;
    }
    function checkpoint(){
      const spec=checkpointSpec();
      const state=integrationState(mj,model,data);
      if(state?.spec!==spec||!state.values.every(Number.isFinite)||hasSolverWarning(data))
        throw Error('Invalid guarded integration state');
      return runtime.checkpoint(Float64Array.from(state.values));
    }
    function restore(checkpoint){
      if(typeof checkpoint!=='string')throw Error('Expected a guarded checkpoint string');
      const spec=checkpointSpec();
      runtime.restore(checkpoint,(words,controls)=>{
        if(words.length!==mj.mj_stateSize(model,spec)||!words.every(Number.isFinite))
          throw Error('Incompatible guarded integration state');
        const values=Array.from(words);
        mj.mj_resetData(model,scratchData);
        mj.mj_setState(model,scratchData,values,spec);
        // Reconstruct measured transforms and contacts without advancing time.
        // Forward dynamics can overwrite the saved solver warm start.
        mj.mj_forward(model,scratchData);
        mj.mj_setState(model,scratchData,values,spec);
        const installed=integrationState(mj,model,scratchData);
        if(!installed||installed.values.some((value,i)=>!Object.is(value,values[i])))
          throw Error('Incomplete guarded integration restore');
        for(const b of bindings){
          const control=controls.get(b.id);
          if(!Number.isFinite(control)||Math.abs(scratchData.ctrl[b.a]-control*b.factor)>1e-10)
            throw Error('Guarded controller and actuator disagree');
        }
        const measured=unpack(pack(scratchData));
        if(measured.fault)throw Error(measured.fault);
        return JSON.stringify(measured);
      });
      publish();
    }
    function trial(commit){
      // A rejected attempt may have left warnings and derived fields in scratch.
      // Copy controls, velocities, warm start, loads and constraint state anew.
      mj.mj_resetData(model,scratchData);
      if(!copyIntegrationState(mj,model,data,scratchData))throw Error('Complete scratch integration-state copy unavailable');
      const report=runtime.trial_tick(stepper(scratchData),commit);
      if(report.committed)publish();
      return report;
    }
    return {
      preview:()=>trial(false),
      tick:()=>trial(true),
      checkpoint,
      restore,
      moveObstacle:request=>JSON.parse(runtime.move_obstacle(JSON.stringify(request))),
      snapshot:()=>JSON.parse(runtime.snapshot()),
      integrationState:()=>integrationState(mj,model,data),
      dispose,
    };
  }
  const step=stepper(data);
   runtime=task?new Runtime(text(packagePath),text(taskPath),configText,model.opt.timestep,JSON.stringify(feedback()),step):
     Runtime.interactive(text(packagePath),configText,text('observation.json'),model.opt.timestep,JSON.stringify(feedback()),step,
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
  const pin=pkg.adapter.configuration_sha256;
  // Task consumers expect only moving bodies in the pose stream. Studio
  // also needs the fixed floor and supports for interactive Cartesian cells.
  const includeWorld = !task && !!config.cartesian && !config.instance_controls && model.geom_bodyid.includes(0);
  const scene=physicsScene(model,data,bodyNames,geomNames,pin,includeWorld);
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
       stepper(scratch),plan?reset:undefined));
      result.integration_state_copy=copyMethod;
      return result;
     }finally{fkData?.delete();scratch.delete();}
    };
  function liveState(){
   const state=integrationState(mj,model,data);
   if(task || mj.mj_versionString()!=='4.1.0' || state?.spec!==32767)
    throw Error('Checkpoints require a MuJoCo 4.1.0 workcell.');
   return state;
  }
  const cartesian = !task && config.cartesian && !config.instance_controls
    ? json('observation.json') : null;
  return {
   ...scene,
    engineVersion:mj.mj_versionString(),
    cartesian:cartesian ? {scene_id:cartesian.scene.id, scene_revision:cartesian.scene.revision,
      site:config.cartesian.site, timestep:model.opt.timestep} : null,
    readCartesian:()=>runtime ? JSON.parse(runtime.observe(JSON.stringify(cartesian))) : null,
    cartesianCommand(command){
      if (!cartesian) throw Error('No Cartesian workcell');
      const observe=()=>this.readCartesian();
      const {epoch,runtime_revision}=observe().identity;
      if (command.revision!==runtime_revision) throw Error('Stale Cartesian request');
      if (command.op==='hold') {
        const n=command.samples;
        if (!Number.isInteger(n) || n<1 || n>100) throw Error('Expected 1–100 samples');
        const recorded_observations=JSON.parse(runtime.wait_recorded(
          epoch,BigInt(runtime_revision),n/50,JSON.stringify(cartesian)));
        return {observation:recorded_observations.at(-1),recorded_observations,controls_maintained:true};
      }
      if (command.op!=='move') throw Error('Unknown Cartesian command');
      const {targets}=this.checkReachability(cartesian,{position_scene_m:command.point,tool_z_scene:null});
      const parameters={};
      const action_id=config.cartesian.action_id;
      const action=pkg.actions.find(a=>a.action_id===action_id);
      for (const [key,axis] of Object.entries(action.parameter_axes)) parameters[key]=targets[axis];
      const receipt=this.dispatch({action_id,parameters,epoch,expected_revision:runtime_revision,
        request_id:command.id});
      return {receipt,observation:observe()};
    },
    axes:config.definition.axes,
    assets:config.artifacts.filter(a=>a.path!==config.model),
    asset(path){
     if(!config.artifacts.some(a=>a.path===path))throw Error('Unknown artifact');
     return files.get(path);
    },
    htmlGeometry:()=>htmlGeometry(model,pin),
    saveLive(steps){
     const state=liveState();
     return liveInputs(files).save(runtime,state.values,JSON.stringify(steps));
    },
    restoreLive(archive){
     archive.reconstruct(runtime);
     const state=liveState();
     const prefix=field=>mj.mj_stateSize(model,field.value-1);
     const verified=archive.verify_replay(state.values,JSON.stringify(metadata),
       prefix(mj.mjtState.mjSTATE_QVEL),prefix(mj.mjtState.mjSTATE_WARMSTART));
     mj.mj_setState(model,data,Array.from(verified),state.spec);
     archive.verify(liveState().values);
    },
    // This scoped handle cannot control another worker or a recorded frame.
    delivery(gate,goals){
      const trial=new DeliveryTrial(runtime,gate,JSON.stringify(goals),crypto.randomUUID());
      return count=>JSON.parse(trial.advance(runtime,count));
    },
    liveInventory:input=>runtime.live_inventory(input),
    stepLive:(count=1)=>runtime.live_steps(count),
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
    // Only the radial lab opts into repeat mode and simulated hardware faults.
    ...(pkg.definition.machine_id==='radial' && task ? {
      repeatShaft:rate=>runtime.repeat_shaft(rate),
      queueRate:rate=>runtime.queue_shaft_rate(rate),
      progress:()=>JSON.parse(runtime.shaft_progress()),
      injectFault(mode){
        const pad=geomNames.indexOf('pad_0');
        const joint=metadata.joint_names.indexOf('slide_0');
        if(pad<0 || joint<0 || model.nu!==1)throw Error('Incompatible shaft model');
        if(mode==='weak')model.qpos_spring[model.jnt_qposadr[joint]]+=.0055;
        else if(mode==='missing')model.geom_conaffinity[pad]=model.geom_contype[pad]=0;
        else if(mode==='limited')model.actuator_forcerange.set([-.025,.025]);
        else throw Error('Unsupported shaft fault');
      },
      saveShaft(){
        const state=integrationState(mj,model,data);
        if(state?.spec!==32767 || !state.values.every(Number.isFinite))throw Error('Missing integration state');
        return {pin,engine:mj.mj_versionString(),state,cursor:runtime.save_shaft()};
      },
      restoreShaft({pin:expected,engine,state,cursor}){
        const spec=mj.mjtState.mjSTATE_INTEGRATION.value;
        if(data.time!==0 || pin!==expected || engine!==mj.mj_versionString() || engine!=='4.1.0' ||
          spec!==32767 || spec!==state.spec || !Array.isArray(state.values) ||
          state.values.length!==mj.mj_stateSize(model,spec) || !state.values.every(Number.isFinite))
          throw Error('Incompatible shaft checkpoint');
        mj.mj_setState(model,data,state.values,spec);
        // Recompute measured contact and display transforms. Restore the warm
        // start again before the next step so inspection cannot affect motion.
        mj.mj_forward(model,data);
        const measured=feedback();
        mj.mj_setState(model,data,state.values,spec);
        const control=JSON.parse(cursor).control;
        const b=bindings[0];
        if(!Number.isFinite(control) || Math.abs(data.ctrl[b.a]-control*b.factor)>1e-10 ||
           integrationState(mj,model,data).values.some((x,i)=>x!==state.values[i]))
          throw Error('Shaft integration mismatch');
        runtime.restore_shaft(cursor,JSON.stringify(measured));
      },
    } : {}),
    integrationState:()=>integrationState(mj,model,data),
   start:()=>runtime.start(),pause:()=>runtime.pause(),cancel:()=>runtime.cancel(),advance:seconds=>runtime.advance(seconds),snapshot:()=>JSON.parse(runtime.snapshot()),
    faultDiagnostic:()=>JSON.parse(runtime.fault_diagnostic()),
    observe:request=>JSON.parse(runtime.observe(JSON.stringify(request))),
    agent:request=>JSON.parse(runtime.agent_command(JSON.stringify(request))),
    hostCapabilities:()=>JSON.parse(runtime.hostCapabilities()),
    negotiate:probe=>JSON.parse(runtime.negotiate(JSON.stringify(probe))),
    dispatch:action=>JSON.parse(runtime.dispatch(JSON.stringify(action))),
    setGripper:(action,request)=>JSON.parse(runtime.set_gripper(JSON.stringify(action),JSON.stringify(request))),
    settle:(epoch,revision)=>JSON.parse(runtime.settle(epoch,BigInt(revision))),
    wait:(epoch,revision,seconds)=>runtime.wait(epoch,BigInt(revision),seconds),
    waitRecorded:(epoch,revision,seconds,request)=>JSON.parse(runtime.wait_recorded(epoch,BigInt(revision),seconds,JSON.stringify(request))),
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
        if(copyMethod)dynamicStep=stepper(dynamicData);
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

    dispose
  };
 }catch(e){dispose();throw e;}
}

/** Browser handle: commands go to the Rust runtime worker; snapshots are read-only. */
export function openWorkerRuntime(files,packagePath,taskPath,embedded){
 return new Promise((resolve,reject)=>{
  const worker=embedded?new Worker(embedded.workerUrl):new Worker(new URL('./worker.js',import.meta.url),{type:'module'});let current,frame,ready=false,error;
  // Display acknowledgements depend on host cadence. Keep them entirely
  // off the ordered simulation command stream shared with headless hosts.
  const {port1:ack,port2:previewPort}=new MessageChannel();
  let next=0, closed=false;
  const pending=new Map();
  function disconnect(reason) {
   closed=true;
   ack.close();
   worker.terminate();
   for(const call of pending.values())call.reject(Error(reason));
   pending.clear();
  }
  function fail(reason) {
   error=reason;
   disconnect(reason);
   if(!ready)reject(Error(reason));
  }
  function call(command,request) {
   if(closed)return Promise.reject(Error('Runtime disconnected'));
   const id=++next;
   return new Promise((resolve,reject)=>{
    pending.set(id,{resolve,reject});
    try {worker.postMessage({command,id,request});}
    catch(e){pending.delete(id);reject(e);}
   });
  }
  worker.onerror=e=>fail(e.message||'Runtime worker failed');
  worker.onmessageerror=()=>fail('Runtime message failed');
  worker.onmessage=({data})=>{
   if(closed)return;
   if(data.reply){
    const call=pending.get(data.reply);
    pending.delete(data.reply);
    if(data.rejected)call?.reject(Error(data.rejected));
    else call?.resolve(data.result);
    return;
   }
   if(data.error){fail(data.error);return;}
   current=data.snapshot;frame=data.frame;
   if(data.preview)ack.postMessage(data.preview);
   if(data.model){ready=true;resolve({model:data.model,engineVersion:data.engineVersion,
    start:()=>worker.postMessage({command:'start'}),pause:()=>worker.postMessage({command:'pause'}),cancel:()=>worker.postMessage({command:'cancel'}),
    snapshot:()=>({...current,error:error??current.error}),frame:()=>frame,axes:data.axes,pendingProgram:data.pendingProgram,
    cartesian:data.cartesian,moveTool:request=>call('cartesian',request),
    assets:data.assets,asset:path=>call('asset',path),
    htmlGeometry:()=>call('htmlGeometry'),
    liveInventory:input=>call('inventory',input),
    agent:request=>call('agent',request),
    checkpoint:(op,steps=[])=>call('checkpoint',{op,steps,tick:current.tick}),
    dispose:()=>disconnect("Runtime disconnected")});}
  };
  try {
   worker.postMessage({command:'load',previewPort,files,packagePath,taskPath,
    policy:embedded?.policy,forma:embedded?.forma,mujoco:embedded?.mujoco},[previewPort]);
  } catch(e) {
   previewPort.close();
   fail(String(e));
  }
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
