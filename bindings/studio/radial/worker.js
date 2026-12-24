import init, {RadialCase} from '../../browser/pkg/forma_wasm.js';
import {openRuntime} from '../../browser/index.js';
import loadMujoco from '../../browser/node_modules/@mujoco/mujoco/mujoco.js';

const now = () => performance.now();
const rad = Math.PI / 180;
const files = new Map();
let paused = false;

// Independently project each measured rod onto its guide and compare it to
// the support of the rotating cylinder. This never supplies a pose or force.
function monitor(cad,record=true,saved) {
  const stats = saved?.ticks ? saved.stats : cad.stations.map(() => ({
    min: Infinity, max: -Infinity, gap: 0, penetration: 0, lossTicks: 0,
    firstLoss: null, peakN: 0, unloadedTicks: 0,
  }));
  const trace = [];
  let {last,peakDeg=0,minDeg=0,ticks=0}=saved??{};
  function sample(f, control) {
    const angle = f.positions.shaft * rad;
    const x = Math.cos(angle), y = Math.sin(angle);
    peakDeg = Math.max(peakDeg, f.positions.shaft);
    minDeg = Math.min(minDeg, f.positions.shaft);
    ticks++;
    if(record) trace.push(control.shaft * rad);
    let loaded = 0;
    for (const {index:i, axis, phase} of cad.stations) {
      const o = f.observations;
      const actual = axis[0]*o[`body:ram_${i}:x_mm`] + axis[1]*o[`body:ram_${i}:y_mm`];
      const gap = actual - cad.cam_radius_mm - cad.eccentricity_mm*(phase[0]*x + phase[1]*y);
      const force = o[`geom:pad_${i}:normal_force_n`] ?? 0;
      if (!Number.isFinite(gap + force)) throw Error('Invalid contact sample');
      const s = stats[i];
      s.actual = actual;
      s.min = Math.min(s.min, actual);
      s.max = Math.max(s.max, actual);
      s.gap = Math.max(s.gap, gap);
      s.penetration = Math.max(s.penetration, -gap);
      s.peakN = Math.max(s.peakN, force);
      s.force = force;
      if (force >= 0.1) loaded++;
      else s.unloadedTicks++;
      if (gap > 0.1) {
        s.firstLoss ??= ticks;
        s.lossTicks++;
      }
    }
    last = {loaded, rpm:f.observations['body:drive:angular_speed_rad_s']*30/Math.PI, deg: f.positions.shaft, seconds: f.time_s};
  }
  function read() {
    return {...last, peakDeg, minDeg, ticks,
      maxGap: Math.max(...stats.map(s=>s.gap)),
      maxPenetration: Math.max(...stats.map(s=>s.penetration)),
      minStroke: Math.min(...stats.map(s=>s.max-s.min)),
      peakN: Math.max(...stats.map(s=>s.peakN)),
      lost: stats.filter(s=>s.lossTicks).length,
      loads:stats.map(s=>s.force), gaps:stats.map(s=>s.gap)};
  }
  return {trace,stats,sample,read,save:()=>({last,peakDeg,minDeg,ticks,stats})};
}

// Replay identical commands on the same MJCF without Forma feedback, gates or rendering.
async function replay(options, cad, check) {
  const mj = await loadMujoco(options);
  mj.FS.writeFile('/machine.xml',files.get('model.xml'));
  const model = mj.MjModel.from_xml_path('/machine.xml');
  const data = new mj.MjData(model);
  try {
    mj.mj_forward(model,data);
    const start = now();
    for (const target of check.trace) {
      data.ctrl[0] = target;
      mj.mj_step(model,data);
      mj.mj_forward(model,data);
    }
    const replayMs = now()-start;
    const shaftErrorDeg = Math.abs(data.qpos[0]/rad - check.read().deg);
    const ramErrorMm = Math.max(...cad.stations.map(({index:i,start_mm}) =>
      Math.abs(data.qpos[i+1]*1000 + start_mm - check.stats[i].actual)));
    return {replayMs,shaftErrorDeg,ramErrorMm};
  } finally {
    data.delete();
    model.delete();
  }
}

async function run({banks, rate, mode, forma, mujoco, benchmark,preview,continuous,speed=1,saved}) {
  const options = {wasmBinary:mujoco, locateFile:p=>p};
  const start = now();
  await init({module_or_path:forma});
  const boot = now();
  const machine = new RadialCase(banks,continuous?3600:rate,mode);
  const built = now();
  for (const key of ['assembly.step','cad.json','configuration.json','machine-package.json','model.xml','task.json'])
    files.set(key,machine.file(key));
  machine.free();
  const cad = JSON.parse(new TextDecoder().decode(files.get('cad.json')));
  const check = monitor(cad,!continuous,saved?.monitor);
  const copied = now();
  const open = (observe, timing) => openRuntime(files,undefined,undefined,undefined,observe,undefined,{...options},timing);
  const rt = await open(check.sample);
  const times = {bootMs:boot-start,cadMs:built-boot,copyMs:copied-built,setupMs:now()-copied};
  const info = {banks,rate,mode,solids:cad.parts.length,stepBytes:files.get('assembly.step').length,
    sha:cad.assembly_sha256, engine:rt.engineVersion};
  if(continuous){
    cycleSession(rt,check,info,times,speed,saved,preview);
    return;
  }
  const home = preview ? {model:rt.model, frame:rt.frame()} : {};
  postMessage({info, times, ...(!benchmark && home)});

  async function execute(runtime, live) {
    runtime.start();
    let ms=0, snapshotMs=0, snap, error;
    do {
      while (paused && live) await new Promise(resolve=>setTimeout(resolve,40));
      const before = now();
      try { runtime.advance(live ? 0.016 : 0.1); } catch(e) { error=String(e); }
      const advanced = now();
      ms += advanced-before;
      snap=runtime.snapshot();
      snapshotMs+=now()-advanced;
      if (live) {
        postMessage({frame:runtime.frame(), readings:check.read()});
        await new Promise(resolve=>setTimeout(resolve,Math.max(0,16-(now()-before))));
      }
      if (error && snap.status!=='faulted') throw Error(error);
    } while (snap.status==='running');
    if (preview && benchmark && runtime===rt) home.frame=runtime.frame();
    runtime.dispose();
    const f = snap.feedback;
    // The recorder sees the rejected sample. Execution retains the previous
    // accepted sample. Compare these separately when verifying host parity.
    const accepted = snap.fault_diagnostic && {
      deg:f.positions.shaft,
      radii:cad.stations.map(({axis,index:i})=>axis[0]*f.observations[`body:ram_${i}:x_mm`]
        + axis[1]*f.observations[`body:ram_${i}:y_mm`]),
    };
    return {accepted,ms,snapshotMs,status:snap.status,error:snap.error || error,seconds:snap.feedback?.time_s,fault:snap.fault_diagnostic};
  }
  const audited = await execute(rt,!benchmark);
  const readings = check.read();
  const range = JSON.parse(new TextDecoder().decode(files.get("configuration.json"))).definition.axes[0];
  const inRange = readings.peakDeg <= range.maximum && readings.minDeg >= range.minimum;
  const pass = inRange && audited.status==='completed' && readings.lost===0 && readings.minStroke>=9.8;
  const result = {...info, ...times, ...readings, pass, inRange, audited, stations:check.stats};
  if (benchmark) {
    postMessage({stage:'Measuring unobserved runtime',readings});
    const profile = {engineMs:0,feedbackMs:0,feedbackBytes:0};
    result.baseline = await execute(await open(undefined,(engine,feedback,bytes)=>{
      profile.engineMs += engine;
      profile.feedbackMs += feedback;
      profile.feedbackBytes += bytes;
    }),false);
    result.profile = profile;
    postMessage({stage:'Replaying actuator trace'});
    Object.assign(result,await replay(options,cad,check));
  }
  postMessage({result,...(benchmark && home)});
}

onmessage = ({data}) => {
  if (data.command) session?.(data);
  else if (data.file) postMessage({file:data.file,bytes:files.get(data.file)});
  else if ('paused' in data) paused=data.paused;
  else run(data).catch(e=>postMessage({error:String(e), stack:e.stack}));
};

let session;
function cycleSession(rt,check,info,times,speed,saved,preview){
  let timer, fault=saved?.fault??null, computeMs=saved?.computeMs??0;
  let progress, framePending=false;
  if(saved){
    if(fault)rt.injectFault(fault.mode);
    rt.restoreShaft(saved.physics);
    progress=rt.progress();
    if(progress.tick!==saved.monitor.ticks || saved.monitor.stats.length!==info.banks*12)
      throw Error('Counters do not match shaft checkpoint');
  }else{
    rt.repeatShaft(info.rate);
    rt.start();
    progress=rt.progress();
  }
  function send(extra={},force=false){
    const frame=preview && (force || !framePending) ? rt.frame() : null;
    if(frame)framePending=true;
    postMessage({progress,computeMs,speed,fault,frame,readings:check.save().last?check.read():null,...extra});
  }
  function halt(){
    clearTimeout(timer);
    rt.pause();
    progress=rt.progress();
  }
  function advance(ticks){
    const t=now();
    try{rt.advance(ticks/1000);}
    catch(e){if(rt.progress().status!=='faulted')throw e;}
    computeMs+=now()-t;
    progress=rt.progress();
  }
  function pump(){
    try {
      if(progress.status!=='running')return;
      const before=now();
      advance(20);
      // Do not queue telemetry behind an overloaded or backgrounded viewer.
      if(!framePending || progress.status!=='running')send({},progress.status!=='running');
      if(progress.status==='running')timer=setTimeout(pump,Math.max(0,20/speed-(now()-before)));
    }catch(e){halt();postMessage({error:String(e)});}
  }
  session=({command,value})=>{
    try {
      if(command==='displayed'){framePending=false;return;}
      if(command==='pause')halt();
      else if(command==='resume' && progress.status==='paused'){
        rt.start();progress=rt.progress();timer=setTimeout(pump,0);
      }else if(command==='stop'){clearTimeout(timer);rt.cancel();}
      else if(command==='rate' && Number.isInteger(value)&&value>=180&&value<=3600)rt.queueRate(value);
      else if(command==='speed' && [.25,.5,1,2,4,8].includes(value))speed=value;
      else if(command==='fault' && !fault && ['running','paused'].includes(progress.status)){
        rt.injectFault(value);
        fault={mode:value,tick:progress.tick};
      }else if(command==='step' && progress.status==='paused'){
        rt.start();advance(1);halt();
      }else if(command==='save'){
        halt();
        const checkpoint={format:'forma.radial-cycle',version:1,banks:info.banks,rate:info.rate,
          mode:info.mode,speed,fault,computeMs,monitor:check.save(),physics:rt.saveShaft()};
        send({checkpoint},true);return;
      }else throw Error('Command unavailable for this cycle');
      progress=rt.progress();
      send({},true);
    }catch(e){postMessage({warning:String(e)});}
  };
  send({info,times,model:preview?rt.model:null},true);
  if(progress.status==='running')timer=setTimeout(pump,0);
}
