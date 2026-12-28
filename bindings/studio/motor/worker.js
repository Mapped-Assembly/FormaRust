import init, {RadialCase,MotorDrive,verify_asset} from '../../browser/pkg/forma_wasm.js';
import {physicsScene} from '../../browser/index.js';
import loadMujoco from '../../browser/node_modules/@mujoco/mujoco/mujoco.js';

const files=new Map();
let mj, model, data, drive, scene, inertia;
async function start({forma,mujoco}){
  await init({module_or_path:forma});
  const assembly=RadialCase.ec45();
  for(const name of ['assembly.step','cad.json','model.xml']) files.set(name,assembly.file(name));
  assembly.free();
  const cad=JSON.parse(new TextDecoder().decode(files.get('cad.json')));
  verify_asset('model.xml',files.get('model.xml'),cad.model_sha256);
  verify_asset('assembly.step',files.get('assembly.step'),cad.assembly_sha256);
  mj=await loadMujoco({wasmBinary:mujoco,locateFile:p=>p});
  mj.FS.writeFile('/motor.xml',files.get('model.xml'));
  model=mj.MjModel.from_xml_path('/motor.xml');
  data=new mj.MjData(model);
  mj.mj_forward(model,data);
  inertia=model.dof_M0[0];
  if(model.nv!==1 || model.nu!==0 || model.opt.timestep!==0.00002 ||
     Math.abs(inertia-cad.inertia_kg_m2)>1e-12) throw Error('Unexpected rotor model or inertia');
  const names=(type,n)=>Array.from({length:n},(_,i)=>mj.mj_id2name(model,type,i));
  scene=physicsScene(model,data,names(1,model.nbody),names(5,model.ngeom),cad.model_sha256,true);
  if(scene.model.geoms.length!==cad.parts.length)throw Error('Missing display components');
  drive=new MotorDrive();
  postMessage({cad,model:scene.model,frame:scene.frame(),engine:mj.mj_versionString(),inertia});
}

function advance({steps,volts,load}){
  if(!Number.isInteger(steps)||steps<0||steps>2500)throw Error('Invalid physics batch');
  const q=data.qpos,v=data.qvel,force=data.qfrc_applied;
  for(let i=0;i<steps;i++){
    force[0]=drive.torque(q[0],v[0],volts,load,inertia);
    mj.mj_step(model,data);
  }
  mj.mj_forward(model,data);
  const [rpm,amps,torque,watts,a,b,c,sector,mask,ticks,peak,brake]=drive.readings();
  const angle=q[0], omega=v[0];
  if(!Number.isFinite(angle+omega+amps+rpm) || Math.abs(ticks*model.opt.timestep-data.time)>1e-6)
    throw Error('Physics and commutation clocks disagree');
  postMessage({frame:scene.frame(),sample:{angle,omega,rpm,amps,torque,watts,
    phases:[a,b,c],sector,mask,ticks,peak,brake,volts,load,time:data.time}});
}

onmessage=async({data:request})=>{
  try{
    if(request.forma) await start(request);
    else if(request.file) postMessage({file:request.file,bytes:files.get(request.file)});
    else {
      if(request.reset){
        mj.mj_resetData(model,data);
        drive.free();
        drive=new MotorDrive();
      }
      advance(request);
    }
  }catch(e){postMessage({error:String(e)});}
};
