"use strict";

// Display only the supplied native samples. The clock picks a recorded pose,
// never a blend between poses. A software depth buffer also works offline
// without WebGL or a graphics driver.
const $ = id => document.getElementById(id);
const {pilots,names,coverage} = JSON.parse($("gait").textContent);
const flexColor=[126,121,209], returnColor=[88,218,168], skinColor=[112,131,154];
const floorGap = mm => mm<2.001 ? ">2.000 mm" : (Math.floor(mm*1000)/1000).toFixed(3)+" mm";
const clamp = (x, lo, hi) => Math.max(lo, Math.min(hi, x));
const scene = $("scene"), raster = scene.getContext("2d");
const ctx = $("pad").getContext("2d");
const graph = $("motion").getContext("2d");
const controls = id => Array.from($(id).children);
const arms = [8, 9, 10, 14, 15, 16], torso = [1, 2, 3];
const paint = id => arms.includes(id) ? [62, 186, 220] :
  torso.includes(id) ? [238, 152, 67] : [159, 184, 209];
const colors = [...Array.from({length:17}, (_, id) => paint(id)), flexColor];
const legend = document.querySelector(".legend");
let pilot, frames, landmarks, index, image, depth, projected, height, floor;
let selectedPilot=0, fit="locked", stage, inspecting=false, palette=colors;
let padView, pixels, width, rows;
let yaw = 0.61, pitch = 0.14, zoom = 1, drag;
let pending, playing = false, start, skinVisible = true;
let layers="flex", direction="all";
const duration = () => frames.at(-1).t;

function resize(canvas, ratio) {
  const w = Math.round(canvas.clientWidth * ratio);
  const h = Math.round(canvas.clientHeight * ratio);
  if (canvas.width !== w || canvas.height !== h) {
    canvas.width = w;
    canvas.height = h;
  }
}

// Affine world transform in row-major form. The rig already carries
// physical millimetres in each joint's local vertex buffer.
function matrix([X,Y,Z,x,y,z,w]) {
  return [
    1-2*(y*y+z*z), 2*(x*y-z*w), 2*(x*z+y*w), X,
    2*(x*y+z*w), 1-2*(x*x+z*z), 2*(y*z-x*w), Y,
    2*(x*z-y*w), 2*(y*z+x*w), 1-2*(x*x+y*y), Z
  ];
}

function extent() {
  let low = Infinity, high = -Infinity;
  const bones = frames[0].bones.map(matrix);
  pilot.armor.forEach((v, id) => {
    const m = bones[id];
    for (let i=0; i<v.length; i+=3) {
      const y = v[i]*m[4]+v[i+1]*m[5]+v[i+2]*m[6]+m[7];
      low = Math.min(low,y);
      high = Math.max(high,y);
    }
  });
  floor = low;
  height = high-low;
}

function render(frame) {
  const W=scene.width, H=scene.height;
  if (!W || !H) return;
  if (!image || image.width!==W || image.height!==H) {
    image=raster.createImageData(W,H);
    pixels=image.data;
    width=W;
    rows=H;
    depth=new Float32Array(W*H);
  }
  depth.fill(-Infinity);
  image.data.fill(0);
  const s=Math.sin(yaw), c=Math.cos(yaw), t=Math.sin(pitch), d=Math.cos(pitch);
  const compact=scene.clientWidth<550;
  const scale=zoom*Math.min(W*1.19,H*(compact ? .69 : .81))/height;
  const centerX=W*.5, centerY=H*(compact ? .52 : .49), pivot=floor+height*.5;
  const ground=centerY+height*.5*scale*d;
  const view=[W,H,scale,ground,t].join(",");
  if (view!==padView) {
    padView=view;
    ctx.canvas.width=W;
    ctx.canvas.height=H;
    // Concentric stage marks sit at the standing sole height.
    if (t>.01) {
      ctx.save();
      ctx.translate(centerX,ground);
      ctx.scale(scale,scale*t);
      const pad=ctx.createRadialGradient(0,0,100,0,0,850);
      pad.addColorStop(0,"#02070eca");
      pad.addColorStop(1,"#28435b00");
      ctx.fillStyle=pad;
      ctx.fillRect(-850,-850,1700,1700);
      ctx.lineWidth=1.55/scale;
      ctx.strokeStyle="#51789188";
      for (const radius of [475,525,775]) {
        ctx.beginPath();
        ctx.arc(0,0,radius,0,Math.PI*2);
        ctx.stroke();
      }
      ctx.restore();
    }
  }
  function project(i,x,y,z) {
    const k=x*s+z*c;
    projected[i]=centerX+(x*c-z*s)*scale;
    projected[i+1]=centerY+(k*t-(y-pivot)*d)*scale;
    projected[i+2]=((y-pivot)*t+k*d)*scale;
  }
  const matrices=frame.bones.map(matrix);
  pilot.armor.forEach((v,id) => {
    const m=matrices[id];
    for (let i=0; i<v.length; i+=3) {
      const x=v[i], y=v[i+1], z=v[i+2];
      project(i, x*m[0]+y*m[1]+z*m[2]+m[3],
        x*m[4]+y*m[5]+z*m[6]+m[7], x*m[8]+y*m[9]+z*m[10]+m[11]);
    }
    // Each half ends with its own extensions. Removing just those faces
    // preserves the #386 side guards in the matching pilot and pose.
    const end=fit==="rear" ? 0 : 9*pilot.front_triangles[id];
    const from=end-9*pilot.return_triangles[id];
    const rearFrom=fit==="front" ? v.length : v.length-9*pilot.rear_return_triangles[id];
    for (let i=0; i<v.length; i+=9) {
      const guard=(i>=from && i<end) || i>=rearFrom;
      if (guard && layers==="original") continue;
      triangle(projected,i,i+3,i+6,guard && !inspecting ? returnColor : palette[id]);
    }
  });
  if (skinVisible) {
    const {positions,bones,weights,indices}=pilot.skin;
    for (let i=0; i<positions.length; i+=3) {
      let X=0,Y=0,Z=0;
      for (let j=0; j<4; j++) {
        const k=4*(i/3)+j, w=weights[k];
        if (!w) continue;
        const id=bones[k], m=matrices[id], bind=pilot.joints[id];
        const x=positions[i]-bind[0], y=positions[i+1]-bind[1], z=positions[i+2]-bind[2];
        X+=w*(x*m[0]+y*m[1]+z*m[2]+m[3]);
        Y+=w*(x*m[4]+y*m[5]+z*m[6]+m[7]);
        Z+=w*(x*m[8]+y*m[9]+z*m[10]+m[11]);
      }
      project(i,X,Y,Z);
    }
    for (let i=0; i<indices.length; i+=3) {
      triangle(projected,3*indices[i],3*indices[i+1],3*indices[i+2],skinColor);
    }
    if (layers==="flex") drawCoverage(projected,indices,scale*coverage.outer_mm,palette[17]);
  }
  raster.putImageData(image,0,0);
}

function reach(frame,side) {
  return frame.bones[side+2][2]-frame.bones[side][2];
}

function plot(frame) {
  const W=graph.canvas.width,H=graph.canvas.height;
  graph.clearRect(0,0,W,H);
  const x=f=>W*f.t/duration();
  const y=v=>H*(.65-v/1050);
  function line(color,points) {
    graph.strokeStyle=color;
    graph.lineWidth=2.8;
    graph.beginPath();
    for (const [a,b] of points) graph.lineTo(a,b);
    graph.stroke();
  }
  line("#415363",[[0,y(0)],[W,y(0)]]);
  line("#67d7f4",frames.map(f=>[x(f),y(reach(f,8))]));
  line("#ffb86a",frames.map(f=>[x(f),y(reach(f,14))]));
  line("#edf4fc",[[x(frame),0],[x(frame),H]]);
  $("plus").textContent="+X  "+reach(frame,8).toFixed(1);
  $("minus").textContent="−X  "+reach(frame,14).toFixed(1);
  $("drop").textContent=(frames[0].bones[0][1]-frame.bones[0][1]).toFixed(1)+" mm";
}

// Weight each ray equally. Averaging per-pose percentages would overweight
// squats and other views where the pilot presents a smaller silhouette.
function summarize(samples,view) {
  const totals={samples:0,before_rigid:0,after_rigid:0,backed:0,uncovered:0};
  for (const {views} of samples) {
    const sources=view==="all" ? Object.values(views) : [views[view]];
    for (const v of sources) {
      for (const k in totals) totals[k]+=v[k];
    }
  }
  return totals;
}

// Use the fixed native sample grid, independent of canvas pixels and zoom.
// Free orbit shows the aggregate of all six directions, never a nearest view.
function exposure() {
  const locked=fit==="locked";
  $("exposure").hidden=!locked;
  $("partialNote").hidden=locked;
  if (!locked) return;
  const scope=$("scope").value;
  const current=pilot.exposure[index];
  const samples=scope==="pose" ? [current] : scope==="all" ? pilot.exposure :
    pilot.exposure.filter((_,i)=>frames[i].stage===frames[index].stage);
  const {samples:rays,before_rigid:before,after_rigid:after,backed,uncovered}=summarize(samples,direction);
  const percent=value=>(100*value/rays).toFixed(1)+"%";
  const old=layers==="original", full=layers==="flex";
  const added=old ? 0 : after-before;
  const flex=full ? backed : 0;
  const exposed=full ? uncovered : rays-before-added;
  const label=scope==="stage" ? frames[index].stage : scope==="all" ? samples.length+" poses" : "Pose "+(index+1);
  $("rayCount").textContent=rays.toLocaleString("en-US")+" rays · "+current.pitch_mm+" mm grid · "+label;
  $("rigidCount").textContent=percent(before);
  $("addedCount").textContent=percent(added);
  $("backedCount").textContent=percent(flex);
  $("openCount").textContent=exposed.toLocaleString("en-US");
  $("openCount").classList.toggle("exposed",exposed>0);
  $("rigidBar").style.width=100*before/rays+"%";
  $("addedBar").style.width=100*added/rays+"%";
  $("flexBar").style.width=100*flex/rays+"%";
  $("gain").textContent="Rigid "+percent(before)+" → "+percent(after);
}

function orientation(view) {
  direction=view;
  $("view").value=view;
  if (view!=="all") {
    yaw={front:0,back:Math.PI,"+x":Math.PI/2,"-x":-Math.PI/2,top:0,bottom:0}[view];
    pitch=view==="top"?Math.PI/2:view==="bottom"?-Math.PI/2:0;
  }
  exposure();
  render(frames[index]);
}

function displayState() {
  const covered=layers==="flex";
  controls("layers").forEach(b=>b.setAttribute("aria-pressed",b.id===layers));
  $("clearance").hidden=!covered;
  $("comparison").hidden=covered;
  $("mode").textContent=covered ? $("flex").textContent : layers==="original"?"Previous · #386":"Extended rigid";
  if (!skinVisible) $("mode").textContent+=" · Pilot hidden";
  $("mode").classList.toggle("warm",!covered);
  $("arms").setAttribute("aria-pressed",skinVisible);
  $("arms").textContent=skinVisible?"Pilot visible":"Pilot hidden";
  $("flexKey").hidden=!covered || !skinVisible;
  $("guardKey").hidden=layers==="original";
}

function highlight(on, pair) {
  inspecting=on;
  const [a,b]=pair;
  palette=on ? colors.map((_,id)=>id===a ? colors[8] : id===b ? colors[1] : [76,92,109]) : colors;
  legend.classList.toggle("active",on);
  legend.children[0].textContent="■ "+(on ? names[a] : "Arms");
  legend.children[1].textContent="■ "+(on ? names[b] : "Torso");
  $("inspect").classList.toggle("active",on);
  $("inspect").setAttribute("aria-pressed",on);
  if (on && b===17) {
    skinVisible=true;
    displayState();
  }
}

function show(i,inspectStage) {
  index=i;
  const f=frames[i];
  const part=landmarks.findLastIndex(k=>k<=index);
  controls("stages").forEach((b,j)=>b.setAttribute("aria-pressed",part===j));
  const gait=f.stage==="Walk" || f.stage==="Sprint";
  const cycle=gait ? Math.min(2,1+Math.floor((f.t-frames[landmarks[part]].t)/(f.stage==="Walk"?1.16:.74))) : 0;
  stage=inspectStage ?? (pilot.bounds[f.stage] ? f.stage : "Sequence");
  const {mm,pair,interval}=pilot.bounds[stage];
  if (Boolean(inspectStage)!==inspecting) highlight(Boolean(inspectStage),pair);
  $("gapLabel").textContent=stage+" armor gap lower bound";
  $("bound").textContent=floorGap(mm);
  $("pair").textContent=pair.map(id=>names[id]).join(" ↔ ");
  $("span").textContent=interval.map(t=>t.toFixed(4)).join(" – ")+" s";
  $("command").textContent=gait ? f.stage+" · "+cycle+" / 2" : f.stage;
  const period=gait ? (f.stage==="Walk"?" · 1.16 s":" · 0.74 s") : "";
  const context=inspecting ? (f.t===interval[0] ? " · Interval start" : " · Preceding pose") : period;
  $("sample").textContent="Pose "+(index+1)+" / "+frames.length+context;
  $("scrub").value=index;
  $("time").textContent=f.t.toFixed(2)+" / "+duration().toFixed(2)+" s";
  exposure();
  plot(f);
  render(f);
}

function select(p) {
  selectedPilot=p;
  const source=pilots[p];
  const cut=fit==="locked" ? source : source.partial[fit];
  const armor=source.armor.map(([vertices,indices],id)=>{
    // Rust emits front first, then rear. Split only the index stream.
    if (fit==="front") indices=indices.slice(0,3*source.front_triangles[id]);
    if (fit==="rear") indices=indices.slice(3*source.front_triangles[id]);
    return expand([vertices,indices]);
  });
  pilot={...source,...cut,armor};
  controls("fit").forEach(b=>b.setAttribute("aria-pressed",b.dataset.fit===fit));
  frames=pilot.frames;
  projected=new Float64Array(Math.max(pilot.skin.positions.length,...pilot.armor.map(v=>v.length)));
  extent();
  landmarks=["Stand","Walk","Sprint","Stop","Squat"].map(stage=>frames.findIndex(f=>f.stage===stage));
  landmarks.push(frames.length-1);
  controls("pilots").forEach((b,i)=>b.setAttribute("aria-pressed",p===i));
  $("scrub").max=frames.length-1;
  const label=$("fit").querySelector('[aria-pressed="true"]');
  $("identity").textContent="Aegis 11 · Pilot 0"+(p+1)+(source.partial?" · "+label.textContent:"");
  $("intervals").textContent=pilot.intervals;
  $("overall").textContent=floorGap(pilot.gap_mm);
  displayState();
  show(index || 0);
}

function animate(now) {
  if (!playing) return;
  const t=Math.min(duration(),((now-start)*Number($("rate").value)/1000)%(duration()+.25));
  const next=frames.findLastIndex(f=>f.t<=t);
  if (next>=0 && next!==index) show(next);
  pending=requestAnimationFrame(animate);
}
function restartClock() {
  start=performance.now()-1000*frames[index].t/Number($("rate").value);
}
function play(on) {
  if (playing===on) return;
  cancelAnimationFrame(pending);
  playing=on;
  $("play").textContent=on?"Pause":"Play";
  if (on) {
    restartClock();
    pending=requestAnimationFrame(animate);
  }
}

function redraw() {
  resize(scene,Math.min(devicePixelRatio,1.8,Math.sqrt(1400000/(scene.clientWidth*scene.clientHeight))));
  resize(graph.canvas,2);
  if (frames) show(index,inspecting ? stage : undefined);
}
controls("pilots").forEach((b,i)=>b.onclick=()=>select(i));
$("fit").hidden=!pilots[0].partial;
controls("fit").forEach(b=>b.onclick=()=>{
  fit=b.dataset.fit;
  $("view").value=direction="all";
  yaw=fit==="rear" ? Math.PI-.61 : .61;
  select(selectedPilot);
});
controls("stages").forEach((b,i)=>b.onclick=()=>{
  play(false);
  const station=landmarks[i];
  // Jump to peak compression so the squat can be inspected while paused.
  show(i===4 ? frames.findIndex(f=>f.stage==="Squat" && f.phase>=.5) : station);
});
$("scrub").oninput=()=>{ play(false); show(Number($("scrub").value)) };
$("play").onclick=()=>play(!playing);
$("rate").onchange=restartClock;
$("inspect").onclick=()=>{
  play(false);
  if (inspecting) return show(index);
  // The limiting interval may begin between samples. Show its preceding
  // recorded pose and retain the interval bound from the native proof.
  const [time]=pilot.bounds[stage].interval;
  show(frames.findLastIndex(f=>f.t<=time),stage);
  if (scene.getBoundingClientRect().top<0) scene.scrollIntoView({block:"start"});
};
$("arms").onclick=()=>{
  skinVisible=!skinVisible;
  displayState();
  render(frames[index]);
};

// Keep layer comparisons beside the model, including on phones.
const compactLayout=matchMedia("(max-width:760px)");
function placeLayers() {
  const target=compactLayout.matches ? document.querySelector("footer") : $("coverage");
  target.insertBefore($("layers"),compactLayout.matches ? target.firstElementChild : $("exposure"));
}
compactLayout.addEventListener("change",placeLayers);
placeLayers();
controls("layers").forEach(b=>b.onclick=()=>{
  play(false);
  layers=b.id;
  skinVisible=true;
  displayState();
  show(index);
});
$("view").onchange=e=>orientation(e.target.value);
$("scope").onchange=exposure;
$("profile").onclick=()=>{
  play(false);
  orientation(direction==="+x"?"-x":"+x");
  if (scene.getBoundingClientRect().top<0) scene.scrollIntoView({block:"start"});
};
$("inner").textContent=coverage.inner_mm+" mm";
$("thickness").textContent=(coverage.outer_mm-coverage.inner_mm).toFixed(1)+" mm";

function magnify(factor) {
  zoom=clamp(zoom*factor,.6,3);
  render(frames[index]);
}
controls("camera").forEach((b,i)=>b.onclick=()=>{
  if (i===3 || i===4) return magnify(i===3?1/1.22:1.22);
  zoom=1;
  if (i===5) {
    yaw=fit==="rear"?Math.PI-.61:.61;
    pitch=.14;
  }
  orientation(["front",direction==="+x"?"-x":"+x","back","all","all","all"][i]);
});
scene.onpointerdown=e=>{
  scene.setPointerCapture(e.pointerId);
  drag={x:e.clientX,y:e.clientY,yaw,pitch};
};
scene.onpointermove=e=>{
  if (!drag) return;
  if (direction!=="all") { $("view").value=direction="all"; exposure(); }
  yaw=drag.yaw-(e.clientX-drag.x)*.009;
  pitch=clamp(drag.pitch+(e.clientY-drag.y)*.009,-1.3,1.3);
  render(frames[index]);
};
scene.onlostpointercapture=()=>{drag=null};
scene.addEventListener("wheel",e=>{
  e.preventDefault();
  magnify(Math.exp(-e.deltaY*.001));
},{passive:false});
new ResizeObserver(redraw).observe(scene);
redraw();
select(0);
play(!matchMedia("(prefers-reduced-motion: reduce)").matches);
