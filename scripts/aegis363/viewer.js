const $=id=>document.getElementById(id), TAU=Math.PI*2;
const {poses,sweeps}=report, cyan="#6ae1ea",amber="#ffc480",red="#ff867e",green="#76e4b4";
const clamp=(x,a,b)=>Math.max(a,Math.min(b,x)), fmt=(x,n=3)=>x.toFixed(n);
const line=(a,b)=>`<div class="row data"><span>${a}</span><span>${b}</span></div>`;
const metric=(label,n,style="")=>`<div><small>${label}</small><b class="${style}">${n} <span>mm</span></b></div>`;
const name=id=>({1:"Spine",2:"Chest",9:"Forearm",14:"Shoulder"})[id];
const gait=p=>({run:"Sprint",walk:"Walk",stand:"Stand"})[p.mode];
const click=(id,fn)=>Array.from($(id).children).forEach((b,i)=>b.onclick=()=>fn(i));
const active=(id,n)=>Array.from($(id).children).forEach((b,i)=>b.setAttribute("aria-pressed",i===n));
let sample=1, view=0, sweep=false, offset=0, u=0.5, yaw, pitch, zoom, drag=null, stream;
$("download").href=URL.createObjectURL(new Blob([JSON.stringify(report,null,2)],{type:"application/json"}));
$("samples").innerHTML=poses.map(p=>`<button><small>Pilot 0${p.pilot} · ${gait(p)} ${p.phase.toFixed(2)}</small><b>${name(p.witness.a[0])} / ${name(p.witness.b[0])}</b></button>`).join("");
function setup(canvas,ratio=2){
  const w=canvas.clientWidth,h=canvas.clientHeight,d=Math.min(devicePixelRatio,ratio);
  canvas.width=Math.round(w*d);canvas.height=Math.round(h*d);
  const g=canvas.getContext("2d"); g.scale(d,d);g.lineJoin="round";g.lineCap="round";
  return {g,w,h,d};
}
function path(g,points,color,width=1,fill=null){
  g.beginPath();for(const [x,y] of points)g.lineTo(x,y);
  if(fill){g.closePath();g.fillStyle=fill;g.fill()}
  g.strokeStyle=color;g.lineWidth=width;g.stroke();
}
function dot(g,x,y,r,fill,stroke="transparent",width=1.5){
  g.beginPath();g.arc(x,y,r,0,TAU);g.fillStyle=fill;g.fill();g.strokeStyle=stroke;g.lineWidth=width;g.stroke();
}
function text(g,str,x,y,color="#dbe6ef",align="left",font="12px monospace"){
  g.font=font;g.textAlign=align;g.fillStyle=color;g.fillText(str,x,y);
}
function focus(x,y,g){
  dot(g,x,y,14,"#ff706344",red,1.5);dot(g,x,y,5,"#ff6259","#fff",2);
}
function readStream(){
  const str=atob(streams[sample]);
  const buf=Uint8Array.from(str,c=>c.charCodeAt(0));
  stream=new DataView(buf.buffer);
}
function rotate(a,b){
  const c=Math.cos(a),s=Math.sin(a),d=Math.cos(b),t=Math.sin(b);
  return (x,y,z)=>[x*c-z*s,-y*d+(x*s+z*c)*t,y*t+(x*s+z*c)*d];
}
// Two-sided software rasterization. Depth tests apply to all installed armor.
// The marker is an annotation, including when a selected face is occluded.
function armor(){
  const canvas=$("scene"), {g,w,h,d}=setup(canvas,1.65);
  const W=canvas.width,H=canvas.height, img=g.createImageData(W,H);
  const pixels=new Uint32Array(img.data.buffer), depths=new Float32Array(W*H).fill(-Infinity);
  const hit=poses[sample].witness,[ax,bx]=[hit.a[0],hit.b[0]];
  const center=view===1?hit.hit.point:[0,sample>=2?11.9:13,0];
  const k=zoom*Math.min(W/(view===1?8:13.2),H/(view===1?6.9:12.8));
  const rot=rotate(yaw,pitch);
  const project=(x,y,z)=>{
    const [X,Y,Z]=rot(x-center[0],y-center[1],z-center[2]);
    return [W/2+k*X,H*.52+k*Y,Z];
  };
  const vertex=i=>project(stream.getFloat32(i,true),stream.getFloat32(i+4,true),stream.getFloat32(i+8,true));
  const arm=[41,201,220],torso=[243,158,66],base=[131,153,178];
  for(let i=0;i<stream.byteLength;i+=37){
    const id=stream.getUint8(i);
    if(view===1&&id!==ax&&id!==bx)continue;
    const [x,y,z]=vertex(i+1),[x1,y1,z1]=vertex(i+13),[x2,y2,z2]=vertex(i+25);
    const left=Math.max(0,Math.ceil(Math.min(x,x1,x2))),right=Math.min(W-1,Math.floor(Math.max(x,x1,x2)));
    const top=Math.max(0,Math.ceil(Math.min(y,y1,y2))),bot=Math.min(H-1,Math.floor(Math.max(y,y1,y2)));
    if(left>right||top>bot)continue;
    const dx=x1-x,dy=y1-y,ex=x2-x,ey=y2-y,dz=z1-z,ez=z2-z;
    const det=dx*ey-ex*dy;
    if(Math.abs(det)<1e-6)continue;
    const nx=k*(dy*ez-dz*ey),ny=k*(dz*ex-dx*ez),nz=det;
    const norm=Math.hypot(nx,ny,nz), lit=Math.sign(nz)*(-.39*nx-.72*ny+.55*nz)/norm;
    const edge=1-Math.abs(nz)/norm, shade=.46+.56*Math.max(0,lit)+.1*edge;
    const shine=48*Math.pow(Math.max(lit,0),12)+18*edge**3;
    const [r,gc,b]=id===ax?arm:id===bx?torso:base;
    const channel=v=>Math.min(255,Math.round(v*shade+shine));
    const rgb=0xff000000|(channel(b)<<16)|(channel(gc)<<8)|channel(r);
    for(let yy=top;yy<=bot;yy++){
      let l=((left-x)*ey-(yy-y)*ex)/det,m=((yy-y)*dx-(left-x)*dy)/det;
      for(let xx=left,idx=yy*W+left;xx<=right;xx++,idx++,l+=ey/det,m-=dy/det){
        if(l<0||m<0||l+m>1)continue;
        const depth=z+l*dz+m*ez;
        if(depth>depths[idx]){depths[idx]=depth;pixels[idx]=rgb}
      }
    }
  }
  for(let i=W;i<pixels.length;i++)if(pixels[i]&&
    (Math.abs(depths[i]-depths[i-W])>.19||Math.abs(depths[i]-depths[i-1])>.19))
    pixels[i]=((pixels[i]>>>1)&0x7f7f7f)|0xff000000;
  g.putImageData(img,0,0);
  const [x,y]=project(...hit.hit.point).map(v=>v/d);
  if(x>0&&x<w&&y>0&&y<h){
    const side=x>w*.51?-1:1, end=clamp(x+side*Math.min(w*.29,170),63,w-63);
    const at=clamp(y-55,78,h-69);
    path(g,[[x,y],[x+side*27,at],[end,at]],"#ffe8e0",1.25);
    g.fillStyle="#381f29";g.beginPath();g.roundRect(end-47,at-14,94,27,5);g.fill();
    text(g,"CROSSING",end,at+4,"#ffada9","center","bold 12px monospace");focus(x,y,g);
  }
}
function triangles(canvas,mini){
  const {g,w,h}=setup(canvas), {world,hit}=poses[sample].witness;
  const rotatePoint=rotate(mini?angles()[0]:yaw,mini?angles()[1]:pitch);
  let limitX=0,limitY=0;
  const tris=world.map(t=>t.map(v=>{
    const p=rotatePoint(...v.map((x,i)=>x-hit.point[i]));
    limitX=Math.max(limitX,Math.abs(p[0]));limitY=Math.max(limitY,Math.abs(p[1]));return p;
  }));
  const scale=Math.min((w-40)/2/limitX,(h-(mini?26:120))/2/limitY)*(mini?1:zoom);
  const center=[w/2,h*(mini?.5:.53)];
  const points=tris.map(t=>t.map(([x,y])=>[center[0]+scale*x,center[1]+scale*y]));
  for(const j of [1,0]){
    const p=points[j],color=j?amber:cyan;
    path(g,p,color,mini?1.3:2,color+"37");
    for(let k=0;k<3;k++){
      const [x,y]=p[k];
      dot(g,x,y,mini?2:3,color);
      if(!mini)text(g,(j?"B":"A")+k,x+7,y-7,color);
    }
  }
  const i=hit.edge;
  path(g,[points[0][i],points[0][(i+1)%3]],"#e5feff",mini?1.8:3.5);
  if(mini)dot(g,...center,4,red,"white");else focus(...center,g);
}
// Pick an angle with visible projected areas for both reference faces.
function angles(){
  let best=-1,result=[0,0];
  for(let i=0;i<30;i++)for(let j=-6;j<=6;j++){
    const a=i*Math.PI/15,b=j*.19,rot=rotate(a,b);
    const score=poses[sample].witness.world.reduce((acc,tri)=>{
      const [[x,y],[p,q],[r,s]]=tri.map(v=>rot(...v));
      return acc*Math.abs((p-x)*(s-y)-(q-y)*(r-x));
    },1);
    if(score>best){result=[a,b];best=score}
  }
  return result;
}
function reset(){
  zoom=1;
  [yaw,pitch]=view===2?angles():[[-.78,.18],[.62,.21],[2.32,.14],[.63,.18]][sample];
  draw();
}
function armorLabels(){
  const pose=poses[sample], w=pose.witness;
  const a=name(w.a[0]),b=name(w.b[0]),e=w.hit.edge;
  $("label").innerHTML=`<small>Pilot 0${pose.pilot} · ${gait(pose)} ${fmt(pose.phase,2)}</small><b>${["Installed armor","Isolated parts","Edge through face"][view]}</b>`;
  $("keyA").textContent=`${a} ${w.a[0]}`;
  $("keyB").textContent=`${b} ${w.b[0]}`;
  $("readout").className="warn dot";$("readout").textContent="Crossing detected";
  $("pair").textContent=a+" × "+b.toLowerCase();
  $("numbers").innerHTML=metric("Surface gap",fmt(w.surface_gap_mm,2),"warn")+metric("Required",fmt(w.required_gap_mm,2));
  $("reason").textContent="The edge passes through the triangle interior. Even a zero gap requirement would fail.";
  $("facts").innerHTML=line(`<span class="a">A · ${a} ${w.a[0]}</span>`,`${w.regions[0]} · △ ${w.a[1]}`)
    +line(`<span class="b">B · ${b} ${w.b[0]}</span>`,`${w.regions[1]} · △ ${w.b[1]}`)
    +line(`Edge A${e} → A${(e+1)%3}`,fmt(w.hit.fraction,8))
    +line("B weights",w.hit.bary.map(v=>fmt(v,4)).join(" · "))
    +line("XYZ · mm",w.hit.point.map(v=>fmt(v*report.mm_per_unit,1)).join(" / "));
  $("noteHead").textContent="Initial fit rejected";
  $("note").textContent="Both pilots’ shoulders cross the chest at rest. These samples leave the first contact time unknown.";
  $("scope").textContent="Aegis 11  /  Rust replay of the original live poses. The marker projects the measured intersection, even through occluding armor. Select Triangles to examine it directly.";
  active("samples",sample);active("views",view);
}

// The chart illustrates the function. Rust establishes the extrema and bracket.
const theta=t=>(t-.5)*Math.PI/3;
const gap=t=>295+sweeps[offset].shift_mm-300*Math.cos(theta(t))-20*Math.abs(Math.sin(theta(t)));
function chart(){
  const {g,w,h}=setup($("chart")), S=sweeps[offset];
  const X=t=>28+t*(w-44),Y=v=>8+(44-v)*(h-30)/52;
  g.fillStyle="#f8767019";g.fillRect(X(0),Y(2),X(1)-X(0),Y(-8)-Y(2));
  for(const val of [40,20,2,-5]){
    path(g,[[X(0),Y(val)],[X(1),Y(val)]],val===2?red:"#344658");
    text(g,String(val),X(0)-7,Y(val)+4,val===2?red:"#9dafc3","right","11px monospace");
  }
  for(const t of [0,.5,1])text(g,String(t),X(t),h-5,"#9dafc3","center","11px monospace");
  for(let i=0;i<300;i++){
    const a=i/300,b=(i+1)/300;
    path(g,[[X(a),Y(gap(a))],[X(b),Y(gap(b))]],gap(a)<2?red:cyan,2.3);
  }
  if(S.bracket){
    const x=X(S.first_limit_u);
    g.setLineDash([3,4]);path(g,[[x,Y(37)],[x,Y(2)]],amber);g.setLineDash([]);
    text(g,"limit",x+4,Y(32),amber,"left","11px monospace");dot(g,x,Y(2),3,amber);
  }
  path(g,[[X(u),Y(44)],[X(u),Y(-8)]],"#ffffff90");
  dot(g,X(u),Y(gap(u)),4,gap(u)<2-1e-9?red:cyan,"#fff");
}
function sweepDrawing(){
  const {g,w,h}=setup($("scene")), S=sweeps[offset];
  const angle=theta(u), near=295+S.shift_mm, clearance=gap(u);
  const k=Math.min((w-65)/350,(h-111)/400);
  const ox=(w-320*k)/2, oy=h*.52;
  const xy=(x,y)=>[ox+k*x,oy-k*y];
  const rot=(x,y,a)=>xy(x*Math.cos(a)-y*Math.sin(a),x*Math.sin(a)+y*Math.cos(a));
  const arm=a=>[[0,-20],[300,-20],[300,20],[0,20]].map(([x,y])=>rot(x,y,a));
  for(const radius of [100,200,300]){
    g.beginPath();g.arc(ox,oy,k*radius,-Math.PI/6,Math.PI/6);g.strokeStyle="#86b1c53b";g.stroke();
  }
  g.setLineDash([4,5]);
  path(g,[xy(-20,0),xy(near+20,0)],"#99bdcb80");
  for(const value of [-1,1]){
    path(g,arm(value*Math.PI/6),"#87adbf79",1,"#78b8e514");
    text(g,(value===1?"+":"−")+"30°",...rot(209,value*38,value*Math.PI/6),"#c1cedc","center");
  }
  path(g,[xy(near-2,200),xy(near-2,-200)],red,1);
  g.setLineDash([]);
  const plate=[[near,-200],[near,200],[near+10,200],[near+10,-200]].map(p=>xy(...p));
  path(g,plate,amber,1.6,"#f7aa586d");
  path(g,arm(angle),cyan,2,"#30c7dd59");
  path(g,[xy(0,0),rot(300,0,angle)],cyan,1);
  dot(g,ox,oy,6,"#142331",cyan,2.2);dot(g,ox,oy,1.5,"#fff");
  const tip=rot(300,angle>0?-20:20,angle), face=xy(near,0)[0];
  const status=clearance<2-1e-9?red:green;
  if(clearance<0){
    g.save();g.beginPath();g.rect(face,0,w,h);g.clip();
    path(g,arm(angle),red,1,"#ff6464");g.restore();
  }
  const height=clamp(tip[1]+(angle>0?40:-40),58,h-52);
  path(g,[tip,[tip[0],height],[face,height],[face,tip[1]]],status,1.3);
  dot(g,tip[0],tip[1],4,status,"#fff");
  dot(g,face,tip[1],2.5,amber);
  text(g,fmt(clearance,3)+" mm",Math.min(face-6,tip[0]-6),height-6,status,"right","bold 13px monospace");
}
function sweepLabels(){
  const S=sweeps[offset],x=gap(u),ok=x>=S.required_mm-1e-9;
  $("label").innerHTML=`<small>Top view · XY</small><b>Rotation ${fmt(60*u-30,2)}°</b>`;
  $("keyA").textContent="Forearm box";$("keyB").textContent="Fixed plate";
  $("readout").textContent=S.bracket?"Motion limited":"Full travel verified";
  $("readout").className="dot "+(S.bracket?"warn":"pass");
  $("pair").textContent="One 60° sweep";
  $("numbers").innerHTML=metric("Current gap",fmt(x),ok?"pass":"warn")+metric("Required",fmt(S.required_mm,2));
  $("time").textContent="u = "+fmt(u,10);
  $("reason").textContent=[
    "Both endpoints clear the plate. Halfway through the turn the box overlaps it by 5 mm along X.",
    "The endpoints and midpoint all clear 2 mm. Two off-center minima still violate the required gap.",
    "The shifted plate clears the entire rotation, including both off-center minima."
  ][offset];
  $("limits").innerHTML=line("Endpoint gaps",fmt(S.gaps_mm[0],6)+" mm")
    +line("Minimum gap",fmt(S.minimum_mm,6)+" mm")
    +line("First limit",S.bracket?fmt(S.first_limit_u,13):"None")
    +line("Safe advance",fmt(S.accepted_u,10));
  $("noteHead").textContent=S.bracket?"First 2 mm boundary":"Full interval";
  $("note").textContent=S.bracket?
    `The limit lies between ${fmt(S.bracket[0],10)} and ${fmt(S.bracket[1],10)}. The checker stops at the lower bound. Scrub beyond it to inspect the rejected motion.`:
    "The signed X gap has a proven lower bound over the full interval from 0 to 1. This result applies only to the rotating box and spanning plate.";
  $("scope").textContent="Analytic control  /  Box 300 × 40 × 30 mm · Plate 10 × 400 × 80 mm · Pivot at the origin. The Rust checker brackets the first limit using the triangulated boxes. The chart illustrates the gap function.";
  $("stops").children[1].disabled=!S.bracket;
  $("u").value=u;
  active("shift",offset);
}
function draw(){
  // A transient layout during rotation or preview resizing can be smaller
  // than the viewport padding. ResizeObserver repaints once it has space.
  if ($("scene").clientWidth < 100 || $("scene").clientHeight < 150) return;
  if(sweep){sweepLabels();sweepDrawing();chart();return}
  armorLabels();if(view===2)triangles($("scene"),false);else armor();
  triangles($("inset"),true);
}
function mode(i){
  sweep=!!i;
  active("modes",i);
  for(const k of ["tools","samples","detail","hint"])$(k).hidden=sweep;
  for(const k of ["plate","scrub","plot"])$(k).hidden=!sweep;
  $("title").textContent=sweep?"Rotating forearm control":"Aegis 11 · Mesh crossing";
  $("subtitle").textContent=sweep?"Find the first 2 mm limit between two clear endpoints.":"Inspect four sampled crossings on the original armor.";
  $("scene").style.cursor=sweep?"default":"grab";
  $("scene").style.touchAction=sweep?"auto":"none";
  $("scene").setAttribute("aria-label",sweep?"Rotating box and fixed plate in plan view":"Drag or use arrow keys to orbit the armor");
  draw();
}
function setU(t){if(t!==null){u=clamp(t,0,1);draw()}}
click("modes",mode);
click("samples",i=>{sample=i;readStream();reset()});
click("views",i=>{view=i;reset()});
click("shift",i=>{offset=i;draw()});
click("stops",i=>setU([0,sweeps[offset].first_limit_u,sweeps[offset].first_minimum_u,.5,1][i]));
$("inspect").onclick=$("inset").onclick=()=>{view=2;reset();$("field").scrollIntoView({block:"nearest"})};
$("u").oninput=e=>setU(+e.target.value);
$("reset").onclick=reset;
function magnify(f){zoom=clamp(zoom*f,.35,30);draw()}
$("plus").onclick=()=>magnify(1.32);$("minus").onclick=()=>magnify(1/1.32);
const scene=$("scene");
scene.onwheel=e=>{if(!sweep){e.preventDefault();magnify(Math.exp(-.001*e.deltaY))}};
scene.onpointerdown=e=>{if(!sweep){scene.setPointerCapture(e.pointerId);drag=[e.clientX,e.clientY,yaw,pitch]}};
scene.onpointermove=e=>{
  if(!drag||sweep)return;
  yaw=drag[2]-(e.clientX-drag[0])*.009;pitch=clamp(drag[3]+(e.clientY-drag[1])*.009,-1.55,1.55);
  requestDraw();
};
scene.onlostpointercapture=()=>drag=null;
scene.onkeydown=e=>{
  if(sweep||!e.key.startsWith("Arrow"))return;
  e.preventDefault();
  yaw+=.12*((e.key==="ArrowRight")-(e.key==="ArrowLeft"));
  pitch=clamp(pitch+.12*((e.key==="ArrowUp")-(e.key==="ArrowDown")),-1.55,1.55);
  draw();
};
function seek(e){const r=$("chart").getBoundingClientRect();setU((e.clientX-r.left-28)/(r.width-44))}
$("chart").onpointerdown=e=>{$("chart").setPointerCapture(e.pointerId);seek(e)};
$("chart").onpointermove=e=>{if($("chart").hasPointerCapture(e.pointerId))seek(e)};
let pending=false;
function requestDraw(){if(!pending){pending=true;requestAnimationFrame(()=>{pending=false;draw()})}}
readStream();yaw=.62;pitch=.21;zoom=1;mode(0);
new ResizeObserver(requestDraw).observe($("field"));
window.onresize=requestDraw;
