// Standalone live viewer. Geometry and every pose come from the MuJoCo worker.
import * as THREE from 'three';
import { OrbitControls } from 'three/addons/controls/OrbitControls.js';
import { openWorkerRuntime } from '../browser/index.js';

const el = id => document.getElementById(id);
const text = (id, value) => { el(id).textContent = value; };
const url = bytes => URL.createObjectURL(new Blob([bytes], {type:'application/zip'}));

function geometry(g) {
  const [x,y,z] = g.size_mm;
  if (g.type === 6) return new THREE.BoxGeometry(2*x,2*y,2*z);
  if (g.type === 5) return new THREE.CylinderGeometry(x,x,2*y,48).rotateX(Math.PI/2);
  if (g.type === 2) return new THREE.SphereGeometry(x,32,16);
  throw Error('Unsupported geom '+g.type+'. Export a box, cylinder or sphere workcell.');
}

function build(model) {
  const group = new THREE.Group();
  for (const body of model.bodies) {
    const node = new THREE.Group();
    node.name = body.name;
    node.userData.index = body.index;
    group.add(node);
  }
  for (const geom of model.geoms) {
    const parent = group.children.find(b=>b.userData.index===geom.body);
    if (!parent || !geom.color[3]) continue;
    const color = new THREE.Color(...geom.color.slice(0,3)).convertSRGBToLinear();
    const mesh = new THREE.Mesh(geometry(geom),new THREE.MeshStandardMaterial({color,roughness:.72}));
    mesh.position.fromArray(geom.position_mm);
    const [w,x,y,z] = geom.quaternion;
    mesh.quaternion.set(x,y,z,w);
    mesh.castShadow = mesh.receiveShadow = true;
    parent.add(mesh);
  }
  return group;
}

function pose(group,frame) {
  const matrix = new THREE.Matrix4();
  for(const b of frame.bodies) {
    const body = group.children.find(node=>node.userData.index===b.index);
    const [a,c,d,e,f,g,h,i,j]=b.rotation;
    matrix.set(a,c,d,0,e,f,g,0,h,i,j,0,0,0,0,1);
    body.quaternion.setFromRotationMatrix(matrix);
    body.position.fromArray(b.position_mm);
  }
}

function viewport() {
  const canvas=el('scene');
  if(!canvas.getContext('webgl2',{antialias:true})) throw Error('WebGL 2 unavailable. Enable hardware acceleration or use another browser.');
  const renderer=new THREE.WebGLRenderer({canvas,antialias:true});
  renderer.setPixelRatio(Math.min(devicePixelRatio,2));
  renderer.shadowMap.enabled=true;
  renderer.shadowMap.type=THREE.PCFSoftShadowMap;
  const scene=new THREE.Scene(),camera=new THREE.PerspectiveCamera(34,1,.1,100000);
  scene.background=new THREE.Color(0xdce3e6);
  camera.up.set(0,0,1);
  const orbit=new OrbitControls(camera,canvas);
  orbit.maxPolarAngle=Math.PI*.49;
  const sun=new THREE.DirectionalLight(0xfff3d9,2.4);
  sun.castShadow=true;
  sun.shadow.mapSize.set(1536,1536);
  scene.add(sun,sun.target,new THREE.HemisphereLight(0xf8fbff,0xcdd6df,1.75));
  let group, last;
  const draw=()=>renderer.render(scene,camera);
  orbit.addEventListener('change',draw);
  function fit(name) {
    if(!group)return;
    const bounds=new THREE.Box3().setFromObject(group.getObjectByName(name)||group);
    const size=bounds.getSize(new THREE.Vector3()).length()||1;
    const center=bounds.getCenter(new THREE.Vector3());
    orbit.target.copy(center);
    camera.position.set(.53,-1.1,.85).normalize().multiplyScalar(size*1.58/Math.min(1,camera.aspect)).add(center);
    camera.near=size/1000;
    camera.far=size*100;
    camera.updateProjectionMatrix();
    orbit.update();
    draw();
  }
  const resize=()=>{
    const {clientWidth:w,clientHeight:h}=canvas;
    renderer.setSize(w,h,false);
    camera.aspect=w/h;
    camera.updateProjectionMatrix();
    fit();
  };
  new ResizeObserver(resize).observe(canvas);
  resize();
  return {
    fit,
    install(next, frame) {
      if(group) {
        scene.remove(group);
        group.traverse(node=>{node.geometry?.dispose();node.material?.dispose();});
      }
      group=next;
      scene.add(group);
      pose(group,frame);
      const box=new THREE.Box3().setFromObject(group);
      const size=box.getSize(new THREE.Vector3()).length();
      const center=box.getCenter(new THREE.Vector3());
      sun.target.position.copy(center);
      sun.position.set(-1,-1.5,3).multiplyScalar(size).add(center);
      Object.assign(sun.shadow.camera,{left:-size,right:size,top:size,bottom:-size,near:.01,far:size*8});
      sun.shadow.camera.updateProjectionMatrix();
      sun.shadow.normalBias=size*.001;
      last=frame;
      fit();
    },
    update(frame) {
      if(frame===last)return;
      last=frame;
      pose(group,frame);
      draw();
    },
  };
}

globalThis.launchLiveWorld = async (manifest, worlds, embedded, notices) => {
  const view=viewport();
  let live, selected=0, inventory, busy=false, lastSnapshot, previousStatus;
  const world=()=>manifest.worlds[selected];
  function paint() {
    if(!live)return;
    const snap=live.snapshot();
    view.update(live.frame());
    if(lastSnapshot===snap.feedback)return;
    lastSnapshot=snap.feedback;
    const request=snap.requests.find(r=>r.request_id===world().goal.request.request_id);
    const end=request?.status;
    const fault=snap.error && !(end==='timed_out' && snap.feedback_valid && snap.status==='waiting_for_action');
    const running=snap.status==='running'&&!fault;
    const {target,units,transfer}=world();
    const axis=target.axis;
    text('tick',snap.tick);
    text('time',snap.feedback.time_s.toFixed(3)+' s');
    text('axis',axis);
    text('position',snap.feedback.positions[axis].toFixed(2)+(units[axis]==='degree'?'°':' '+units[axis]));
    text('status',fault?'Fault':!running?'Stopped':snap.frozen?'Paused':'Running');
    text('resume',!running?'Finished':snap.frozen?'Resume':'Pause');
    el('resume').disabled=busy||!running;
    el('step').disabled=busy||!running||!snap.frozen;
    el('save').disabled=busy||!!fault;
    el('reset').disabled=el('trial').disabled=el('load').disabled=busy;
    text('metric',transfer?'DISPATCHES':'MOVE');
    text('outcome',transfer?inventory.history.events.filter(e=>e.action.kind==='dispatch').length:end);
    el('resolve').hidden=!transfer||running||!!inventory?.transfer.decision;
    el('resolve').disabled=busy||!!fault;
    if(fault)text('notice',snap.error);
    else if(previousStatus!==snap.status&&!busy&&!running&&!inventory?.transfer.decision)
      text('notice',end==='completed'?(transfer?'Motion complete. Confirm the transfer against measured contact.':'Goal reached.'):'Motion ended · '+end);
    previousStatus=snap.status;
  }
  function refresh(){lastSnapshot=null;paint();}
  async function install(index,bytes) {
    const next = await openWorkerRuntime(bytes,'machine-package.json',null,embedded);
    try {
      const meta=manifest.worlds[index];
      const receipt=next.snapshot().requests.find(r=>r.request_id===meta.goal.request.request_id);
      if(receipt?.target?.instance_id!==meta.target.instance_id || receipt.action_id!==meta.goal.request.action_id ||
        next.model.configuration_sha256!==meta.target.configuration_sha256 || next.engineVersion!==meta.engine)
        throw Error('Configuration mismatch. Reopen a save from this trial.');
      const stock=meta.transfer?JSON.parse(await next.liveInventory('"inspect"')).state:null;
      if(meta.transfer&&!stock)throw Error('Inventory is unavailable.');
      const model=build(next.model);
      view.install(model,next.frame());
      live?.dispose();
      live=next;
      previousStatus=null;
      selected=index;
      inventory=stock;
      el('trial').value=String(index);
      const name=meta.target.scene_id.replaceAll('-',' ').replace(/\b\w/g,s=>s.toUpperCase());
      document.title=name+' · FormaRust';
      text('title',name);
      text('identity',meta.target.instance_id+'  /  REV '+meta.target.scene_revision+'  /  MuJoCo '+next.engineVersion);
      text('notice',next.snapshot().status==='running'?'Paused at tick '+next.snapshot().tick+'. Resume or step to continue.':'Reopened · '+receipt.status);
    } catch(e) {next.dispose();throw e;}
  }
  async function action(fn) {
    if(busy)return;
    busy=true;refresh();
    text('notice','');
    try {await fn();}
    catch(error){el('trial').value=String(selected);text('notice',String(error));}
    finally{busy=false;refresh();}
  }
  el('trial').hidden=worlds.length===1;
  el('trial').onchange=()=>action(async()=>{
    const i=Number(el('trial').value);
    await live.checkpoint('freeze');
    await install(i,worlds[i]);
  });
  el('reset').onclick=()=>action(async()=>{
    await live.checkpoint('freeze');
    await install(selected,worlds[selected]);
  });
  el('step').onclick=()=>action(()=>live.checkpoint('step'));
  el('resume').onclick=()=>action(()=>live.checkpoint(live.snapshot().frozen?'resume':'freeze'));
  el('save').onclick=()=>action(async()=>{
    const a=document.createElement('a');
    a.href=url(await live.checkpoint('save'));
    a.download='workcell-'+live.snapshot().tick+'.forma.zip';
    a.click();
    setTimeout(()=>URL.revokeObjectURL(a.href),30000);
  });
  el('load').onchange=()=>action(async()=>{
    const file=el('load').files[0];
    el('load').value='';
    if(!file)return;
    if(file.size>256*1024*1024)throw Error('File exceeds the checkpoint size limit.');
    await live.checkpoint('freeze');
    await install(selected,new Uint8Array(await file.arrayBuffer()));
  });
  el('resolve').onclick=()=>action(async()=>{
    await live.checkpoint('freeze');
    const t=world().transfer;
    const reply=JSON.parse(await live.liveInventory(JSON.stringify({reconcile:{
      operation:'html-confirm',owner:t.owner,transfer:t.id,expected_revision:inventory.revision,tick:live.snapshot().tick,
    }})));
    if(reply.ok)inventory=reply.state;
    text('notice',reply.ok?'Transfer reconciled · '+inventory.transfer.status:
      reply.error.code+' · No inventory change.');
  });
  el('fit').onclick=()=>view.fit();
  el('focus').onclick=()=>view.fit(world().target.body);
  el('full').onclick=()=>document.fullscreenElement?document.exitFullscreen():document.documentElement.requestFullscreen();
  el('info').onclick=async()=>{
    const s=live.snapshot();
    if(world().transfer&&s.frozen&&!busy)inventory=JSON.parse(await live.liveInventory('"inspect"')).state;
    text('data',JSON.stringify({tick:s.tick,requests:s.requests,receipts:s.receipts,inventory,source:world(),runtime:manifest.runtime},null,2));
    el('details').showModal();
  };
  el('close').onclick=()=>el('details').close();
  el('license').onclick=()=>text('data',notices);
  await install(0,worlds[0]);
  function render(){paint();requestAnimationFrame(render);}
  render();
};
