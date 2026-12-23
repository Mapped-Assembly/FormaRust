import {viewport} from './view.js';
import cover from '../../../fixtures/surface-recipes/detail/cover.json';
import engraving from '../../../fixtures/surface-recipes/detail/engraving.json';
import grip from '../../../fixtures/surface-recipes/detail/grip.json';

const fixtures={cover,engraving,grip};
const $=id=>document.getElementById(id);
let view,worker,scene,command,part,busy=true,pending=false,refit=true;
function draw(){if(scene)view.draw(scene,3,false);}
function fit(){
  if(!scene)return;
  view.fit(scene);
  if(part==='cover')view.zoom(1.2);
  draw();
}
function reset(){
  view.iso();
  if(part!=='cover')view.orbit(0,-46);
  fit();
}
function send(){
  if(busy||!pending)return;
  busy=true;
  pending=false;
  $('status').textContent='Rebuilding…';
  worker.postMessage({command});
}
function update(){
  pending=true;
  $('error').textContent='';
  $('xml').disabled=$('step').disabled=true;
  send();
}
function load(key){
  part=key;
  command=structuredClone(fixtures[key]);
  refit=true;
  for(const id in fixtures)$(id).setAttribute('aria-pressed',String(id===key));
  $('title').textContent=key==='cover'?'80 × 50 × 6 mm':'Ø24 × 60 mm';
  const pattern=command.nodes[2].feature.pattern;
  $('params').replaceChildren();
  for(const [field,name,min,max,step] of [
    ['width_mm','Width',1,6,0.5],['depth_mm',key==='grip'?'Height':'Depth',0.5,4,0.5],
    ['spacing_mm','Pitch',7,14,0.5],['count','Repeats',1,8,1]]){
    const label=document.createElement('label');
    const out=document.createElement('output');
    const input=document.createElement('input');
    Object.assign(input,{type:'range',id:field,min,max,step,value:pattern[field]});
    label.append(name,out,input);
    $('params').append(label);
    input.oninput=()=>{out.value=input.value+(field==='count'?'':' mm');};
    input.oninput();
    input.onchange=()=>{pattern[field]=input.valueAsNumber;update();};
  }
  update();
}
function save(id,text,ext){
  const b=$(id);
  b.disabled=false;
  b.onclick=()=>{
    const a=document.createElement('a');
    a.href=URL.createObjectURL(new Blob([text],{type:'application/octet-stream'}));
    a.download=part+'.'+ext;
    a.click();
    setTimeout(()=>URL.revokeObjectURL(a.href),30000);
  };
}
function show({data}){
  busy=false;
  if(pending)return send();
  if(data.error){
    $('status').textContent='Edit rejected';
    $('error').textContent=data.error+' · Last valid geometry retained.';
    return;
  }
  scene=data.scene;
  if(refit)reset();else draw();
  refit=false;
  const volume=scene.bodies[0].analytic_volume;
  const change=volume-(part==='cover'?24000:Math.PI*144*60);
  $('volume').value=volume.toFixed(2)+' mm³';
  $('change').value=(change>0?'+':'')+change.toFixed(2)+' mm³';
  $('mass').value=(data.mass*1000).toFixed(3)+' g';
  save('step',data.step,'step');
  save('xml',data.collision,'xml');
  $('status').textContent='Offline · Ready';
}
function start(){
  const overlay=$('orbit');
  view=viewport($('solid'),overlay);
  let last;
  overlay.onpointerdown=e=>{overlay.setPointerCapture(e.pointerId);last=[e.clientX,e.clientY];};
  overlay.onpointermove=e=>{
    if(!scene||!overlay.hasPointerCapture(e.pointerId))return;
    view.orbit(e.clientX-last[0],e.clientY-last[1]);
    last=[e.clientX,e.clientY];
    draw();
  };
  overlay.onwheel=e=>{e.preventDefault();view.zoom(Math.exp(-e.deltaY/800));draw();};
  window.onresize=fit;
  $('restore').onclick=()=>load(part);
  $('reset').onclick=reset;
  for(const key in fixtures)$(key).onclick=()=>load(key);
  load('grip');
  const url=URL.createObjectURL(new Blob([$('worker').textContent],{type:'text/javascript'}));
  worker=new Worker(url);
  URL.revokeObjectURL(url);
  worker.onmessage=e=>{
    if(e.data.ready){busy=false;send();}
    else if(e.data.error&&!scene&&$('status').textContent==='Loading WASM')fail(e.data.error);
    else show(e);
  };
  worker.onerror=e=>fail(e.message);
  worker.postMessage({binary:$('binary').textContent});
}
function fail(error){$('status').textContent='Unable to load';$('error').textContent=String(error);}
try{start();}catch(error){fail(error);}
