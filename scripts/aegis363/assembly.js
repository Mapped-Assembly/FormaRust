"use strict";

// The native trace owns the assembly state. Only draw translations between
// successive accepted poses, never a rejected proposal or a synthetic lock.
const $ = id => document.getElementById(id);
const {pilots} = JSON.parse($("assembly").textContent);
for(const pilot of pilots) {
  pilot.armor=pilot.armor.map(expand);
  for(const key of ["front","rear","skin","liner"]) pilot[key]=expand(pilot[key]);
}
const scene = $("scene"), raster = scene.getContext("2d");
const grid = $("grid").getContext("2d");
const clamp = (x,lo,hi) => Math.max(lo,Math.min(x,hi));
const buttons = id => Array.from($(id).children);
const zero = [0,0,0], sides = ["front","rear"];
const color = {front:[60,194,221],rear:[247,157,64],obstacle:[255,73,86]};
const title = s => s[0].toUpperCase()+s.slice(1);
const length = a => Math.hypot(...a);
const at = (p,offset) => p.map((v,k)=>v+offset[k]);
const mix = (p,q,t) => p.map((v,k)=>v+(q[k]-v)*t);

let pilot,run,second,sign,choice=0,order=0;
let keys,duration,time=0,playing=false,clock,request;
let yaw,pitch,zoom,detail=false,drag;
let pixels,width,rows,depth,image,projected;
let pivot,floor,extent,cached,still,stillDepth;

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
    // Detail view crops the lower body but preserves the approach path.
    lo[1]=Infinity;
    hi[1]=-Infinity;
  }
  for(const key of run.frames) {
    for(const side of sides) include(pilot[side],key[side]);
    include(run.obstacle,key.obstacle);
  }
  pivot=lo.map((v,k)=>(v+hi[k])/2);
  extent=hi.map((v,k)=>v-lo[k]);
  cached=false;
}

function draw(frame) {
  if(!width || !rows) return;
  const s=Math.sin(yaw),c=Math.cos(yaw),t=Math.sin(pitch),d=Math.cos(pitch);
  const compact=scene.clientWidth<550;
  const scale=zoom*Math.min(width*.86/Math.hypot(extent[0],extent[2]),
    rows*(compact?.66:.8)/(extent[1]+120));
  const X=width/2,Y=rows*(compact?.54:.5);
  function project(x,y,z,i) {
    x-=pivot[0]; y-=pivot[1]; z-=pivot[2];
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
  for(const side of sides) mesh(pilot[side],frame[side],color[side]);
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
    project(...at(run.grip,frame[second]),0);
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

// Playback uses illustrative millisecond durations. Pause on the obstruction
// long enough to compare its committed support, latch and revision.
function schedule() {
  let elapsed=0;
  const events=new Map();
  const dwell={Blocked:2500,Seated:1100,Locked:1400,Withdraw:650,Resume:400};
  keys=run.frames.map((f,i)=>{
    const next=run.frames[i+1];
    const start=elapsed;
    if(!events.has(f.stage)) events.set(f.stage,start);
    if(next?.stage!==f.stage) elapsed+=dwell[f.stage]??(i===0?1100:350);
    const move=elapsed;
    if(next) {
      const travel=Math.max(...[...sides,"obstacle"].map(k=>
        Math.hypot(...next[k].map((v,j)=>v-f[k][j]))));
      elapsed+=Math.round(travel*(next.stage==="Withdraw"?2:8));
    }
    return {start,move,frame:f};
  });
  duration=elapsed;
  $("timeline").max=duration;
  $("events").replaceChildren();
  for(const [stage,at] of events) {
    const b=document.createElement("button");
    b.textContent=stage;
    b.onclick=()=>{play(false);show(at)};
    $("events").appendChild(b);
  }
}

function show(ms) {
  time=clamp(ms,0,duration);
  const i=keys.findLastIndex(k=>k.start<=time);
  const {frame,move}=keys[i],next=keys[i+1];
  let view=frame,stage=frame.stage;
  if(next && time>move) {
    const u=(time-move)/(next.start-move);
    view={...frame};
    for(const key of [...sides,"obstacle"]) view[key]=mix(frame[key],next.frame[key],u);
    // During travel the status remains the last committed decision. Only
    // the visible position and distance to the mount interpolate.
    if(next.frame.stage==="Withdraw") stage="Withdraw";
    else if(["Resume","Seated"].includes(next.frame.stage)) stage="Resume";
    else stage="Approach";
  }
  const name=title(second);
  const labels={
    "Front only":["Front only","Rear on carrier","The front chest plate is mounted. The rear plate is supported for approach."],
    "Rear only":["Rear only","Front on carrier","The rear chest plate is mounted. The front plate is supported for approach."],
    Approach:[name+" approach","In transit","The carrier advances toward the mount with the same panel."],
    Blocked:["Blocked","Held on carrier","The obstacle stops the approach. The panel stays supported, clear of its seat and unlocked."],
    Withdraw:["Obstacle withdrawal","Panel held","The obstacle moves up while the carrier holds the panel at the accepted position."],
    Resume:length(view[second])<=1e-8
      ? ["At target","Held on carrier","The panel has reached its target. The carrier retains support until seating."]
      : ["Approach resumed","Same panel","The panel continues from its held position after the path clears."],
    Seated:[name+" seated","On mount","Support has transferred to the mount. Both plates are seated before the lock."],
    Locked:["Fully locked","Handoff complete","Both plates are mounted and the chest is locked. The carrier has released the panel."]
  };
  const [command,status,summary]=labels[stage];
  $("title").textContent=command;
  $("state").textContent=status;
  $("state").className=stage==="Blocked"?"red":frame.locked?"mint":second==="rear"?"gold":"ice";
  $("summary").textContent=summary;
  $("lock").textContent=frame.locked?"Locked":"Unlocked";
  $("lock").className=frame.locked?"mint":"";
  $("holder").textContent=title(frame.holder);
  $("revision").textContent=frame.revision;
  $("sample").textContent="Panel "+run.panel;
  $("gap").textContent=frame.gap_mm==null?"—":"≥ "+(Math.floor(frame.gap_mm*1000)/1000).toFixed(3)+" mm";
  for(const side of sides) {
    const distance=length(view[side]);
    const onMount=side===run.first || frame.holder==="mount";
    $(side).textContent=onMount?"Mounted":distance<=1e-8?"At target":distance.toFixed(1)+" mm";
    $(side+"Bar").style.width=100*(1-distance/length(keys[0].frame[second]))+"%";
  }
  $("timeline").value=time;
  $("step").textContent=(i+1)+" / "+keys.length;
  for(const b of buttons("events")) b.setAttribute("aria-pressed",b.textContent===stage);
  draw(view);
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
function resetView() {
  yaw=sign<0?Math.PI-1.35:1.35;
  pitch=.14;
  zoom=1;
}
function select(p,first) {
  const stage=buttons("events").find(b=>b.getAttribute("aria-pressed")==="true")?.textContent;
  choice=p;
  order=first;
  pilot=pilots[p];
  run=pilot.runs.find(r=>r.first===sides[first]);
  second=sides[1-first];
  sign=second==="front"?1:-1;
  projected=new Float64Array(Math.max(...[...pilot.armor,pilot.skin,pilot.liner,pilot.front,pilot.rear,run.obstacle].map(v=>v.length)));
  $("identity").textContent="Pilot 0"+(p+1)+" · "+title(second)+" chest";
  $("panel").textContent=run.panel;
  buttons("pilots").forEach((b,j)=>b.setAttribute("aria-pressed",p===j));
  buttons("order").forEach((b,j)=>b.setAttribute("aria-pressed",first===j));
  schedule();
  resetView();
  frameView();
  show(keys.find(k=>k.frame.stage===stage)?.start??0);
  play(false);
}

function camera() {
  cached=false;
  show(time);
}
buttons("pilots").forEach((b,i)=>b.onclick=()=>select(i,order));
buttons("order").forEach((b,i)=>b.onclick=()=>select(choice,i));
buttons("camera").forEach((b,i)=>b.onclick=()=>{
  if(i<3) {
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
