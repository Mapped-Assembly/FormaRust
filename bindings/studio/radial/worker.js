import init, {RadialCase} from '../../browser/pkg/forma_wasm.js';
import {openRuntime} from '../../browser/index.js';
import loadMujoco from '../../browser/node_modules/@mujoco/mujoco/mujoco.js';

const now = () => performance.now();
const rad = Math.PI / 180;
const files = new Map();
let paused = false;

// Independently project each measured rod onto its guide and compare it to
// the support of the rotating cylinder. This never supplies a pose or force.
function monitor(cad) {
  const stats = cad.stations.map(() => ({
    min: Infinity, max: -Infinity, gap: 0, penetration: 0, lossTicks: 0,
    firstLoss: null, peakN: 0, unloadedTicks: 0,
  }));
  const trace = [];
  let last, peakDeg = 0, minDeg = 0;
  function sample(f, control) {
    const angle = f.positions.shaft * rad;
    const x = Math.cos(angle), y = Math.sin(angle);
    peakDeg = Math.max(peakDeg, f.positions.shaft);
    minDeg = Math.min(minDeg, f.positions.shaft);
    trace.push(control.shaft * rad);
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
        s.firstLoss ??= trace.length;
        s.lossTicks++;
      }
    }
    last = {loaded, deg: f.positions.shaft, seconds: f.time_s};
  }
  function read() {
    return {...last, peakDeg, minDeg, ticks:trace.length,
      maxGap: Math.max(...stats.map(s=>s.gap)),
      maxPenetration: Math.max(...stats.map(s=>s.penetration)),
      minStroke: Math.min(...stats.map(s=>s.max-s.min)),
      peakN: Math.max(...stats.map(s=>s.peakN)),
      lost: stats.filter(s=>s.lossTicks).length,
      loads:stats.map(s=>s.force), gaps:stats.map(s=>s.gap)};
  }
  return {trace, stats, sample, read};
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

async function run({banks, rate, mode, forma, mujoco, benchmark,preview}) {
  const options = {wasmBinary:mujoco, locateFile:p=>p};
  const start = now();
  await init({module_or_path:forma});
  const boot = now();
  const machine = new RadialCase(banks,rate,mode);
  const built = now();
  for (const key of ['assembly.step','cad.json','configuration.json','machine-package.json','model.xml','task.json'])
    files.set(key,machine.file(key));
  machine.free();
  const cad = JSON.parse(new TextDecoder().decode(files.get('cad.json')));
  const check = monitor(cad);
  const copied = now();
  const open = (observe, timing) => openRuntime(files,undefined,undefined,undefined,observe,undefined,{...options},timing);
  const rt = await open(check.sample);
  const times = {bootMs:boot-start,cadMs:built-boot,copyMs:copied-built,setupMs:now()-copied};
  const info = {banks,rate,mode,solids:cad.parts.length,stepBytes:files.get('assembly.step').length,
    sha:cad.assembly_sha256, engine:rt.engineVersion};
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
  if (data.file) postMessage({file:data.file,bytes:files.get(data.file)});
  else if ('paused' in data) paused=data.paused;
  else run(data).catch(e=>postMessage({error:String(e), stack:e.stack}));
};
