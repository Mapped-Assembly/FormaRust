"use strict";

// Display only the supplied native samples. The clock picks a recorded pose,
// never a blend between poses. A software depth buffer also works offline
// without WebGL or a graphics driver.
const $ = id => document.getElementById(id);
const {pilots} = JSON.parse($("gait").textContent);
const motionBounds = __MOTION_BOUNDS__;
const floorGap = mm => (Math.floor(mm*1000)/1000).toFixed(3)+" mm";
const clamp = (x, lo, hi) => Math.max(lo, Math.min(hi, x));
const scene = $("scene"), raster = scene.getContext("2d");
const ctx = $("pad").getContext("2d");
const graph = $("motion").getContext("2d");
const controls = id => Array.from($(id).children);
const arms = [8, 9, 10, 14, 15, 16], torso = [1, 2, 3];
const paint = id => arms.includes(id) ? [62, 186, 220] :
  torso.includes(id) ? [238, 152, 67] : [159, 184, 209];
const colors = Array.from({length:17}, (_, id) => paint(id));
let pilot, frames, landmarks, index, image, depth, projected, height, floor;
let padView, pixels, width, rows;
let yaw = 0.61, pitch = 0.14, zoom = 1, drag;
let pending, playing = false, start, skinVisible = true;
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

// Project the three corners and rasterize a two-sided triangle. Coordinates
// and depth use the same scale so the face normal is in camera space.
function triangle(data, a, b, c, color) {
  const W = width, H = rows;
  const x = data[a], y = data[a+1], z = data[a+2];
  const x1 = data[b], y1 = data[b+1], z1 = data[b+2];
  const x2 = data[c], y2 = data[c+1], z2 = data[c+2];
  const left = Math.max(0,Math.ceil(Math.min(x,x1,x2)));
  const right = Math.min(W-1,Math.floor(Math.max(x,x1,x2)));
  const top = Math.max(0,Math.ceil(Math.min(y,y1,y2)));
  const bottom = Math.min(H-1,Math.floor(Math.max(y,y1,y2)));
  if (left>right || top>bottom) return;
  const dx=x1-x, dy=y1-y, dz=z1-z, ex=x2-x, ey=y2-y, ez=z2-z;
  const det=dx*ey-ex*dy;
  if (Math.abs(det)<1e-7) return;
  const nx=dy*ez-dz*ey, ny=dz*ex-dx*ez;
  const length=Math.sqrt(nx*nx+ny*ny+det*det);
  const light=Math.max(0,Math.sign(det)*(-.47*nx-.73*ny+.49*det)/length);
  const edge=1-Math.abs(det)/length;
  const shade=.42+.64*light+.14*edge;
  const light2=light*light, light4=light2*light2;
  const shine=58*light4*light4*light4*light2+42*edge*edge*edge;
  const r=Math.min(255,Math.round(color[0]*shade+shine));
  const g=Math.min(255,Math.round(color[1]*shade+shine));
  const bl=Math.min(255,Math.round(color[2]*shade+shine+7));
  for (let row=top; row<=bottom; row++) {
    let u=((left-x)*ey-(row-y)*ex)/det, v=((row-y)*dx-(left-x)*dy)/det;
    for (let col=left, i=row*W+col; col<=right; col++,i++,u+=ey/det,v-=dy/det) {
      if (u<0 || v<0 || u+v>1) continue;
      const d=z+u*dz+v*ez;
      if (d<=depth[i]) continue;
      depth[i]=d;
      pixels[i*4]=r;
      pixels[i*4+1]=g;
      pixels[i*4+2]=bl;
      pixels[i*4+3]=255;
    }
  }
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
    for (let i=0; i<v.length; i+=9) triangle(projected,i,i+3,i+6,colors[id]);
  });
  // The torso underlayer shares the arm vertex buffer, but does not
  // participate in the protected arm-skin pairs.
  if (skinVisible || pilot.skin.torso) {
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
    function drawSkin(faces,color) {
      for (let i=0; i<faces.length; i+=3) {
        triangle(projected,3*faces[i],3*faces[i+1],3*faces[i+2],color);
      }
    }
    if (pilot.skin.torso) drawSkin(pilot.skin.torso,[65,86,114]);
    if (skinVisible) drawSkin(indices,[98,118,151]);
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

function show(i) {
  index=i;
  const f=frames[i];
  const part=landmarks.findLastIndex(k=>k<=index);
  controls("stages").forEach((b,j)=>b.setAttribute("aria-pressed",part===j));
  const gait=f.stage==="Walk" || f.stage==="Sprint";
  const cycle=gait ? Math.min(2,1+Math.floor((f.t-frames[landmarks[part]].t)/(f.stage==="Walk"?1.16:.74))) : 0;
  const stageGap=motionBounds[pilots.indexOf(pilot)][f.stage];
  $("gapLabel").textContent=(stageGap ? f.stage : "Sequence")+" gap lower bound";
  $("bound").textContent=floorGap(stageGap ?? pilot.gap_mm);
  $("command").textContent=gait ? f.stage+" · "+cycle+" / 2" : f.stage;
  const period=gait ? (f.stage==="Walk"?" · 1.16 s":" · 0.74 s") : "";
  $("sample").textContent="Pose "+(index+1)+" / "+frames.length+period;
  $("scrub").value=index;
  $("time").textContent=f.t.toFixed(2)+" / "+duration().toFixed(2)+" s";
  plot(f);
  render(f);
}

function select(p) {
  pilot=pilots[p];
  frames=pilot.frames;
  projected=new Float64Array(Math.max(pilot.skin.positions.length,...pilot.armor.map(v=>v.length)));
  extent();
  landmarks=["Stand","Walk","Sprint","Stop","Squat"].map(stage=>frames.findIndex(f=>f.stage===stage));
  landmarks.push(frames.length-1);
  controls("pilots").forEach((b,i)=>b.setAttribute("aria-pressed",p===i));
  $("scrub").max=frames.length-1;
  $("identity").textContent="Aegis 11 · Pilot 0"+(p+1);
  $("intervals").textContent=pilot.intervals;
  $("overall").textContent=floorGap(pilot.gap_mm);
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
  if (frames) show(index);
}
controls("pilots").forEach((b,i)=>b.onclick=()=>select(i));
controls("stages").forEach((b,i)=>b.onclick=()=>{
  play(false);
  const station=landmarks[i];
  // Jump to peak compression so the squat can be inspected while paused.
  show(i===4 ? frames.findIndex(f=>f.stage==="Squat" && f.phase>=.5) : station);
});
$("scrub").oninput=()=>{ play(false); show(Number($("scrub").value)) };
$("play").onclick=()=>play(!playing);
$("rate").onchange=restartClock;
$("arms").onclick=()=>{
  skinVisible=!skinVisible;
  $("arms").setAttribute("aria-pressed",skinVisible);
  render(frames[index]);
};

function magnify(factor) {
  zoom=clamp(zoom*factor,.6,3);
  render(frames[index]);
}
controls("camera").forEach((b,i)=>b.onclick=()=>{
  if (i===3 || i===4) return magnify(i===3?1/1.22:1.22);
  yaw=[0,Math.PI/2,Math.PI,0,0,.61][i];
  pitch=i===5 ? .14 : 0;
  zoom=1;
  render(frames[index]);
});
scene.onpointerdown=e=>{
  scene.setPointerCapture(e.pointerId);
  drag={x:e.clientX,y:e.clientY,yaw,pitch};
};
scene.onpointermove=e=>{
  if (!drag) return;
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
