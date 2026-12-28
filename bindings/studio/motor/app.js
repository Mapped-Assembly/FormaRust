import {makeViewer} from '../viewer.js';
const $=id=>document.getElementById(id);
const bytes=id=>Uint8Array.from(atob($(id).textContent),c=>c.charCodeAt(0));
const worker=new Worker(URL.createObjectURL(new Blob([bytes('worker')],{type:'text/javascript'})));
const viewer=makeViewer($('view'),null,null,true);
const ctx=$('chart').getContext('2d');
const views=['inside','coil','wiring','full','rotor','split'];
const magnetKey=$('legend').innerHTML;
const legends={
  inside:magnetKey,rotor:magnetKey.split('&nbsp;')[0],
  coil:'Ø0.46 mm copper  ·  0.50 mm pitch',
  wiring:'<i style="background:#ffad5e"></i>A <i style="background:#70d6ff"></i>B <i style="background:#69e5bc"></i>C <i style="background:#ced2e8"></i>Neutral',
};
const phases=[[1,.42,.095],[.12,.6,1],[.07,.83,.55]];
const stages=[['No load',24,0,4730],['Rated load',24,69.6,3480],['Locked by brake',24,420,0],
  ['Recovery',24,0,4730],['Half voltage',12,0,null]];
const inputs=['volts','load','free','rated','stall','play','speed','sweep'];
const history=[];
const fmt=(v,digits)=>Number(v.toFixed(digits)).toFixed(digits);
let pending=false,scene,all,last,mode='inside',playing=true,busy=true,previous=0,stage=-1,batch=0;
function setInputs(volts,load){
  $('volts').value=volts;
  $('load').value=load;
  $('voltsOut').value=volts+' V';
  $('loadOut').value=load+' mNm';
  $('warn').textContent=load>69.6?'Above continuous rating · simulation only':volts===0?'Shorted phases · electrical braking':'';
}
for(const id of ['volts','load']) $(id).oninput=()=>setInputs(+$('volts').value,+$('load').value);
for(const [i,id] of ['free','rated','stall'].entries()) $(id).onclick=()=>setInputs(24,stages[i][2]);
for(const file of ['step','cad']) $(file).onclick=()=>worker.postMessage({file:file==='step'?'assembly.step':'cad.json'});
$('reset').onclick=()=>location.reload();
function status(){
  $('status').textContent=stage>=0?'Testing':busy&&!playing?'Pausing':playing?'Running':'Paused';
  $('play').textContent=playing?'Pause':'Resume';
}
$('play').onclick=()=>{playing=!playing;previous=performance.now();status();};
function cycle(){
  const [label,v,b]=stages[stage];
  setInputs(v,b);
  $('progress').textContent=(stage+1)+'/5 · '+label;
  batch=0;
}
$('sweep').onclick=()=>{
  if(!scene||stage>=0)return;
  if(busy){pending=true;return;}
  pending=false;
  stage=0;
  history.length=0;
  history.push({time:0,rpm:0,load:0,volts:24});
  window.resultsLog=[];
  $('results').hidden=false;
  $('tests').replaceChildren();
  for(const id of inputs)$(id).disabled=true;
  playing=true;
  status();
  cycle();
};
function finishStage(s){
  const [name,,,target]=stages[stage];
  window.resultsLog.push({...s,name});
  $('tests').insertAdjacentHTML('beforeend',`<tr><td>${name}</td><td>${fmt(s.rpm,1)}</td><td>${target??'—'}</td><td>${s.amps.toFixed(3)}</td><td>${fmt(s.watts,2)}</td></tr>`);
  if(++stage<stages.length){cycle();return;}
  stage=-1;
  playing=false;
  for(const id of inputs)$(id).disabled=false;
  $('progress').textContent='Complete';
  status();
}
function pose(){
  if(!last)return;
  if(mode==='wiring'){
    const fixed=last.bodies.find(b=>b.index===0);
    viewer.frame({...last,bodies:[{...fixed,position_mm:[0,10,5]}]});
    return;
  }
  if(mode==='coil'){
    const fixed=last.bodies.find(b=>b.index===0);
    viewer.frame({...last,bodies:[{...fixed,position_mm:[-12.175,0,7.7]}]});
    return;
  }
  if(mode!=='split'){viewer.frame(last);return;}
  // Spread only viewer instances along Z. The physical bodies remain assembled.
  const base=last.bodies.find(b=>b.index===0);
  const lifted=[18,36].map((dz,i)=>({...base,index:i+2,position_mm:[0,0,dz]}));
  viewer.frame({...last,bodies:[...last.bodies,...lifted]});
}
function show(name,camera){
  mode=name;
  for(const id of views)$(id).classList.toggle('on',id===name);
  $('legend').style.display=legends[name]?'flex':'none';
  $('legend').innerHTML=legends[name]??'';
  if(!scene)return;
  for(const g of all){
    g.body=name==='split'&&!g.original?(g.cover?3:2):g.original;
    g.color=name==='wiring'?(g.netColor??g.copper):g.copper;
  }
  scene.geoms=all.filter(g=>{
    if(name==='rotor')return g.original===1;
    if(name==='coil')return /^(coil|former|tooth|tip)_0$/.test(g.part);
    if(name==='wiring')return g.netColor!==undefined;
    return name!=='inside'||!g.cover;
  });
  viewer.view(camera);
  const top=camera==='top';
  const compact=$('view').clientWidth<$('view').clientHeight*1.22;
  const factor=compact?0.88:1;
  viewer.scale(({inside:top?1.84:1.78,coil:4,wiring:top?1.47:1.64,rotor:top?1.77:1.7,full:top?1.02:1.26,split:top?1:1.02})[name]*factor);
  pose();
}
for(const id of views)$(id).onclick=()=>show(id,id==='wiring'?'top':'iso');
for(const id of ['top','iso'])$(id).onclick=()=>show(mode,id);
function plot(s){
  history.push(s);
  if(history.length>240)history.shift();
  ctx.fillStyle='#0a141f';ctx.fillRect(0,0,640,152);
  ctx.fillStyle='#203444';
  for(let i=0;i<5;i++)ctx.fillRect(0,5+35*i,640,2);
  const first=history[0].time;
  const span=Math.max(.00001,s.time-first);
  const x=p=>(p.time-first)*638/span;
  ctx.strokeStyle='#64e8c7';ctx.lineWidth=4;ctx.beginPath();
  for(const p of history)ctx.lineTo(x(p),145-140*p.rpm/5000);
  ctx.stroke();
  ctx.fillStyle='#ffae67';
  for(let i=1;i<history.length;i++){
    if(history[i].load!==history[i-1].load||history[i].volts!==history[i-1].volts)ctx.fillRect(x(history[i]),0,2,152);
  }
  $('scale').textContent=(1000*span).toFixed(0)+' ms';
}
function update(s){
  window.motor=s;
  $('rpm').textContent=Math.round(s.rpm);
  $('amps').textContent=fmt(s.amps,2);
  $('torque').textContent=fmt(s.torque,1);
  $('watts').textContent=fmt(s.watts,2);
  $('clock').textContent=s.time.toFixed(3)+' s  ·  '+(s.angle/(2*Math.PI)).toFixed(2)+' rev';
  $('sector').textContent='Sector '+(s.sector+1)+' / 6';
  for(const [i,v] of s.phases.entries()){
    const label=$('phase'+i);
    label.textContent='ABC'[i]+' '+(v>=.005?'+':'')+fmt(v,2);
    label.style.color=Math.abs(v)<.005?'#a0b3c4':v>0?'#ffae67':'#76d5ff';
  }
  for(const g of all){
    if(g.phase===undefined)continue;
    const a=Math.min(1,Math.abs(s.phases[g.phase])/Math.max(.08,...s.phases.map(Math.abs)));
    g.copper=[.77+.25*a,.29+.16*a,.08+.06*a];
    if(mode!=='wiring')g.color=g.copper;
  }
  plot(s);
}
function fail(error){
  playing=false;busy=true;
  $('fault').textContent=error;
  $('status').textContent='Fault';
  for(const id of inputs)$(id).disabled=true;
}
worker.onerror=e=>fail(e.message);
worker.onmessage=({data:d})=>{
  if(d.error){fail(d.error);return;}
  if(d.file){
    const a=document.createElement('a');
    a.href=URL.createObjectURL(new Blob([d.bytes]));
    a.download=d.file;a.click();setTimeout(()=>URL.revokeObjectURL(a.href),5000);return;
  }
  last=d.frame;
  if(d.model){
    scene=d.model;all=scene.geoms;
    const parts=new Map(d.cad.parts.map(p=>['viz_'+p.id,p]));
    for(const g of all){
      const p=parts.get(g.id);
      g.original=g.body;
      g.copper=g.color;
      g.part=p.id;
      g.cover=['mount','electronics','connector'].includes(p.role)||/^(trace|via|riser)_/.test(p.id);
      const [kind,k]=p.id.split('_');
      if(p.role==='winding') g.phase=p.phase;
      if(['coil','tap','feed'].includes(kind))g.netColor=phases[[0,2,1][Number(k)%3]];
      if(p.role==='bus')g.netColor=phases[Number(k)];
      if(kind==='pin')g.netColor=phases[d.cad.phase_pin_indices.indexOf(Number(k))];
      if(kind==='neutral')g.netColor=[.81,.84,.92];
    }
    for(let i=0;i<3;i++)$('phases').insertAdjacentHTML('beforeend',`<div class="phase" id="phase${i}"></div>`);
    $('parts').textContent=`${all.length} solids  ·  Rust/WASM  ·  MuJoCo ${d.engine}  ·  Offline`;
    window.motorInertia=d.inertia;
    viewer.build(scene,last);
    show(mode,'iso');
    for(const id of ['step','cad','play','sweep'])$(id).disabled=false;
    previous=performance.now();
  }
  busy=false;
  if(d.sample){
    update(d.sample);
    if(stage>=0 && ++batch===12)finishStage(d.sample);
  }
  if(pending)$('sweep').onclick();
  pose();
  status();
};
function draw(now){
  if(scene && (stage<0 || batch===0))viewer.draw();
  if(playing&&!busy){
    const dt=Math.min(.05,Math.max(0,(now-previous)/1000));
    const steps=stage>=0?1250:Math.max(1,Math.round(dt*50000*Number($('speed').value)));
    busy=true;
    previous=now;
    worker.postMessage({steps,volts:+$('volts').value,load:+$('load').value,reset:stage===0&&batch===0});
  }
  requestAnimationFrame(draw);
}
worker.postMessage({forma:bytes('forma'),mujoco:bytes('mujoco')});
requestAnimationFrame(draw);
