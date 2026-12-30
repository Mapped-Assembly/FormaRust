"use strict";

// The native trace owns the assembly state. Only draw translations between
// successive accepted poses, never a rejected proposal or a synthetic lock.
const $ = id => document.getElementById(id);
const {pilots} = JSON.parse($("assembly").textContent);
for(const pilot of pilots) {
  pilot.armor=pilot.armor.map(expand);
  for(const key of ["skin","liner"]) pilot[key]=expand(pilot[key]);
  for(const key of Object.keys(pilot.panels)) pilot.panels[key]=expand(pilot.panels[key]);
}
const scene = $("scene"), raster = scene.getContext("2d");
const grid = $("grid").getContext("2d");
const clamp = (x,lo,hi) => Math.max(lo,Math.min(x,hi));
const buttons = id => Array.from($(id).children);
const zero = [0,0,0], sides = ["front","rear"];
const color = {front:[60,194,221],rear:[247,157,64],obstacle:[255,73,86],locked:[88,206,161]};
const waiting = {front:[64,124,152],rear:[164,119,77]};
const unitOf = panel => panel.split("-")[0];
const sideOf = panel => panel.split("-")[1];
const title = s => s[0].toUpperCase()+s.slice(1);
const length = a => Math.hypot(...a);
const at = (p,offset) => p.map((v,k)=>v+offset[k]);
const mix = (p,q,t) => p.map((v,k)=>v+(q[k]-v)*t);

let pilot,run,units,panels,active,choice=0,order=0;
let autoView=true;
let keys,duration,time=0,playing=false,clock,request;
let yaw,pitch,zoom,detail=false,drag;
let pixels,width,rows,depth,image,projected;
let pivot,floor,extent,cached,still,stillDepth,focus;

// Frame the pilot plus the entire path. A camera move invalidates the
// stationary mesh cache. The carrier and obstacle always use fresh offsets.
function frameView() {
  const lo=[Infinity,Infinity,Infinity], hi=lo.map(v=>-v);
  function include(v,offset=zero) {
    for(let k=0;k<v.length;k++) {
      const j=k%3,x=v[k]+offset[j];
      lo[j]=Math.min(lo[j],x);
      hi[j]=Math.max(hi[j],x);
    }
  }
  for(const m of pilot.armor) include(m);
  floor=lo[1];
  if(detail) {
    // Follow the active half rather than widening the shot for the queues.
    lo.fill(Infinity);
    hi.fill(-Infinity);
    include(pilot.panels[active]);
  } else {
    for(const panel of panels) {
      include(pilot.panels[panel]);
      include(pilot.panels[panel],run.frames[0].offsets[panel]);
    }
    for(const frame of run.frames) include(run.obstacle,frame.obstacle);
  }
  pivot=lo.map((v,k)=>(v+hi[k])/2);
  extent=hi.map((v,k)=>Math.max(v-lo[k],detail?400:0));
  focus=zero;
  cached=false;
}

function draw(frame) {
  if(!width || !rows) return;
  const s=Math.sin(yaw),c=Math.cos(yaw),t=Math.sin(pitch),d=Math.cos(pitch);
  const compact=scene.clientWidth<550;
  const scale=zoom*Math.min(width*.86/Math.hypot(extent[0],extent[2]),
    rows*(compact?.66:.8)/(extent[1]+120));
  const X=width/2,Y=rows*(compact?.54:.5);
  if(detail && focus.some((v,i)=>v!==frame.offsets[active][i])) {
    focus=frame.offsets[active];
    cached=false;
  }
  function project(x,y,z,i) {
    x-=pivot[0]+focus[0]; y-=pivot[1]+focus[1]; z-=pivot[2]+focus[2];
    const k=x*s+z*c;
    projected[i]=X+(x*c-z*s)*scale;
    projected[i+1]=Y+(k*t-y*d)*scale;
    projected[i+2]=(y*t+k*d)*scale;
  }
  function mesh(v,offset,rgb) {
    for(let i=0;i<v.length;i+=3) project(v[i]+offset[0],v[i+1]+offset[1],v[i+2]+offset[2],i);
    for(let i=0;i<v.length;i+=9) triangle(projected,i,i+3,i+6,rgb);
  }
  if(!cached) {
    grid.clearRect(0,0,width,rows);
    if(t>0.01) {
      project(0,floor,0,0);
      grid.save();
      grid.translate(projected[0],projected[1]);
      grid.scale(scale,t*scale);
      const pad=grid.createRadialGradient(0,0,180,0,0,950);
      pad.addColorStop(0,"#000912ce");
      pad.addColorStop(1,"#00091200");
      grid.fillStyle=pad;
      grid.fillRect(-950,-950,1900,1900);
      grid.strokeStyle="#6994b667";
      grid.lineWidth=2/scale;
      for(const radius of [460,510,810]) {
        grid.beginPath();
        grid.arc(0,0,radius,0,Math.PI*2);
        grid.stroke();
      }
      grid.restore();
    }
    pixels.fill(0);
    depth.fill(-Infinity);
    for(const v of pilot.armor) mesh(v,zero,[151,174,198]);
    mesh(pilot.liner,zero,[64,87,118]);
    mesh(pilot.skin,zero,[96,116,153]);
    still.set(pixels);
    stillDepth.set(depth);
    cached=true;
  } else {
    pixels.set(still);
    depth.set(stillDepth);
  }
  for(const panel of panels) {
    const side=sideOf(panel);
    const rgb=frame.locks.includes(unitOf(panel)) ? color.locked
      : panel===active ? color[side] : waiting[side];
    mesh(pilot.panels[panel],frame.offsets[panel],rgb);
  }
  mesh(run.obstacle,frame.obstacle,color.obstacle);
  raster.putImageData(image,0,0);
  // The last projected mesh is the obstacle. Draw corner brackets even
  // when a plate obscures it. Leave the depth-tested geometry untouched.
  const unit=width/scene.clientWidth;
  let left=Infinity,top=Infinity,right=-Infinity,bottom=-Infinity;
  for(let i=0;i<run.obstacle.length;i+=3) {
    left=Math.min(left,projected[i]); right=Math.max(right,projected[i]);
    top=Math.min(top,projected[i+1]); bottom=Math.max(bottom,projected[i+1]);
  }
  raster.save();
  raster.strokeStyle="#ff9292";
  raster.shadowColor="#43111f";
  raster.shadowBlur=4;
  raster.lineWidth=unit*1.5;
  for(const dx of [-1,1]) for(const dy of [-1,1]) {
    const x=(dx<0?left:right)+dx*unit*4, y=(dy<0?top:bottom)+dy*unit*4;
    raster.beginPath();
    raster.moveTo(x-dx*unit*6,y);
    raster.lineTo(x,y);
    raster.lineTo(x,y-dy*unit*6);
    raster.stroke();
  }
  raster.restore();
  if(frame.holder==="carrier") {
    // An annotation, not a substitute collider or a speculative grip path.
    project(...at(run.grips[active],frame.offsets[active]),0);
    const [x,y]=projected;
    raster.save();
    raster.translate(x,y);
    raster.scale(unit,unit);
    raster.strokeStyle="#f6fffe";
    raster.lineWidth=1.5;
    raster.shadowColor="#062035";
    raster.shadowBlur=4;
    raster.beginPath();
    raster.arc(0,0,7,0,2*Math.PI);
    raster.stroke();
    raster.fillStyle="#f6fffe";
    raster.beginPath();
    raster.arc(0,0,2,0,2*Math.PI);
    raster.fill();
    // Keep the support label attached to the measured grip, even through
    // occlusion. It never contributes a surface to the depth buffer.
    const dir=sideOf(active)==="front"?-1:1;
    const dx=clamp(dir*80,46-x/unit,(width-x)/unit-46);
    const dy=clamp(y/unit<145?55:-55,20-y/unit,(rows-y)/unit-20);
    raster.beginPath();
    raster.moveTo(0,0);
    raster.lineTo(dx,dy);
    raster.stroke();
    raster.shadowBlur=0;
    raster.fillStyle="#0a1828";
    raster.fillRect(dx-35,dy-10,70,20);
    raster.strokeRect(dx-35,dy-10,70,20);
    raster.fillStyle="#f6fffe";
    raster.font="bold 11px monospace";
    raster.textAlign="center";
    raster.fillText("CARRIER",dx,dy+4);
    raster.restore();
  }
}

function resize() {
  const w=scene.clientWidth,h=scene.clientHeight;
  if(!w||!h) return;
  const ratio=Math.min(devicePixelRatio,2,Math.sqrt(1400000/(w*h)));
  width=scene.width=grid.canvas.width=Math.round(w*ratio);
  rows=scene.height=grid.canvas.height=Math.round(h*ratio);
  image=raster.createImageData(width,rows);
  pixels=image.data;
  depth=new Float32Array(width*rows);
  still=new Uint8ClampedArray(pixels.length);
  stillDepth=new Float32Array(depth.length);
  cached=false;
  if(run) show(time);
}

// The recorded motions are translations. Dwell at each handoff and use a
// faster illustrative travel speed for the unloaded stop above the pilot.
function schedule() {
  let elapsed=0;
  const dwell={Ready:800,Approach:250,Blocked:2200,Withdraw:550,Resume:400,Seated:800,Locked:1300};
  keys=run.frames.map((frame,i)=>{
    const next=run.frames[i+1];
    const start=elapsed;
    if(next?.stage!==frame.stage) elapsed+=dwell[frame.stage];
    const move=elapsed;
    if(next) {
      const distance=(a,b)=>Math.hypot(...a.map((v,j)=>v-b[j]));
      const travel=Math.max(...panels.map(k=>distance(frame.offsets[k],next.offsets[k])));
      elapsed+=Math.round(Math.max(4*travel,distance(frame.obstacle,next.obstacle)));
    }
    return {start,move,frame};
  });
  duration=elapsed;
  $("timeline").max=duration;
  $("units").replaceChildren();
  for(const unit of units) {
    const b=document.createElement("button");
    b.textContent=title(unit);
    b.onclick=()=>seek(unit,0,"Ready");
    $("units").appendChild(b);
  }
}

// Every pair has two Ready and Seated records. Keep the obstruction and
// final lock directly accessible even while the first half is approaching.
function seek(unit,half,stage) {
  const panel=unit+"-"+sides[half===0?order:1-order];
  const key=keys.find(k=>k.frame.panel===panel && k.frame.stage===stage);
  show(key.start);
  play(false);
}

function events(unit) {
  $("events").replaceChildren();
  for(const stage of ["Ready","Approach","Blocked","Withdraw","Resume","Seated","Locked"]) {
    const b=document.createElement("button");
    b.textContent=stage;
    b.onclick=()=>seek(unit,stage==="Ready"?0:1,stage);
    $("events").appendChild(b);
  }
}

function show(ms) {
  time=clamp(ms,0,duration);
  const i=keys.findLastIndex(k=>k.start<=time);
  const {frame,move}=keys[i],next=keys[i+1];
  const {panel,locks,holder}=frame;
  const unit=unitOf(panel),side=sideOf(panel);
  if(panel!==active) {
    if(!active || unit!==unitOf(active)) events(unit);
    active=panel;
    if(autoView) yaw=defaultYaw();
    if(detail) frameView();
    cached=false;
  }
  let view=frame,stage=frame.stage;
  if(next && time>move) {
    const u=(time-move)/(next.start-move),to=next.frame;
    view={...frame,offsets:{},obstacle:mix(frame.obstacle,to.obstacle,u)};
    for(const k of panels) view.offsets[k]=mix(frame.offsets[k],to.offsets[k],u);
    // Support, locks, gap and revision remain the last committed values.
    stage=to.stage==="Withdraw"?"Withdraw":to.stage==="Resume"?"Resume":"Approach";
  }
  const positioning=stage==="Approach" && next?.frame.stage==="Approach"
    && frame.obstacle.some((v,j)=>v!==next.frame.obstacle[j]);
  const locked=locks.includes(unit);
  const first=side===run.first;
  const target=length(view.offsets[panel])<1e-8;
  const labels={
    Ready:["Ready",first?"The first half is on its carrier. Both halves must seat before the pair can lock.":"One half is mounted. The second half is supported by its carrier."],
    Approach:positioning
      ? ["Positioning stop","The panel stays on its carrier while the stop moves into the insertion path."]
      : ["In transit","The carrier keeps its grip while the approach is checked against the stop and installed surfaces."],
    Blocked:["Held on carrier","The stop blocks the second half. It stays unlocked and supported, clear of the mount."],
    Withdraw:["Panel held","The stop withdraws while the carrier holds the same panel at the accepted position."],
    Resume:target
      ? ["At target","The carrier keeps its grip until support transfers to the mount."]
      : first?["In transit","The first half advances to its mount."]:["Approach resumed","The same panel moves from its held position after the path clears."],
    Seated:["On mount",first?"The mount supports the first half. Its partner is still on the carrier.":"The mount supports both halves. Locking is a separate step."],
    Locked:["Handoff complete","Both halves are seated and the "+unit+" is locked. Both carriers have released their grips."]
  };
  const [status,summary]=labels[stage];
  $("identity").textContent="Pilot 0"+(choice+1)+" · "+title(unit)+" · "+title(side);
  $("title").textContent=stage;
  $("sample").textContent="Panel "+(panels.indexOf(panel)+1)+" of "+panels.length;
  $("state").textContent=status;
  $("state").className=stage==="Blocked"?"red":locked?"mint":side==="rear"?"gold":"ice";
  $("summary").textContent=summary;
  $("handoff").textContent=title(unit)+" handoff";
  $("count").textContent=locks.length+" / "+units.length+" locked";
  $("lock").textContent=locked?"Locked":"Unlocked";
  $("lock").className=locked?"mint":"";
  $("holder").textContent=title(holder);
  $("revision").textContent=frame.revision;
  $("panel").textContent="P0"+(choice+1)+"-"+panel;
  $("gap").textContent=frame.gap_mm==null?"—":"≥ "+(Math.floor(frame.gap_mm*1000)/1000).toFixed(3)+" mm";
  for(const s of sides) {
    const key=unit+"-"+s;
    const distance=length(view.offsets[key]);
    const onMount=key===panel?holder==="mount":s===run.first;
    $(s).textContent=onMount?"Mounted":distance<=1e-8?"At target":distance.toFixed(1)+" mm";
    $(s+"Bar").style.width=100*(1-distance/length(run.frames[0].offsets[key]))+"%";
  }
  $("timeline").value=time;
  $("step").textContent=(i+1)+" / "+keys.length;
  buttons("units").forEach((b,j)=>{
    b.setAttribute("aria-pressed",units[j]===unit);
    b.classList.toggle("done",locks.includes(units[j]));
  });
  buttons("panels").forEach((b,j)=>b.setAttribute("aria-pressed",sides[j]===side));
  for(const b of buttons("events")) b.setAttribute("aria-pressed",b.textContent===stage);
  draw(view);
}

function defaultYaw() {
  const angle=detail?1.02:1.12;
  return sideOf(active)==="front"?angle:Math.PI-angle;
}
function resetView() {
  autoView=true;
  yaw=defaultYaw();
  pitch=.14;
  zoom=1;
}
function select(p,first) {
  const previous=keys?.findLast(k=>k.start<=time)?.frame;
  const half=previous && sideOf(previous.panel)!==run.first?1:0;
  choice=p;
  order=first;
  pilot=pilots[p];
  run=pilot.runs.find(r=>r.first===sides[first]);
  panels=[...new Set(run.frames.map(f=>f.panel))];
  units=[...new Set(panels.map(unitOf))];
  active=panels[0];
  projected=new Float64Array(Math.max(...[...pilot.armor,pilot.skin,pilot.liner,...Object.values(pilot.panels),run.obstacle].map(v=>v.length)));
  buttons("pilots").forEach((b,j)=>b.setAttribute("aria-pressed",p===j));
  buttons("order").forEach((b,j)=>b.setAttribute("aria-pressed",first===j));
  schedule();
  resetView();
  frameView();
  events(units[0]);
  seek(previous?unitOf(previous.panel):units[0],half,previous?.stage??"Ready");
}

function animate(now) {
  if(!playing) return;
  show((now-clock)*Number($("speed").value));
  if(time>=duration) play(false);
  else request=requestAnimationFrame(animate);
}
function resetClock() {
  clock=performance.now()-time/Number($("speed").value);
}
function play(on) {
  cancelAnimationFrame(request);
  playing=on;
  $("play").textContent=on?"Pause":time>=duration?"Replay":"Play";
  if(on) {
    if(time>=duration) show(0);
    resetClock();
    request=requestAnimationFrame(animate);
  }
}
function camera() {
  cached=false;
  show(time);
}
buttons("pilots").forEach((b,i)=>b.onclick=()=>select(i,order));
buttons("order").forEach((b,i)=>b.onclick=()=>select(choice,i));
buttons("panels").forEach((b,i)=>b.onclick=()=>seek(unitOf(active),i===order?0:1,"Ready"));
buttons("camera").forEach((b,i)=>b.onclick=()=>{
  if(i<3) {
    autoView=false;
    yaw=[0,Math.PI/2,Math.PI][i];
    pitch=0;
  } else if(i<5) zoom=clamp(zoom*(i===3?1/1.22:1.22),.6,3);
  else {
    detail=i===5?false:!detail;
    $("detail").setAttribute("aria-pressed",detail);
    resetView();
    frameView();
  }
  camera();
});
scene.onpointerdown=e=>{
  scene.setPointerCapture(e.pointerId);
  drag=[e.clientX,e.clientY,yaw,pitch];
};
scene.onpointermove=e=>{
  if(!drag) return;
  autoView=false;
  yaw=drag[2]-(e.clientX-drag[0])*.009;
  pitch=clamp(drag[3]+(e.clientY-drag[1])*.007,-1.35,1.35);
  camera();
};
scene.onlostpointercapture=()=>{drag=null};
scene.addEventListener("wheel",e=>{
  e.preventDefault();
  zoom=clamp(zoom*Math.exp(-e.deltaY*.0015),.6,3);
  camera();
},{passive:false});
$("timeline").oninput=()=>{show(Number($("timeline").value));play(false)};
$("play").onclick=()=>play(!playing);
$("speed").onchange=resetClock;
new ResizeObserver(resize).observe(scene);
resize();
select(0,0);
play(!matchMedia("(prefers-reduced-motion: reduce)").matches);
