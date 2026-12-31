// A read-only view of the displayed pose. No solver handles or commands enter this module.
import { Color, Raycaster } from 'three';

const el = id => document.getElementById(id);
const style = `
.viewDock{display:flex;flex:1;min-width:0;gap:10px}
.viewDock>section{min-width:0}
#inspect[aria-expanded=true]{color:white;background:#12645e;border-color:#12645e}
#inspector{background:#fff;color:#132f3a;border:1px solid #c9d8dd;border-radius:12px;display:flex;flex-direction:column;flex:0 0 clamp(252px,22vw,332px);min-width:0;overflow:hidden}
#inspector .picker{padding:14px;background:#edf5f5;border-bottom:1px solid #d3dfe2}
#inspector .picker>div{display:flex;align-items:center;gap:6px;margin:6px 0 8px}
#inspector button,#inspector select{padding:8px 10px;min-height:38px;font-size:14px}
#inspector button{background:#12645e;color:white;border:1px solid #12645e}
#inspector select{flex:1;min-width:0;color:#132f3a;background:white;border:1px solid #a6bac3}
#inspector h3{font:650 11px/1.4 ui-monospace,monospace;letter-spacing:.09em;text-transform:uppercase;color:#38626a;margin:0}
#coordinates{display:block;font:12px/1.5 ui-monospace,monospace;color:#155450}
#inspector .readout{flex:1;height:0;overflow:auto;padding:0 14px 14px;overscroll-behavior:contain}
#inspector .readout h3{padding-top:13px}
#inspector p{margin:5px 0 0;font:13px/1.5 system-ui;overflow-wrap:anywhere;white-space:pre-line;font-variant-numeric:tabular-nums}
#inspector #lineage{font:12px/1.5 ui-monospace,monospace;color:#415d69}
@media(max-width:760px), (min-width:851px) and (max-width:1100px){
  .viewDock{flex-direction:column}
  #inspector{order:2;flex-basis:clamp(245px,32dvh,310px)}
  #inspector .picker{padding:9px 14px}
}
@media(max-width:850px){#app .viewDock{order:1;flex:none}}
`;

export function inspector(canvas, camera, draw, focus) {
  const listeners=new AbortController();
  const {signal}=listeners;
  const sheet=document.createElement('style');
  sheet.textContent=style;
  document.head.append(sheet);
  const panel=el('inspector'), toggle=el('inspect');
  // Static markup only. Names, measurements and lineage are untrusted text.
  panel.innerHTML=`
    <div class="picker">
      <h3>Selected body</h3>
      <div><select id="entity" aria-label="Body"></select><button id="focusEntity">Focus</button></div>
      <output id="coordinates"></output>
    </div>
    <div class="readout" tabindex="0" aria-label="Observations">
      <h3>Events</h3><p id="events"></p>
      <h3>Assumptions</h3><p id="assumptions"></p>
      <h3>Lineage</h3><p id="lineage"></p>
    </div>`;
  const menu=el('entity'), ray=new Raycaster(), accent=new Color(0x00cdb1);
  let bodies=[], selected, pointer, read;
  const colors=new Map();
  function refresh(){
    if(panel.hidden || !selected || !read)return;
    const xyz=selected.position.toArray().map((v,i)=>'XYZ'[i]+' '+v.toFixed(2));
    const fields={coordinates:selected.userData.measurement??xyz.join('  ')+' mm',...read()};
    for(const [name,value] of Object.entries(fields)){
      if(el(name).textContent!==value)el(name).textContent=value;
    }
  }
  function highlight(){
    // Tint the presentation meshes only. This also works in the Canvas fallback.
    for(const [material,color] of colors)material.color.copy(color);
    colors.clear();
    if(!panel.hidden && selected){
      for(const mesh of selected.children){
        const {material}=mesh;
        colors.set(material,material.color.clone());
        material.color.lerp(accent,.55);
      }
    }
  }
  function show(visible){
    panel.hidden=!visible;
    toggle.setAttribute('aria-expanded',String(visible));
    highlight();refresh();draw();
  }
  // Chromium can suppress the compatibility click immediately after an
  // orbit gesture. Handle a stationary touch directly and consume only its
  // synthetic click. Mouse, keyboard and assistive clicks stay native.
  let tap;
  toggle.addEventListener('touchstart',event=>{
    tap=event.touches.length===1 ? event.touches[0] : null;
  },{signal,passive:true});
  toggle.addEventListener('touchcancel',()=>{tap=null;},{signal});
  toggle.addEventListener('touchend',event=>{
    const start=tap, end=event.changedTouches[0];
    tap=null;
    if(!start || toggle.disabled || !event.cancelable || start.identifier!==end.identifier ||
      Math.hypot(end.clientX-start.clientX,end.clientY-start.clientY)>6)return;
    event.preventDefault();
    show(panel.hidden);
  },{signal,passive:false});
  toggle.onclick=()=>show(panel.hidden);
  menu.onchange=()=>{selected=bodies[menu.selectedIndex];show(true);};
  el('focusEntity').onclick=()=>{
    if(selected){
      focus(selected);
      canvas.scrollIntoView({block:'nearest'});
    }
  };
  // A drag, pinch or secondary touch must never change the selection.
  canvas.addEventListener('pointerdown',e=>{
    pointer=e.isPrimary && e.button===0 ? e : null;
  },{signal});
  canvas.addEventListener('pointercancel',()=>{pointer=null;},{signal});
  canvas.addEventListener('pointermove',e=>{
    if(pointer && Math.hypot(e.clientX-pointer.clientX,e.clientY-pointer.clientY)>6)pointer=null;
  },{signal});
  canvas.addEventListener('pointerup',e=>{
    if(pointer?.pointerId!==e.pointerId || toggle.disabled)return;
    pointer=null;
    const rect=canvas.getBoundingClientRect();
    ray.setFromCamera({x:2*(e.clientX-rect.left)/rect.width-1,y:1-2*(e.clientY-rect.top)/rect.height},camera);
    let hit=ray.intersectObjects(bodies,true)[0]?.object;
    while(hit && !bodies.includes(hit))hit=hit.parent;
    if(!hit)return;
    menu.selectedIndex=bodies.indexOf(hit);
    selected=hit;
    show(true);
  },{signal});
  const full=el('full');
  full.disabled=!document.fullscreenEnabled;
  full.onclick=async()=>{
    try{
      if(document.fullscreenElement)await document.exitFullscreen();
      else await document.documentElement.requestFullscreen();
    }catch{
      el('notice').textContent='Fullscreen unavailable. Allow fullscreen in your browser and try again.';
    }
  };
  document.addEventListener('fullscreenchange',()=>{
    full.setAttribute('aria-pressed',String(Boolean(document.fullscreenElement)));
  },{signal});
  return {
    dispose(){
      listeners.abort();
      sheet.remove();
      toggle.onclick=menu.onchange=el('focusEntity').onclick=full.onclick=null;
      colors.clear();
      bodies=[];
      selected=pointer=read=null;
    },
    install(root,preferred){
      colors.clear();
      bodies=root.children.filter(node=>node.children.length);
      const chart=bodies[0]?.userData.measurement!=null;
      panel.querySelector('h3').textContent=chart?'Selected measurement':'Selected body';
      menu.setAttribute('aria-label',chart?'Measurement':'Body');
      selected=bodies.find(node=>node.name===selected?.name) ||
        bodies.find(node=>node.name===preferred) || bodies[0];
      menu.replaceChildren(...bodies.map((body,index)=>new Option(body.name||'Body '+(index+1),body.name||String(index))));
      menu.selectedIndex=bodies.indexOf(selected);
      toggle.disabled=!selected;
      highlight();
    },
    update(observation){read=observation;refresh();},
    clear(){
      show(false);
      toggle.disabled=true;
      read=selected=pointer=null;
      bodies=[];
    },
  };
}
