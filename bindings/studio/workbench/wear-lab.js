import fixture from '../../../fixtures/surface-recipes/wear.json';

const $=id=>document.getElementById(id);
const canvases=[...document.querySelectorAll('canvas')];
const {width,height}=canvases[0];
const state={width,height,seed:fixture.nodes[0].finish.seed,u:0.02,v:0.5};
let worker,busy=true,queued=false,frame;

function fail(error){
  worker?.terminate();
  cancelAnimationFrame(frame);
  $('status').textContent='Render failed · Reload to retry';
  $('probe').textContent=String(error);
  for(const control of document.querySelectorAll('input,select,button'))control.disabled=true;
}

// A single pending snapshot replaces all intermediate slider positions.
function send(){
  frame=null;
  if(busy||!queued)return;
  busy=true;
  queued=false;
  worker.postMessage({...state,wear:Number($('wear').value),hole:$('hole').selectedIndex,
    light:Number($('light').value)});
}
function update(){
  queued=true;
  $('status').textContent='Rendering…';
  if(!busy&&!frame)frame=requestAnimationFrame(send);
}
function display({state:{u,v,wear,seed},panels}){
  $('depth').textContent=wear+' mm';
  panels.forEach(({pixels,sample},index)=>{
    const canvas=canvases[index];
    const ctx=canvas.getContext('2d');
    ctx.putImageData(new ImageData(pixels,width,height),0,0);
    ctx.beginPath();
    ctx.arc(width*u,height*(1-v),3,0,Math.PI*2);
    ctx.strokeStyle='#102836';
    ctx.lineWidth=2;
    ctx.stroke();
    ctx.strokeStyle='#baffda';
    ctx.lineWidth=1;
    ctx.stroke();
    const stats=canvas.nextElementSibling;
    if(!sample)stats.textContent='Inside cutout · no surface';
    else{
      const {channels:c,edge_mm:e}=sample;
      stats.textContent='Edge '+e.toFixed(1)+' mm · Metallic '+c.metallic.toFixed(2)+' · Roughness '+c.roughness.toFixed(2);
    }
  });
  $('probe').textContent='Probe X '+(100*u).toFixed(1)+' mm / Y '+(60*v).toFixed(1)+' mm · Seed '+seed;
  $('status').textContent='Offline · Ready';
}

function start(){
  const url=URL.createObjectURL(new Blob([$('worker').textContent],{type:'text/javascript'}));
  try{worker=new Worker(url);}finally{URL.revokeObjectURL(url);}
  worker.onerror=e=>fail(e.message||'Worker unavailable');
  worker.onmessage=({data})=>{
    if(data.error)return fail(data.error);
    busy=false;
    if(data.initialized||queued)update();
    else display(data);
  };
  worker.postMessage({binary:$('binary').textContent});
  for(const canvas of canvases)canvas.onclick=e=>{
    const r=canvas.getBoundingClientRect();
    state.u=(e.clientX-r.left)/r.width;
    state.v=1-(e.clientY-r.top)/r.height;
    update();
  };
  $('light').oninput=()=>{$('deg').value=$('light').value+'°';update();};
  $('wear').oninput=()=>$('mm').value=$('wear').value+' mm';
  $('wear').onchange=$('hole').onchange=update;
  $('seed').onclick=()=>{state.seed=(state.seed+1)%1000001;update();};
}
try{start();}catch(error){fail(error);}
