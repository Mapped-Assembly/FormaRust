import * as T from 'three';
import {GLTFLoader} from 'three/addons/loaders/GLTFLoader.js';
import {OrbitControls} from 'three/addons/controls/OrbitControls.js';

const $=id=>document.getElementById(id);
const source=new TextDecoder().decode(Uint8Array.from(atob($('recipe').textContent),c=>c.charCodeAt(0)));
let worker,design,bytes,step,model,renderer,scene,camera,controls,sun;
let busy=true,pending=false,refit=true;
const owner=()=>design.nodes.find(n=>n.id===Number($('owner').value));
const layer=()=>owner().finish.layers[Number($('layer').value)];
const loader=new GLTFLoader();
function render(){renderer.render(scene,camera);}
// Keep interactive fills cheap on software WebGL. Redraw at full
// resolution once the light or camera stops moving.
let settle;
function interact(){
  clearTimeout(settle);
  const ratio=Math.min(2,devicePixelRatio);
  const preview=Math.min(ratio,360/Math.max(1,$('stage').clientWidth));
  if(renderer.getPixelRatio()!==preview)renderer.setPixelRatio(preview);
  render();
  settle=setTimeout(()=>{
    renderer.setPixelRatio(ratio);
    render();
  },300);
}
function fit(){
  if(!model)return;
  const size=new T.Box3().setFromObject(model).getSize(new T.Vector3());
  const distance=Math.max(size.y,size.x/camera.aspect,size.z)*1.94;
  camera.position.set(0,distance,distance*0.32);
  camera.near=distance/100;
  camera.far=distance*50;
  camera.updateProjectionMatrix();
  controls.target.set(0,0,0);
  controls.update();
  render();
}
function light(event){
  const a=Number($('light').value)*Math.PI/180;
  $('lightValue').value=$('light').value+'°';
  sun.position.set(Math.sin(a),Math.cos(a),-0.26);
  if(event)interact();else render();
}
function dispose(root){
  root?.traverse(o=>{
    if(!o.isMesh)return;
    o.geometry.dispose();
    for(const texture of new Set(Object.values(o.material).filter(t=>t?.isTexture))){
      texture.image?.close?.();
      texture.dispose();
    }
    o.material.dispose();
  });
}
function report(err){
  $('error').textContent=String(err);
  $('status').textContent='Cannot export';
  $('step').disabled=$('glb').disabled=$('save').disabled=true;
}
function bake(){
  $('error').textContent='';
  $('status').textContent='Baking…';
  $('step').disabled=$('glb').disabled=$('save').disabled=true;
  if(busy){pending=true;return;}
  busy=true;
  pending=false;
  worker.postMessage({design,owner:owner().id,budget:Number($('budget').value),resolution:512});
}
function showMaps(data,glb){
  const view=new DataView(data.buffer,data.byteOffset);
  const start=28+view.getUint32(12,true);
  const images=glb.parser.json.images.map(({bufferView},i)=>{
    const {byteOffset,byteLength}=glb.parser.json.bufferViews[bufferView];
    const img=document.createElement('img');
    const url=URL.createObjectURL(new Blob([data.subarray(start+byteOffset,start+byteOffset+byteLength)],{type:'image/png'}));
    img.onload=img.onerror=()=>URL.revokeObjectURL(url);
    img.src=url;
    const fig=document.createElement('figure');
    const caption=document.createElement('figcaption');
    caption.textContent=['Base color','Metal/rough','Normal'][i];
    fig.append(img,caption);
    return fig;
  });
  $('maps').replaceChildren(...images);
}
async function receive({data}){
  try{
    if(data.error)throw Error(data.error);
    if(data.ready||pending)return;
    const glb=await loader.parseAsync(data.bytes.buffer,'');
    if(pending){dispose(glb.scene);return;}
    const part=glb.scene.getObjectByProperty('isMesh',true);
    const material=part?.material;
    if(!part?.geometry.hasAttribute('uv')||!part.geometry.hasAttribute('tangent')||
        !material.map||!material.normalMap||!material.roughnessMap||!material.metalnessMap){
      dispose(glb.scene);
      throw Error('GLB reader could not resolve finish inputs');
    }
    if(model){scene.remove(model);dispose(model);}
    model=glb.scene;
    model.position.sub(new T.Box3().setFromObject(model).getCenter(new T.Vector3()));
    scene.add(model);
    if(refit)fit();else render();
    refit=false;
    bytes=data.bytes;
    step=data.step;
    $('step').disabled=!step;
    $('step').title=data.reason||'';
    const {width,height}=glb.parser.json.asset.extras;
    $('resolution').value=width+' × '+height;
    $('time').value=data.hit?'Cache hit':data.ms.toFixed(1)+' ms';
    $('size').value=(bytes.length/1024).toFixed(1)+' KiB';
    showMaps(bytes,glb);
    $('status').textContent='Offline · Ready';
    $('glb').disabled=$('save').disabled=false;
  }catch(err){report(err);}
  finally{busy=false;if(pending)bake();}
}
function angle(){
  $('angle').value=layer().angle_deg;
  $('angleValue').value=$('angle').value+'°';
}
function select(){
  $('layer').replaceChildren(...owner().finish.layers.map((l,i)=>new Option(l.id+' · '+l.effect,i)));
  angle();
  refit=true;
  bake();
}
function load(text){
  const candidate=JSON.parse(text);
  const choices=candidate.nodes.filter(n=>n.finish?.layers?.length);
  if(!choices.length)throw Error('Design needs a finished part');
  design={version:1,motion:candidate.motion||'inspection',nodes:candidate.nodes};
  $('owner').replaceChildren(...choices.map(n=>new Option(n.name||'#'+n.id+' · '+n.feature.kind,n.id)));
  select();
}
function save(name,value,type){
  const a=document.createElement('a');
  a.href=URL.createObjectURL(new Blob([value],{type}));
  a.download=name;
  a.click();
  setTimeout(()=>URL.revokeObjectURL(a.href),30000);
}
function start(){
  renderer=new T.WebGLRenderer({canvas:$('view'),alpha:true,antialias:false});
  renderer.setPixelRatio(Math.min(2,devicePixelRatio));
  scene=new T.Scene();
  camera=new T.PerspectiveCamera(38,1,0.001,10);
  camera.up.set(0,1,0);
  controls=new OrbitControls(camera,$('view'));
  controls.addEventListener('change',interact);
  sun=new T.DirectionalLight(0xfff5df,3.2);
  const rim=new T.DirectionalLight(0xbbeaff,2.2);
  rim.position.set(1,-1,1);
  scene.add(sun,rim,new T.HemisphereLight(0xe7f4ff,0x819ba4,1.25));
  const resize=()=>{
    const {clientWidth:w,clientHeight:h}=$('stage');
    renderer.setSize(w,h,false);
    camera.aspect=w/h;
    camera.updateProjectionMatrix();
    fit();
  };
  new ResizeObserver(resize).observe($('stage'));
  resize();
  light();
  const url=URL.createObjectURL(new Blob([$('worker').textContent],{type:'text/javascript'}));
  worker=new Worker(url);
  URL.revokeObjectURL(url);
  worker.onmessage=receive;
  worker.onerror=e=>report(e.message);
  worker.postMessage({binary:$('binary').textContent});
  $('owner').onchange=select;
  $('layer').onchange=angle;
  $('angle').oninput=()=>$('angleValue').value=$('angle').value+'°';
  $('angle').onchange=()=>{layer().angle_deg=Number($('angle').value);bake();};
  $('budget').onchange=bake;
  $('light').oninput=light;
  $('reset').onclick=fit;
  const examples=JSON.parse(new TextDecoder().decode(Uint8Array.from(atob($('examples').textContent),c=>c.charCodeAt(0))));
  if(examples.length){
    $('gallery').hidden=false;
    examples.unshift([JSON.parse(source).nodes.find(n=>n.finish)?.name||'Original',source]);
    $('example').replaceChildren(...examples.map(([name],i)=>new Option(name,i)));
    $('example').onchange=()=>load(examples[$('example').value][1]);
  }
  $('restore').onclick=()=>{$('example').value='0';load(source);};
  $('step').onclick=()=>save('Finish.step',step,'model/step');
  $('open').onclick=()=>$('file').click();
  $('file').onchange=async e=>{
    try{
      const file=e.target.files[0];
      if(!file)return;
      if(file.size>1000000)throw Error('Design too large');
      load(await file.text());
      $('example').selectedIndex=-1;
    }catch(err){report(err);}
    finally{e.target.value='';}
  };
  $('save').onclick=()=>save('Finish.forma.json',JSON.stringify(design,null,2),'application/json');
  $('glb').onclick=()=>save('Finish.glb',bytes,'model/gltf-binary');
  load(source);
}
try{start();}catch(err){report(err);}
