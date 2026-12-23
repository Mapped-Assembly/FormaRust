import init,{CadDocument} from 'wasm-binding';
import fixture from '../../../fixtures/surface-recipes/wear.json';
import {shade} from './finish.js';

const $=id=>document.getElementById(id);
async function start(){
  const bytes=Uint8Array.from(atob($('binary').textContent),c=>c.charCodeAt(0));
  const stream=new Blob([bytes]).stream().pipeThrough(new DecompressionStream('gzip'));
  await init({module_or_path:await new Response(stream).arrayBuffer()});
  let u=0.02,v=0.5;
  const variants=Array.from(document.querySelectorAll('canvas'),canvas=>{
    const cmd=structuredClone(fixture);
    return {canvas,cmd,doc:new CadDocument(),revision:0};
  });
  const recipe=fixture.nodes[0].finish;
  function draw(){
    $('deg').value=$('light').value+'°';
    for(const {canvas,map,doc} of variants){
      if(!map) continue;
      const {width:w,height:h}=canvas;
      const pixels=shade(map,w,Number($('light').value)*Math.PI/180,h,true);
      const ctx=canvas.getContext('2d');
      ctx.putImageData(new ImageData(pixels,w,h),0,0);
      ctx.beginPath();
      ctx.arc(w*u,h*(1-v),3,0,Math.PI*2);
      ctx.strokeStyle='#102836';
      ctx.lineWidth=2;
      ctx.stroke();
      ctx.strokeStyle='#baffda';
      ctx.lineWidth=1;
      ctx.stroke();
      const stats=canvas.nextElementSibling;
      try{
        const {channels:c,edge_mm:e}=JSON.parse(doc.finish_stack(1,'steel',u,v));
        stats.textContent='Edge '+e.toFixed(1)+' mm · Metallic '+c.metallic.toFixed(2)+' · Roughness '+c.roughness.toFixed(2);
      }catch(error){
        if(!String(error).includes('clipped'))throw error;
        stats.textContent='Inside cutout · no surface';
      }
    }
    $('probe').textContent='Probe X '+(100*u).toFixed(1)+' mm / Y '+(60*v).toFixed(1)+' mm · Seed '+recipe.seed;
  }
  function update(){
    const wear=Number($('wear').value);
    $('depth').textContent=wear+' mm';
    for(const [index,s] of variants.entries()){
      const n=s.cmd.nodes[0];
      n.finish.seed=recipe.seed;
      n.finish.layers[1].coating.wear_mm=index?wear:0;
      n.feature.surface.trims[0].points=$('hole').selectedIndex?
        [[0.2,0.4],[0.3,0.4],[0.3,0.6],[0.2,0.6]]:fixture.nodes[0].feature.surface.trims[0].points;
      s.revision=JSON.parse(s.doc.edit(s.revision,JSON.stringify(s.cmd),false)).revision;
      s.map=s.doc.finish_map(1,'steel',s.canvas.width,s.canvas.height);
    }
    draw();
    $('status').textContent='Offline · Ready';
  }
  for(const {canvas} of variants)canvas.onclick=e=>{
    const r=canvas.getBoundingClientRect();
    u=(e.clientX-r.left)/r.width;
    v=1-(e.clientY-r.top)/r.height;
    draw();
  };
  $('light').oninput=draw;
  $('wear').oninput=()=>$('mm').value=$('wear').value+' mm';
  $('wear').onchange=$('hole').onchange=update;
  $('seed').onclick=()=>{recipe.seed=(recipe.seed+1)%1000001;update();};
  update();
}
start().catch(error=>{$('status').textContent=String(error);console.error(error);});
