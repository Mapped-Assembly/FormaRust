import {makeViewer} from '../viewer.js';
const $=id=>document.getElementById(id);
const bytes=id=>Uint8Array.from(atob($(id).textContent),c=>c.charCodeAt(0));
const worker=new Worker(URL.createObjectURL(new Blob([bytes('worker')],{type:'text/javascript'})));
const colors=['#71e8cb','#ffad64','#a7abff'];
const viewer=makeViewer($('view'),null,null,true);
const ctx=$('chart').getContext('2d');
const send=data=>worker.postMessage(data);
let scene, all, cad, playing=true, busy=true, previous=0, mode='cut', finished=false;
for(const [i,color] of colors.entries()){
  $('rows').insertAdjacentHTML('beforeend',`<div class="piston"><div class="line"><b style="color:${color}">P0${i+1}</b><span id="phase${i}"></span><span id="load${i}"></span><span id="lift${i}"></span></div><div class="track"><div class="fill" id="fill${i}" style="background:${color}"></div></div></div>`);
}
function display(name,orientation='top'){
  mode=name;
  for(const id of ['outer','cut','core']) $(id).classList.toggle('active',id===name);
  if(!scene)return;
  scene.geoms=all.filter(g=>{
    const id=g.id.slice(4);
    if(name==='outer')return true;
    if(/^(eccentric|race|piston_|shoe_)/.test(id)) return true;
    if(name==='core')return false;
    return /^(rear|wall_|boss_|cylinder_|seat_|plug_|rim_|journal_back|shaft|key|tip)/.test(id);
  });
  viewer.view(orientation);
  viewer.scale(name==='outer'?1.16:name==='core'?1.55:1.03);
}
for(const id of ['outer','cut','core']) $(id).onclick=()=>display(id,id==='outer'?'iso':'top');
$('top').onclick=()=>display(mode);
$('iso').onclick=()=>display(mode,'iso');
$('restart').onclick=()=>location.reload();
$('play').onclick=()=>{
  if(finished)return;
  playing=!playing;
  $('play').textContent=playing?'Pause':'Resume';
  send({play:playing});
};
$('step').onclick=()=>send({file:'assembly.step'});
$('cad').onclick=()=>send({file:'cad.json'});
function update(r){
  const {cams,...stats}=r;
  window.summary={...stats,cams:cams.map(({trace,...s})=>s)};
  $('time').textContent=r.seconds.toFixed(3)+' s  /  60 s test';
  $('rpm').textContent=Math.round(r.rpm);
  $('rev').textContent=Math.floor(r.angle/360+1e-7);
  $('angle').textContent=(r.angle%360).toFixed(1)+'°';
  if(r.turns){
    $('cc').textContent=r.cc.toFixed(4);
    $('flow').textContent=r.lpm.toFixed(3);
    $('note').textContent='Catalog 0.6300 cm³/rev  ·  '+r.turns+' measured turn'+(r.turns===1?'':'s');
  }
  ctx.fillStyle='#0b151e';ctx.fillRect(0,0,600,216);
  ctx.fillStyle='#223643';
  for(let i=0;i<=6;i++)ctx.fillRect(i*100,0,2,216);
  for(let i=0;i<=4;i++)ctx.fillRect(0,i*54,600,2);
  const stroke=2*cad.derived_eccentricity_mm;
  for(const [i,c] of cams.entries()){
    if(c.lift===undefined)continue;
    $(`phase${i}`).textContent=c.out?'Discharge':'Intake';
    $(`load${i}`).textContent=c.force.toFixed(1)+' N';
    $(`lift${i}`).textContent=c.lift.toFixed(2)+' mm';
    $(`fill${i}`).style.width=Math.min(100,Math.max(0,c.lift*100/stroke))+'%';
    ctx.lineWidth=4;ctx.strokeStyle=colors[i];ctx.beginPath();
    c.trace.forEach((v,j)=>{if(v!==null)ctx.lineTo(j*600/179,204-192*v/stroke);});
    ctx.stroke();
  }
  ctx.fillStyle='white';ctx.fillRect((r.angle%360)*600/360,0,2,216);
}
function fail(error){
  finished=true;
  $('status').textContent='Stopped';
  $('fault').textContent=error;
  $('play').disabled=true;
}
worker.onerror=e=>fail(e.message);
worker.onmessage=({data:d})=>{
  if(d.file){
    const a=document.createElement('a');
    a.href=URL.createObjectURL(new Blob([d.bytes]));
    a.download=d.file;
    a.click();setTimeout(()=>URL.revokeObjectURL(a.href),5000);
    return;
  }
  if(d.error){fail(d.error);return;}
  if(d.model){
    scene=d.model;all=scene.geoms;cad=d.cad;
    for(const g of all){
      const group=/^viz_(?:piston|cylinder)_(\d)$/.exec(g.id);
      if(group)g.color=[[.08,.65,.56],[.9,.42,.13],[.43,.41,.88]][Number(group[1])];
    }
    viewer.build(scene,d.frame);
    display(mode,mode==='outer'?'iso':'top');
    $('parts').textContent=`${cad.parts.length} solids  ·  Forma Rust/WASM  ·  MuJoCo ${d.engine}  ·  Offline`;
    for(const id of ['play','step','cad'])$(id).disabled=false;
    send({play:true});
    return;
  }
  $('status').textContent=d.status;
  $('status').dataset.state=d.status;
  if(d.status==='completed'){
    finished=true;
    $('play').disabled=true;
    $('play').textContent='Complete';
  }
  viewer.frame(d.frame);
  update(d.readings);
  busy=false;
};
function draw(now){
  if(scene)viewer.draw();
  if(!busy && playing && !finished){
    const speed=Number($('speed').value);
    send({dt:Math.min(0.1,(now-previous)/1000)*speed});
    previous=now;
    busy=true;
  }
  requestAnimationFrame(draw);
}
send({forma:bytes('forma'),mujoco:bytes('mujoco')});
requestAnimationFrame(draw);
