import init, {CadDocument} from 'wasm-binding';
import fixture from '../../../fixtures/surface-recipes/materials.json';
import {drawCoupon,finishes} from './finish.js';

const $ = id => document.getElementById(id);
async function start(){
  const compressed=Uint8Array.from(atob($('binary').textContent),c=>c.charCodeAt(0));
  const stream=new Blob([compressed]).stream().pipeThrough(new DecompressionStream('gzip'));
  await init({module_or_path:await new Response(stream).arrayBuffer()});
  const doc=new CadDocument();
  const layers=fixture.nodes[1].finish.layers;
  const samples=layers.map(layer=>{
    const el=document.createElement('article');
    el.innerHTML='<canvas width="192" height="192"></canvas><h2></h2>'+
      ['Pitch','Roughness','Direction'].map(name=>'<div class="line">'+name+'<b></b></div>').join('');
    el.querySelector('h2').textContent=finishes[layer.effect][0];
    const [pitch,rough,dir]=el.querySelectorAll('b');
    pitch.textContent=layer.pitch_mm+' mm';
    rough.textContent=layer.roughness.toFixed(2);
    const canvas=el.querySelector('canvas');
    canvas.setAttribute('aria-label',finishes[layer.effect][0]);
    $('samples').append(el);
    return {canvas,dir,layer,original:layer.angle_deg};
  });
  let revision=0,playing=false;
  function draw(){
    $('degrees').textContent=$('light').value+'°';
    for(const s of samples)drawCoupon(s.canvas,s.tile,Number($('light').value)*Math.PI/180);
  }
  function rebuild(){
    const angle=Number($('angle').value);
    $('rotation').textContent=angle+'°';
    for(const s of samples){
      s.layer.angle_deg=s.original+angle;
      s.dir.textContent=s.layer.angle_deg+'°';
    }
    doc.edit(revision,JSON.stringify(fixture),false);
    revision++;
    for(const s of samples)s.tile=doc.finish_tile(2,s.layer.id,s.canvas.width,Number($('span').value));
    draw();
  }
  let request;
  function tick(t){
    $('light').value=Math.round(70*Math.sin(t/1700));
    draw();
    request=requestAnimationFrame(tick);
  }
  function toggle(on){
    cancelAnimationFrame(request);
    playing=on;
    $('play').textContent=on?'Pause light':'Sweep light';
    if(on)request=requestAnimationFrame(tick);
  }
  rebuild();
  $('angle').oninput=()=>$('rotation').textContent=$('angle').value+'°';
  $('angle').onchange=$('span').onchange=rebuild;
  $('light').oninput=()=>{toggle(false);draw();};
  $('play').onclick=()=>toggle(!playing);
  $('status').textContent='Offline · Ready';
}
start().catch(error=>{$('status').textContent=String(error);console.error(error);});
