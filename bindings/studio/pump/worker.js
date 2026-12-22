import init, {RadialCase} from '../../browser/pkg/forma_wasm.js';
import {openRuntime} from '../../browser/index.js';

const files = new Map();
let rt, gauge;

// Observe the actual slide coordinates. Each ideal outlet valve passes only
// positive travel. Split a step at the shaft index so partial turns never
// enter the displacement average. Exclude two startup turns and deceleration.
function instrument(cad) {
  const area = Math.PI * (cad.assumed_piston_mm / 2)**2;
  const e = cad.derived_eccentricity_mm;
  const cams = cad.stations.map(s=>({...s, last:s.start_mm, volume:0, sum:0,
    min:Infinity, max:-Infinity, trace:Array(180).fill(null)}));
  let ticks=0, turns=0, angle=0, firstTime, lastTime, last=0, rpm=0;
  let minGap=Infinity, maxGap=-Infinity, unloaded=0;
  function sample({positions, observations:o, time_s}) {
    const next = positions.shaft;
    const theta = next*Math.PI/180;
    const rev = Math.floor(angle/360);
    const crossing = next >= (rev+1)*360;
    const fraction = crossing ? ((rev+1)*360-angle)/(next-angle) : 1;
    const measuring = rev>=2 && rev<cad.rpm-1;
    rpm = o['body:drive:angular_speed_rad_s']*30/Math.PI;
    for(const [i,c] of cams.entries()){
      const [x,y]=c.axis;
      const position=x*o[`body:shoe_${i}:x_mm`]+y*o[`body:shoe_${i}:y_mm`]-1;
      const gap=position-cad.cam_radius_mm-e*(x*Math.cos(theta)+y*Math.sin(theta));
      const force=o[`geom:pad_${i}:normal_force_n`]??0;
      if(!Number.isFinite(gap+force+rpm)) throw Error('Invalid feedback');
      minGap=Math.min(minGap,gap);
      maxGap=Math.max(maxGap,gap);
      if(force<=0) unloaded++;
      const delta = position-c.last;
      const volume=Math.max(0,delta)*area;
      c.volume+=volume*fraction;
      if(crossing){
        if(measuring) c.sum+=c.volume;
        c.volume=volume*(1-fraction);
      }
      if(measuring){
        c.min=Math.min(position,c.min);
        c.max=Math.max(position,c.max);
      }
      c.force=force;
      c.out=delta>0;
      c.last=position;
      c.lift=position-cad.cam_radius_mm+e;
      c.trace[Math.floor(((next%360)+360)%360/2)]=c.lift;
    }
    if(crossing){
      const t=last+(time_s-last)*fraction;
      if(rev===1) firstTime=t;
      if(measuring){lastTime=t;turns++;}
    }
    angle=next;
    last=time_s;
    ticks++;
  }
  function read(){
    const total=cams.reduce((a,c)=>a+c.sum,0);
    return {ticks,angle,turns,rpm,minGap,maxGap,unloaded,seconds:last,
      cc: turns ? total/turns/1000 : null,
      lpm:turns ? total*60/(lastTime-firstTime)/1e6 : null,
      cams:cams.map(c=>({force:c.force,lift:c.lift,out:c.out,
        travel:turns?c.max-c.min:null,cc:turns?c.sum/turns/1000:null,trace:c.trace}))};
  }
  return {sample,read};
}

onmessage=async ({data})=>{
  try {
    if(data.file) {
      postMessage({file:data.file,bytes:files.get(data.file)});
      return;
    }
    if(data.forma){
      await init({module_or_path:data.forma});
      const machine=RadialCase.pr4();
      for(const name of ['assembly.step','cad.json','configuration.json','machine-package.json','model.xml','task.json'])
        files.set(name,machine.file(name));
      machine.free();
      const cad=JSON.parse(new TextDecoder().decode(files.get('cad.json')));
      gauge=instrument(cad);
      rt=await openRuntime(files,undefined,undefined,undefined,gauge.sample,undefined,
        {wasmBinary:data.mujoco,locateFile:p=>p});
      postMessage({model:rt.model,frame:rt.frame(),cad,engine:rt.engineVersion});
      return;
    }
    if(data.play===true) rt.start();
    if(data.play===false) rt.pause();
    if(data.dt) rt.advance(data.dt);
    const progress=rt.snapshot();
    postMessage({status:progress.status,frame:rt.frame(),readings:gauge.read(),error:progress.error});
  } catch(e) {postMessage({error:String(e)});}
};
