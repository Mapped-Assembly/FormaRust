import * as THREE from 'three';
import { OrbitControls } from 'three/addons/controls/OrbitControls.js';
import { createWorld } from './src/lib/world.ts';

const el = id => document.getElementById(id);
const {info, shapes, frames, meshes} = JSON.parse(el('recording').textContent);
const decode = (str, Type) => new Type(Uint8Array.from(atob(str), c => c.charCodeAt(0)).buffer);
const assets = shapes.map(shape => {
  const [x,y,z] = shape.size;
  const part = {id:shape.id, color:shape.color.map(c=>c**2.2)};
  if (shape.mesh !== undefined) {
    const mesh = meshes[shape.mesh];
    part.vertices = decode(mesh.vertices, Float32Array);
    part.indices = Array.from(decode(mesh.indices, Uint32Array));
  } else {
    const g = shape.cylinder ? new THREE.CylinderGeometry(x,x,2*y,32).rotateX(Math.PI/2)
                             : new THREE.BoxGeometry(2*x,2*y,2*z);
    part.vertices = g.attributes.position.array;
    part.indices = Array.from(g.index.array);
    g.dispose();
  }
  return {id:shape.id,source:{kind:'generated',digest:info.model_sha256},parts:[part]};
});
const world = createWorld(assets,[2,2,2]);
const stage = el('stage');
const renderer = new THREE.WebGLRenderer({antialias:true});
stage.appendChild(renderer.domElement);
const camera = new THREE.PerspectiveCamera(36,1,0.005,10);
camera.position.set(.54,.37,.51);
const controls = new OrbitControls(camera,renderer.domElement);
controls.target.set(.15,.11,0);
controls.update();
const draw = () => renderer.render(world.scene,camera);
controls.addEventListener('change',draw);
function resize(){
  renderer.setSize(stage.clientWidth,stage.clientHeight);
  camera.aspect = stage.clientWidth/stage.clientHeight;
  camera.updateProjectionMatrix();
  draw();
}
new ResizeObserver(resize).observe(stage);
resize();
const calls = info.timeline;
const last = frames.length-1;
const time = t => t.toFixed(2)+' s';
const text = (id,value) => el(id).textContent=value;
text('end',time(frames[last].time));
text('count',calls.length);
text('seed','Seed '+info.seed);
text('result',info.strict_success?'Placement passed':'Placement failed');
el('result').classList.toggle('pass',info.strict_success);
text('objective',info.objective);
text('evaluation', 'Peak lift '+(info.metrics.maximum_lift_m*1000).toFixed(1)+' mm · Retention '+
  time(info.metrics.retention_s)+' · '+info.physical_guard_faults.length+' guard faults · '+
  info.recoveries.filter(r=>r.verified).length+' verified recoveries. '+(info.failure||''));
text('usage',[info.model, info.tokens ? info.tokens.total_tokens.toLocaleString('en-US')+' reported tokens':'Tokens unavailable',
  info.wall_s==null?'Latency unavailable':time(info.wall_s)+' wall time',
  info.estimated_cost_usd==null?'Cost unknown':'$'+info.estimated_cost_usd.toFixed(4)+' estimated',
  info.usage_complete?'':'Incomplete usage'].filter(Boolean).join(' · '));
el('slider').max=last;
let cursor=0, running=false, raf;
const buttons=calls.map((event,index)=>{
  const button=document.createElement('button');
  const stamp=document.createElement('span');
  stamp.textContent=event.start.toFixed(2)+'s';
  const label=event.tool==='set_gripper'?event.action:event.tool;
  button.append(stamp,String(label).replaceAll('_',' '),document.createElement('em'));
  button.title=event.tool+' · '+event.status;
  button.onclick=()=>{stop();show(frames.findLastIndex(f=>f.time<=event.end+1e-9),index);};
  el('history').appendChild(button);
  return button;
});
function show(i,selected){
  cursor=i;
  const f=frames[i];
  const values=decode(f.matrices, Float32Array);
  world.groups.forEach((group,n)=>{
    group.matrixAutoUpdate=false;
    group.matrix.set(...values.subarray(n*12,n*12+12),0,0,0,1);
    group.matrixWorldNeedsUpdate=true;
  });
  const active=selected??calls.findLastIndex(e=>e.start<f.time || (e.start===f.time&&e.end===f.time));
  buttons.forEach((btn,j)=>{
    const event=calls[j];
    btn.classList.toggle('active',j===active);
    btn.classList.toggle('future',j>active);
    btn.lastChild.textContent=j>active?'':event.end>f.time?'In progress':event.status.replaceAll('_',' ');
  });
  if(active>=0){
    const list=el('history'), btn=buttons[active];
    list.scrollTop+=btn.getBoundingClientRect().top-list.getBoundingClientRect().top-list.clientHeight*.45;
  }
  text('clock',time(f.time));
  text('revision',f.revision);
  text('sample',(i+1)+' / '+frames.length);
  text('forces',f.forces?.every(Number.isFinite)?f.forces.map(x=>x.toFixed(2)).join(' / ')+' N':'Unknown');
  text('lift',f.lift_mm.toFixed(1)+' mm');
  el('slider').value=i;
  draw();
}
function stop(){running=false;cancelAnimationFrame(raf);text('play','Play');}
el('slider').oninput=()=>{stop();show(+el('slider').value);};
el('play').onclick=()=>{
  if(running)return stop();
  if(cursor===last)show(0);
  const start=performance.now(), t=frames[cursor].time;
  running=true;text('play','Pause');
  function tick(now){
    let next=cursor;
    while(next<last && frames[next+1].time<=t+(now-start)/1000)next++;
    if(next!==cursor)show(next);
    if(cursor===last)return stop();
    raf=requestAnimationFrame(tick);
  }
  raf=requestAnimationFrame(tick);
};
window.showSample=i=>{stop();show(i);};
show(0);
