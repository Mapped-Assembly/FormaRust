// Standalone live viewer. All poses, measurements and decisions come from the live worker.
import { softwareSurface } from './workbench/software.js';
import * as THREE from 'three';
import { OrbitControls } from 'three/addons/controls/OrbitControls.js';
import { openWorkerRuntime } from '../browser/index.js';
import { chartFrame, chartModel, measurementReadout } from './measurements.js';
import { ReplayClock } from './replay-clock.js';
import { inspector } from './offline-inspector.js';

const el = id => document.getElementById(id);
const text = (id, value) => { el(id).textContent = value; };
const url = bytes => URL.createObjectURL(new Blob([bytes], {type:'application/zip'}));

function geometry(g, meshes) {
  if (g.type === 7) {
    // physicsScene already supplies millimetres in the compiled mesh frame.
    // Keep the index for software drawing, picking and instanced rendering.
    const data = meshes?.[g.mesh_id];
    if (!data?.positions.length || !data.indices.length || data.positions.length%3 ||
        data.indices.length%3 || !data.positions.every(Number.isFinite) ||
        data.indices.some(i=>!Number.isInteger(i) || i<0 || i>=data.positions.length/3))
      throw Error('Invalid compiled triangle mesh for '+g.id+'. Re-export the original workcell.');
    const shape = new THREE.BufferGeometry();
    shape.setAttribute('position',new THREE.Float32BufferAttribute(data.positions,3));
    shape.setIndex(data.indices);
    shape.computeVertexNormals();
    return shape;
  }
  const [x,y,z] = g.size_mm;
  if (g.type === 0) return new THREE.PlaneGeometry(2*x,2*y);
  if (g.type === 6) return new THREE.BoxGeometry(2*x,2*y,2*z);
  if (g.type === 5) return new THREE.CylinderGeometry(x,x,2*y,48).rotateX(Math.PI/2);
  if (g.type === 2) return new THREE.SphereGeometry(x,32,16);
  throw Error('Unsupported geom '+g.id+' (type '+g.type+'). Use a box, cylinder, sphere or mesh.');
}

function build(model) {
  const group = new THREE.Group();
  const shapes = new Map();
  group.byId = new Map();
  group.chart = model.format==='forma.measurements';
  group.batches = new THREE.Group();
  for (const body of model.bodies) {
    if (group.byId.has(body.index)) throw Error('Duplicate body '+body.index);
    const node = new THREE.Group();
    node.name = body.name;
    node.userData.index = body.index;
    group.byId.set(body.index,node);
    group.add(node);
  }
  for (const geom of model.geoms) {
    const parent = group.byId.get(geom.body);
    if (!geom.color[3]) continue;
    if (!parent) throw Error('Missing pose body for visible geom '+geom.id);
    const color = new THREE.Color(...geom.color.slice(0,3)).convertSRGBToLinear();
    const key = geom.type===7 ? 'mesh:'+geom.mesh_id : JSON.stringify([geom.type, ...geom.size_mm]);
    if (!shapes.has(key)) shapes.set(key,{shape:geometry(geom,model.meshes), meshes:[]});
    const {shape, meshes} = shapes.get(key);
    const mesh = new THREE.Mesh(shape,new THREE.MeshStandardMaterial({color,roughness:.72}));
    meshes.push(mesh);
    mesh.position.fromArray(geom.position_mm);
    const [w,x,y,z] = geom.quaternion;
    mesh.quaternion.set(x,y,z,w);
    mesh.castShadow = mesh.receiveShadow = true;
    parent.add(mesh);
  }
  // Keep named meshes for raycasting, inspection and exact per-body bounds.
  // Only the instanced copies of repeated shapes enter the render passes.
  for (const {shape, meshes} of shapes.values()) {
    if (meshes.length < 2) continue;
    const batch = new THREE.InstancedMesh(shape,new THREE.MeshStandardMaterial({roughness:.72}),meshes.length);
    batch.castShadow = batch.receiveShadow = true;
    batch.instanceMatrix.setUsage(THREE.DynamicDrawUsage);
    // A culled batch may go many frames without a GPU upload.
    batch.pendingSlots = new Set();
    batch.instanceMatrix.onUpload(() => {
      batch.instanceMatrix.clearUpdateRanges();
      batch.pendingSlots.clear();
    });
    group.batches.add(batch);
    meshes.forEach((mesh,slot) => {
      mesh.visible = false;
      mesh.updateMatrix();
      mesh.matrixAutoUpdate = false;
      mesh.batch = batch;
      mesh.slot = slot;
    });
  }
  syncColors(group);
  return group;
}

function syncColors(group) {
  for (const body of group.children)
    for (const mesh of body.children)
      if (mesh.batch) mesh.batch.setColorAt(mesh.slot, mesh.material.color);
  for (const batch of group.batches.children) batch.instanceColor.needsUpdate = true;
}

function pose(group,frame) {
  if(group.chart)frame=chartFrame(frame);
  // Validate the complete frame before changing the displayed pose.
  const seen = new Set();
  const nodes = frame.bodies.map(({index}) => {
    const node = group.byId.get(index);
    if (!node || seen.has(index)) throw Error('Unknown or repeated pose body '+index);
    seen.add(index);
    return node;
  });
  if (seen.size !== group.byId.size) throw Error('Incomplete body poses');
  const matrix = new THREE.Matrix4();
  let changed = false;
  for (const [i,b] of frame.bodies.entries()) {
    const body = nodes[i];
    const [a,c,d,e,f,g,h,j,k] = b.rotation;
    matrix.set(a,c,d,0,e,f,g,0,h,j,k,0,0,0,0,1);
    matrix.setPosition(...b.position_mm);
    const height = b.scaleZ ?? 1;
    body.userData.measurement = b.measurement;
    if (body.previous?.equals(matrix) && body.scale.z === height) continue;
    changed = true;
    body.previous ??= new THREE.Matrix4();
    body.previous.copy(matrix);
    body.quaternion.setFromRotationMatrix(matrix);
    body.position.fromArray(b.position_mm);
    body.scale.z = height;
    body.updateMatrix();
    for (const mesh of body.children) {
      const {batch,slot} = mesh;
      if (!batch) continue;
      batch.setMatrixAt(slot,matrix.multiplyMatrices(body.matrix,mesh.matrix));
      if (!batch.pendingSlots.has(slot)) {
        batch.pendingSlots.add(slot);
        batch.instanceMatrix.addUpdateRange(slot*16,16);
      }
      batch.instanceMatrix.needsUpdate = true;
      batch.boundingSphere = null;
    }
  }
  return changed;
}

// The named meshes also drive inspection. Draw each once, including hidden
// instance sources, without touching batch visibility or simulation poses.
function softwareDraw(cpu, group, camera) {
  camera.updateMatrixWorld();
  group.updateMatrixWorld();
  const vp = new THREE.Matrix4().multiplyMatrices(camera.projectionMatrix,camera.matrixWorldInverse);
  const matrix = new THREE.Matrix4(), normal = new THREE.Vector3();
  const light = new THREE.Vector3(-1,-1.5,3).normalize();
  for (const body of group.children) for (const mesh of body.children) {
    matrix.multiplyMatrices(vp,mesh.matrixWorld);
    const {index, attributes:{position}} = mesh.geometry;
    const points = Array.from({length:position.count}, (_,i) =>
      new THREE.Vector4(position.getX(i),position.getY(i),position.getZ(i),1).applyMatrix4(matrix).toArray());
    const color = mesh.material.color.clone().convertLinearToSRGB();
    const triangle = new THREE.Triangle();
    for (let i=0; i<index.count; i+=3) {
      const a=index.getX(i), b=index.getX(i+1), c=index.getX(i+2);
      triangle.setFromAttributeAndIndices(position,a,b,c).getNormal(normal).transformDirection(mesh.matrixWorld);
      const shade = .62 + .45*Math.max(0,normal.dot(light));
      cpu.triangle(points[a],points[b],points[c],[color.r*shade,color.g*shade,color.b*shade]);
    }
  }
  cpu.flush();
}

function viewport() {
  const canvas=el('scene');
  const gl=canvas.getContext('webgl2',{antialias:true});
  const renderer=gl && new THREE.WebGLRenderer({canvas,context:gl,antialias:true});
  const ratio=Math.min(devicePixelRatio,2);
  if (renderer) {
    renderer.setPixelRatio(ratio);
    renderer.shadowMap.enabled=true;
    renderer.shadowMap.type=THREE.PCFSoftShadowMap;
  }
  let cpu = gl ? null : softwareSurface(canvas,false,'#dce3e6');
  canvas.dataset.renderer=gl?'webgl2':'software';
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
  let disposed=false;
  function draw() {
    if (disposed || !group) return;
    if (cpu) softwareDraw(cpu,group,camera);
    else renderer.render(scene,camera);
  }
  function fallback(event) {
    event.preventDefault();
    cpu ??= softwareSurface(canvas,true,'#dce3e6');
    canvas.dataset.renderer='software';
    draw();
  }
  // Three.js registers its own restore handler first and recreates GL state.
  function restored() {
    cpu?.dispose();
    cpu=null;
    canvas.dataset.renderer='webgl2';
    renderer.setSize(canvas.clientWidth,canvas.clientHeight,false);
    draw();
  }
  if (renderer) {
    canvas.addEventListener('webglcontextlost',fallback);
    canvas.addEventListener('webglcontextrestored',restored);
  }
  orbit.addEventListener('change',draw);
  function fit(body) {
    if(!group)return;
    const node=typeof body==='string'?group.getObjectByName(body):body;
    const bounds=new THREE.Box3().setFromObject(node||group);
    const size=bounds.getSize(new THREE.Vector3()).length()||1;
    const center=bounds.getCenter(new THREE.Vector3());
    orbit.target.copy(center);
    // Reserve room for the title and lower touch controls in narrow viewports.
    const {clientWidth:w,clientHeight:h}=canvas;
    const compact=w<700 && h>0;
    const distance=compact?1.95/Math.min(1,camera.aspect,Math.max(.8,h/420)):1.58/Math.min(1,camera.aspect);
    if(compact)camera.setViewOffset(w,h,0,18,w,h);
    else camera.clearViewOffset();
    if(group.chart)camera.position.set(.09,-1.1,.18);
    else camera.position.set(.53,-1.1,.85);
    camera.position.normalize().multiplyScalar(size*distance).add(center);
    camera.near=size/1000;
    camera.far=size*100;
    camera.updateProjectionMatrix();
    orbit.update();
    draw();
  }
  const resize=()=>{
    const {clientWidth:w,clientHeight:h}=canvas;
    if(!w||!h)return;
    if (cpu) {
      canvas.width=Math.floor(w*ratio);
      canvas.height=Math.floor(h*ratio);
    } else renderer.setSize(w,h,false);
    camera.aspect=w/h;
    camera.updateProjectionMatrix();
    fit();
  };
  const observer=new ResizeObserver(resize);
  observer.observe(canvas);
  resize();
  const panel=inspector(canvas,camera,()=>{
    if (group) syncColors(group);
    draw();
  },fit);
  function release() {
    if(group) {
      scene.remove(group,group.batches);
      for (const batch of group.batches.children) {
        batch.dispose();
        batch.material.dispose();
      }
      const shapes = new Set();
      group.traverse(node=>{
        if (node.geometry) shapes.add(node.geometry);
        node.material?.dispose();
      });
      for (const shape of shapes) shape.dispose();
    }
    group=last=null;
  }
  return {
    fit, panel,
    dispose() {
      if (disposed) return;
      disposed=true;
      observer.disconnect();
      canvas.removeEventListener('webglcontextlost',fallback);
      canvas.removeEventListener('webglcontextrestored',restored);
      orbit.removeEventListener('change',draw);
      orbit.dispose();
      panel.dispose();
      release();
      cpu?.dispose();
      cpu=null;
      sun.shadow.dispose();
      renderer?.dispose();
      renderer?.forceContextLoss();
    },
    install(next, frame, target) {
      pose(next,frame);
      release();
      group=next;
      scene.add(group,group.batches);
      panel.install(group,target);
      syncColors(group);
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
      if (pose(group,frame)) draw();
      last=frame;
    },
  };
}

globalThis.launchLiveWorld = async (manifest, worlds, embedded, notices) => {
  const view=viewport();
  let closed=false, animation;
  function dispose() {
    if (closed) return;
    closed=true;
    window.removeEventListener('pagehide',hide);
    cancelAnimationFrame(animation);
    live?.dispose();
    view.dispose();
  }
  function hide(event) {
    if (!event.persisted) dispose();
  }
  window.addEventListener('pagehide',hide);
  let live, selected=0, inventory, busy=false, lastSnapshot, previousStatus;
  const world=()=>manifest.worlds[selected];
  // A run records immutable samples from the single stepped owner. Playback
  // never sends a message to that owner, including on handoff boundaries.
  let samples=[], runs=[], replay=false, playing=false, cancelled=false, agent=false;
  let shown=-1, clock, initial=0;
  let lastSeries;
  const series=document.createElement('div');
  series.id='series';
  el('transport').after(series);
  function updateSeries(rows){
    const key=JSON.stringify(rows);
    if(lastSeries===key)return;
    lastSeries=key;
    series.replaceChildren(...(rows??[]).map(([label,value,status])=>{
      const cell=document.createElement('div'), amount=document.createElement('b');
      amount.textContent=value+(status?' · '+status:'');
      cell.append(label,amount);
      return cell;
    }));
  }
  const dispatches=stock=>stock?.history.events.filter(e=>e.action.kind==='dispatch').length||0;
  const count=()=>runs.filter(r=>r.dispatched).length;
  function describe(meta,state,run,recorded){
    const {target,goal,transfer,timestep_s:dt}=meta;
    const contacts=state.contacts??state.feedback.observations;
    const events=[(recorded?'Read-only replay':'Live simulation')+' · Tick '+state.tick];
    if(run){
      // During replay, only disclose events through the displayed sample.
      for(const step of run.steps){
        if(recorded && step.time>state.time)continue;
        const action=step.stage==='reconcile'?(step.dispatched?'Dispatched':'Withheld'):
          step.stage==='motion'?step.status:step.source;
        events.push(step.time.toFixed(3)+' s · '+run.label+' · '+action);
      }
    }else{
      for(const entry of state.requests)events.push(entry.action_id+' · '+entry.status);
      if(transfer)events.push(transfer.lot+' · '+inventory.transfer.status);
      for(const load of state.inventory?.batch?.loads??[]){
        events.push(load.lot+' · '+load.status+' · '+load.support_n.toFixed(2)+' N');
      }
    }
    for(const [key,n] of Object.entries(contacts||{})){
      if(!key.startsWith('body_contact:') || !(n>0))continue;
      const pair=JSON.parse(key.slice('body_contact:'.length));
      events.push(pair.join(' ↔ ')+' · '+n.toFixed(3)+' N');
    }
    const lineage=state.lineage??meta.lineage??[];
    const runId=lineage.at(-1)?.run_id??target.run_id;
    const reading=measurementReadout(state,meta);
    if(reading)events.push(...reading.events);
    const assumptions=reading?.assumptions??['MuJoCo '+meta.engine+' · '+dt*1000+' ms steps',
      state.inventory?.batch ? 'Stage '+(state.inventory.batch.stage+1)+' · '+state.inventory.batch.status :
      target.axis+' goal '+goal.request.parameters.position+' '+(meta.units[target.axis]==='degree'?'°':meta.units[target.axis])];
    if(transfer)assumptions.push('Destination ±'+transfer.tolerance_mm+' mm · minimum support '+transfer.minimum_support_n+' N');
    if(manifest.sequence)assumptions.push('Scripted staging between independent physical transfers.');
    return {
      events:events.join('\n'),
      assumptions:assumptions.join('\n'),
      lineage:[target.scene_id+' · rev '+target.scene_revision,
        ...lineage.map(edge=>edge.parent_run_id+' → fork at tick '+edge.fork_tick),
        runId?'Run '+runId:'Machine '+target.machine_id,'Export input '+meta.source_sha256].join('\n'),
    };
  }
  function clearLog(){
    samples=[];runs=[];shown=-1;clock=null;
    el('handoff').replaceChildren();
    text('progress',manifest.sequence?(worlds.length-1)+' transfers · scripted staging':'Local policy · no model');
  }
  function record(run,base){
    const s=live.snapshot(), frame=live.frame();
    const contacts=Object.fromEntries(Object.entries(s.feedback.observations||{})
      .filter(([key,value])=>key.startsWith('body_contact:')&&value>0));
    samples.push({frame,contacts,axis:s.feedback.positions[world().target.axis],
      tick:s.tick,time:base+s.tick*world().timestep_s,run});
  }
  function seek(index){
    if(!replay)return;
    const sample=samples[index], run=runs[sample.run];
    const meta=manifest.worlds[run.index];
    if(shown!==sample.run){
      view.install(build(run.model),sample.frame,meta.target.body);
      shown=sample.run;
    }else view.update(sample.frame);
    view.panel.update(()=>describe(meta,sample,run,true));
    el('handoff').value=String(run.start);
    el('seek').value=String(index);
    text('status','Replay');
    text('clock','Recorded time');
    el('clock').dataset.overload='false';
    text('tick',sample.tick);
    text('time',sample.time.toFixed(3)+' s');
    text('position',sample.axis.toFixed(2)+' '+meta.units[meta.target.axis]);
    text('outcome',meta.transfer?runs.filter(r=>r.dispatched&&r.end<=index).length:
      index===run.end?run.status:'recorded');
    text('progress',run.label+' · '+(sample.run+1)+' / '+runs.length);
    text('notice','Read-only · '+(Object.keys(sample.contacts).length?'Measured contact':'Recorded motion'));
  }
  function pauseReplay(){
    if(playing)clock.rate(performance.now(),0);
    playing=false;text('play','Play');
  }
  el('play').onclick=()=>{
    if(playing)return pauseReplay();
    if(+el('seek').value===samples.length-1){clock.seek(0);seek(0);}
    clock.rate(performance.now(),Number(el('rate').value));
    playing=true;text('play','Pause');
  };
  el('rate').onchange=e=>{if(playing)clock.rate(performance.now(),Number(e.target.value));};
  function playback(){
    if(!playing)return;
    const index=clock.index(performance.now());
    if(index!==+el('seek').value)seek(index);
    if(index===samples.length-1)pauseReplay();
  }
  el('seek').oninput=el('handoff').onchange=e=>{
    pauseReplay();clock.seek(+e.target.value);seek(+e.target.value);
  };
  el('replay').onclick=()=>{
    if(busy||!samples.length)return;
    replay=!replay;
    for(const id of ['play','seek','handoff','rate'])el(id).hidden=!replay;
    document.querySelector('footer').hidden=replay;
    el('agent').hidden=replay;
    el('trial').disabled=replay;
    text('replay',replay?'Exit replay':'Replay');
    pauseReplay();
    if(replay){
      clock=new ReplayClock(samples.map(s=>s.time));
      el('seek').max=String(samples.length-1);
      shown=-1;seek(0);
    }else{
      view.install(build(live.model),live.frame(),world().target.body);
      text('notice','Live result · '+runs.at(-1).status);
      text('progress',count()+' dispatches · '+runs.length+' trials');
      refresh();
    }
  };
  el('cancel').onclick=()=>{cancelled=true;el('cancel').disabled=true;};
  el('agent').onclick=()=>action(async()=>{
    clearLog();
    agent=true;cancelled=false;
    el('cancel').hidden=false;el('cancel').disabled=false;
    try{
      const order=manifest.sequence&&initial===0?[0,...worlds.slice(2).map((_,i)=>i+2)]:[initial];
      let base=0;
      for(const index of order){
        if(cancelled)break;
        if (closed) throw Error('Viewer closed');
      const meta=manifest.worlds[index];
        const policy={instance:meta.target.instance_id,position:meta.goal.request.parameters.position};
        await install(index,worlds[index],policy);
        const label=meta.transfer?.lot||policy.instance;
        const run={label,index,model:live.model,start:samples.length,
          steps:[{stage:'load',source:manifest.sequence?'scripted staging':'initial state',time:base}]};
        const n=runs.push(run)-1;
        el('handoff').add(new Option(label,String(run.start)));
        text('progress',(n+1)+' / '+order.length+' · '+label);
        text('notice','Local agent · '+policy.instance+' · measured motion');
        record(n,base);
        // The initial goal is already acknowledged. Only step while it is
        // running. A timeout, cancellation or missing receipt ends the visit.
        let stall=0;
        while(!cancelled&&live.snapshot().status==='running'){
          if(samples.length>=20000){cancelled=true;break;}
          await live.checkpoint('sample');
          record(n,base);
          const current=samples.at(-1), prior=samples.at(-2);
          // Stop a loaded slide after half a simulated second with measured
          // driver contact, negligible travel and a significant goal error.
          const driven=Object.keys(current.contacts).some(k=>JSON.parse(k.slice('body_contact:'.length)).includes(meta.target.body));
          const stalled=meta.transfer && driven && Math.abs(current.axis-prior.axis)<.02 &&
              Math.abs(current.axis-policy.position)>5;
          stall=stalled?stall+(current.tick-prior.tick)*meta.timestep_s:0;
          if(stall>=.5){
            run.obstruction={duration_s:stall,axis:current.axis,contacts:current.contacts};
            break;
          }
        }
        const s=live.snapshot();
        const receipt=s.requests[0];
        run.end=samples.length-1;
        run.tick=s.tick;
        run.status=cancelled?'cancelled':run.obstruction?'obstructed':receipt.status;
        base=samples.at(-1).time;
        const stopped=await live.checkpoint('stopPolicy');
        run.stop=stopped.status;
        run.steps.push({stage:'motion',source:'simulated',time:base,status:run.status});
        if(cancelled){
          text('notice','Agent cancelled · no new dispatch');
          break;
        }
        if(meta.transfer){
          const reply=await reconcile();
          run.inventory=inventory;
          run.dispatched=reply.ok&&dispatches(inventory)===1;
          run.error=reply.error?.code;
          run.steps.push({stage:'reconcile',source:'inventory',time:base,dispatched:run.dispatched});
          if(!run.dispatched){
            if(run.obstruction)text('notice','Obstruction · agent stopped · '+run.error+' · no dispatch');
            break;
          }
        }
        if(receipt.status!=='completed')break;
        text('notice','Agent finished · '+base.toFixed(3)+' simulated seconds');
      }
      text('progress',count()+' dispatches · '+runs.length+' trials');
    }finally{
      agent=false;
      el('cancel').hidden=true;
    }
  });
  clearLog();
  function paint() {
    if(!live||replay)return;
    const snap=live.snapshot();
    view.update(live.frame());
    if(lastSnapshot===snap.feedback)return;
    lastSnapshot=snap.feedback;
    const batch=snap.inventory?.batch;
    const reading=measurementReadout(snap,world());
    const automatic=batch||snap.inventory?.process||snap.inventory?.assembly||snap.inventory?.assay||snap.inventory?.routing||snap.inventory?.production;
    const request=automatic?snap.requests.at(-1):reading?null:runs.length?snap.requests[0]:
      snap.requests.find(r=>r.request_id===world().goal.request.request_id);
    const end=request?.status;
    const fault=snap.error && !(end==='timed_out' && snap.feedback_valid && snap.status==='waiting_for_action');
    const running=snap.status==='running'&&!fault;
    const {target,units,transfer}=world();
    const meta=world(), run=runs.at(-1);
    view.panel.update(()=>describe(meta,snap,run?.index===selected?run:null,false));
    const axis=target.axis;
    text('tick',!agent&&runs.length?runs.at(-1).tick:snap.tick);
    text('time',reading?.time??(runs.length?samples.at(-1)?.time??0:snap.feedback.time_s).toFixed(3)+' s');
    text('axis',reading?.axis??axis);
    text('position',reading?.value??snap.feedback.positions[axis].toFixed(2)+(units[axis]==='degree'?'°':' '+units[axis]));
    text('status',agent?'Agent':fault?'Fault':!running?'Stopped':snap.frozen?'Paused':'Running');
    const {owner,overruns,limitedMs}=snap.clock;
    const pacing=owner==='agent'?'Agent steps':!running?'Stopped':snap.frozen?'Paused':reading?.pacing??'Real time';
    text('clock',overruns ? pacing+' · Overload · '+Math.round(limitedMs)+' ms skipped' : pacing);
    el('clock').dataset.overload=String(overruns>0);
    text('resume',!running?'Finished':snap.frozen?'Resume':'Pause');
    el('resume').disabled=busy||!running;
    el('step').disabled=busy||!running||!snap.frozen;
    el('save').disabled=busy||!!fault;
    el('reset').disabled=el('trial').disabled=el('load').disabled=busy;
    el('agent').disabled=busy||!snap.frozen||snap.tick!==0||world().tick!==0||
      world().agent_eligible===false||!!snap.lineage?.length||!!runs.length;
    el('replay').disabled=busy||!samples.length;
    el('info').disabled=busy;
    if(runs.length){
      for(const id of ['save','load','step','resume','resolve'])el(id).disabled=true;
    }
    text('metric',reading?'VERDICT':batch||transfer?'DISPATCHES':'MOVE');
    text('outcome',reading?reading.outcome:batch?dispatches(snap.inventory):transfer?(runs.length?count():dispatches(inventory)):end);
    el('resolve').hidden=!!runs.length||!transfer||running||!!inventory?.transfer.decision;
    el('resolve').disabled=busy||!!fault;
    if(fault)text('notice',snap.error);
    else if(reading){
      text('progress',reading.progress);
      updateSeries(reading.series);
      if(!busy&&(!snap.frozen||!running||!el('notice').textContent))text('notice',reading.notice);
    }
    else if(batch&&!running){
      const held=Object.keys(snap.inventory.reservations).length;
      text('notice','Batch '+batch.status+' · '+held+' reserved · '+dispatches(snap.inventory)+' dispatched');
    }
    else if(!runs.length&&previousStatus!==snap.status&&!busy&&!running&&!inventory?.transfer.decision)
      text('notice',end==='completed'?(transfer?'Motion complete. Confirm the transfer against measured contact.':'Goal reached.'):'Motion ended · '+end);
    previousStatus=snap.status;
  }
  function refresh(){lastSnapshot=null;paint();}
  async function install(index,bytes,policy) {
    const next = await openWorkerRuntime(bytes,'machine-package.json',null,{...embedded,policy});
    try {
      if (closed) throw Error('Viewer closed');
      const meta=manifest.worlds[index];
      const state=next.snapshot();
      const reading=measurementReadout(state,meta);
      const identity=next.cartesian??state.target;
      const receipt=!meta.goal?null:policy?state.requests[0]:state.requests.find(r=>r.request_id===meta.goal.request.request_id);
      const matched=meta.goal?
        receipt?.target?.instance_id===meta.target.instance_id && receipt?.action_id===meta.goal.request.action_id:
        reading && identity?.scene_id===meta.target.scene_id && identity.scene_revision===meta.target.scene_revision &&
          identity.world_sha256===meta.target.world_sha256;
      if(!matched ||
        next.model.configuration_sha256!==meta.target.configuration_sha256 || next.engineVersion!==meta.engine)
        throw Error('Configuration mismatch. Reopen a save from this trial.');
      const stock=meta.transfer?JSON.parse(await next.liveInventory('"inspect"')).state:null;
      if(meta.transfer&&!stock)throw Error('Inventory is unavailable.');
      const model=build(next.model.format==='forma.measurements'?chartModel(next.frame()):next.model);
      view.install(model,next.frame(),reading?.focus??meta.target.body);
      updateSeries(reading?.series);
      live?.dispose();
      live=next;
      previousStatus=null;
      selected=index;
      inventory=stock;
      if(!policy){initial=index;clearLog();el('trial').value=String(index);}
      const name=reading?.title??meta.target.scene_id.replaceAll('-',' ').replace(/\b\w/g,s=>s.toUpperCase());
      document.title=name+' · FormaRust';
      text('title',name);
      const engine=reading?.engine??'MuJoCo '+next.engineVersion;
      text('identity',(meta.target.instance_id??meta.target.machine_id)+'  /  REV '+meta.target.scene_revision+'  /  '+engine);
      el('agent').hidden=el('replay').hidden=!meta.goal||!!reading;
      text('focus',reading?.focus?'Focus result':'Focus machine');
      const scene=el('scene');
      scene.setAttribute('aria-label',reading?.description??
        'Live physics viewport. Drag to orbit, pinch to zoom or tap a body to inspect it.');
      text('notice',manifest.sequence&&!policy&&index===0&&next.snapshot().tick===0?
        'Run agent for the full visit. Resume moves one load.':
        next.snapshot().status==='running'?'Paused at tick '+next.snapshot().tick+'. Resume or step to continue.':'Reopened · '+(receipt?.status??state.status));
    } catch(e) {next.dispose();throw e;}
  }
  async function action(fn) {
    if(busy)return;
    busy=true;refresh();
    text('notice','');
    try {await fn();}
    catch(error){el('trial').value=String(initial);text('notice',String(error));}
    finally{busy=false;refresh();}
  }
  el('trial').hidden=worlds.length===1;
  if(worlds.length===2 && manifest.worlds.every(w=>w.target.scenario)){
    manifest.worlds.forEach((w,i)=>{el('trial').options[i].textContent=w.target.scenario;});
  }
  el('trial').onchange=()=>action(async()=>{
    const i=Number(el('trial').value);
    await live.checkpoint('freeze');
    await install(i,worlds[i]);
  });
  el('reset').onclick=()=>action(async()=>{
    await live.checkpoint('freeze');
    await install(initial,worlds[initial]);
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
  async function reconcile(){
    const t=world().transfer;
    const reply=JSON.parse(await live.liveInventory(JSON.stringify({reconcile:{
      operation:'html-confirm',owner:t.owner,transfer:t.id,expected_revision:inventory.revision,tick:live.snapshot().tick,
    }})));
    inventory=reply.ok?reply.state:JSON.parse(await live.liveInventory('"inspect"')).state;
    text('notice',reply.ok?'Transfer reconciled · '+inventory.transfer.status:
      reply.error.code+' · No inventory change.');
    return reply;
  }
  el('resolve').onclick=()=>action(async()=>{
    await live.checkpoint('freeze');
    await reconcile();
  });
  el('fit').onclick=()=>view.fit();
  el('focus').onclick=()=>{
    const meta=manifest.worlds[replay?runs[shown].index:selected];
    view.fit(measurementReadout(live.snapshot(),meta)?.focus??meta.target.body);
  };
  el('info').onclick=async()=>{
    if(replay){
      const sample=samples[+el('seek').value];
      const {model,...run}=runs[sample.run];
      text('data',JSON.stringify({mode:'recorded',sample,terminal:run,source:manifest.worlds[run.index],
        capabilities:manifest.capabilities},null,2));
      el('details').showModal();
      return;
    }
    const s=live.snapshot();
    if(world().transfer&&s.frozen&&!busy)inventory=JSON.parse(await live.liveInventory('"inspect"')).state;
    text('data',JSON.stringify({trials:runs.map(({model,...r})=>r),
      staging:manifest.sequence?'Scripted between independent solves':null,tick:s.tick,clock:s.clock,
      program:s.program,study:s.study,result:s.result,requests:s.requests,receipts:s.receipts,inventory:s.inventory??inventory,source:world(),runtime:manifest.runtime,
      capabilities:manifest.capabilities},null,2));
    el('details').showModal();
  };
  el('close').onclick=()=>el('details').close();
  el('license').onclick=()=>text('data',notices);
  try {
    await install(0,worlds[0]);
  } catch (error) {
    dispose();
    throw error;
  }
  function render(){if(replay)playback();else paint();animation=requestAnimationFrame(render);}
  render();
};
