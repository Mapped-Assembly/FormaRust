// One live solver owner at a time. Recorded frames never enter the worker.
import {makeScene} from './delivery-scene.js';
import {ReplayClock} from './replay-clock.js';

const el=id=>document.getElementById(id);
const text=(id,value)=>{el(id).textContent=value;};
const read=bytes=>JSON.parse(new TextDecoder().decode(bytes));
const download=(name,bytes,type)=>{
  const link=document.createElement('a');
  link.href=URL.createObjectURL(new Blob([bytes],{type}));
  link.download=name;
  link.click();
  setTimeout(()=>URL.revokeObjectURL(link.href),10000);
};
function select(ids,active){
  for(const id of ids)el(id).setAttribute('aria-pressed',String(id===active));
}

function graph(points,first,last,target,tolerance){
  const canvas=el('plot'), ctx=canvas.getContext('2d');
  const w=canvas.clientWidth,h=canvas.clientHeight,scale=Math.min(devicePixelRatio,2);
  if(!w||!h)return;
  if(canvas.width!==Math.round(w*scale)||canvas.height!==Math.round(h*scale)){
    canvas.width=Math.round(w*scale);canvas.height=Math.round(h*scale);
  }
  ctx.setTransform(scale,0,0,scale,0,0);ctx.clearRect(0,0,w,h);
  const low=Math.min(target-3*tolerance,points[0].x_mm-15),high=target+tolerance+10;
  const x=t=>44+(w-51)*(t-first)/(last-first);
  const y=v=>6+(h-14)*(high-v)/(high-low);
  ctx.font='11px monospace';ctx.textBaseline='middle';ctx.fillStyle='#e1f5eb';
  ctx.fillRect(44,y(target+tolerance),w-51,y(target-tolerance)-y(target+tolerance));
  for(const v of [target,Math.round(points[0].x_mm)]){
    ctx.fillStyle='#536b77';ctx.fillText(String(v),0,y(v));
    ctx.strokeStyle=v===target?'#71aa9b':'#d9e1e5';ctx.setLineDash([4,4]);
    ctx.beginPath();ctx.moveTo(44,y(v));ctx.lineTo(w-7,y(v));ctx.stroke();
  }
  ctx.setLineDash([]);ctx.lineWidth=2;ctx.strokeStyle='#173e51';ctx.beginPath();
  for(const p of points)ctx.lineTo(x(p.tick),y(p.x_mm));
  ctx.stroke();ctx.lineWidth=1;ctx.beginPath();const p=points.at(-1);
  ctx.arc(x(p.tick),y(p.x_mm),4,0,Math.PI*2);ctx.fillStyle='#da6427';ctx.fill();
}

globalThis.launchDelivery=async (manifest,{unpack,kit,hash})=>{
  const {branches,parent_tick:first,timestep_s:dt,transfer,initial_inventory:inventory}=manifest;
  const target=transfer.destination_mm[0], tolerance=transfer.tolerance_mm;
  const app=el('app'), data=app.dataset;
  const view=makeScene(el('scene'));
  let source='live', branch='blocked', active=branches.blocked;
  let worker, generation=0, timer, raf, last, debt, pending, playing;
  let frames, position, points=[], checkpoint, current, replayClock, limitedMs=0;
  const seen={};
  const plot=()=>{if(points.length)graph(points,first,active.final_tick,target,tolerance);};
  new ResizeObserver(plot).observe(el('plot'));
  text('target','Target band  '+target+' ± '+tolerance+' mm');
  text('parent','Fork tick '+first);
  const referenceRows=[
    ['Final tick',r=>r.final_tick],['Carton X',r=>r.result.x_mm.toFixed(3)+' mm'],
    ['Peak gate force',r=>r.result.peak_gate_n.toFixed(3)+' N'],
    ['Stable samples',r=>r.result.stable_samples],['Reserved',r=>Number(r.result.reserved)],
    ['Dispatched',r=>r.result.credit],['Live verification',r=>seen[r.run_id]||'Not run'],
  ];
  function evidence(){
    el('compare').replaceChildren();
    for(const [title,get] of referenceRows){
      const tr=el('compare').insertRow();
      for(const value of [title,get(branches.blocked),get(branches.recovered)])tr.insertCell().textContent=value;
    }
    text('about','One carton, two forks of '+manifest.parent_run_id+' at tick '+first+
      '. Both native references use MuJoCo '+manifest.engine+'. Live verification checks the physical trace and the complete final checkpoint.');
    text('limits','Simulation only. The carton slides along a guide under gravity. Dispatch requires a push, release, at least '+
      transfer.minimum_support_n+' N of bed support and 10 settled samples inside the target. A blocked transfer keeps its reservation. Replay shows native measurements at '+(dt*manifest.recording_stride*1000).toFixed(0)+' ms intervals and the final tick.');
    text('proof',JSON.stringify({revision:manifest.runtime.revision,parent_sha256:manifest.parent_sha256,
      initial_inventory:inventory,branches,verification:seen,capabilities:manifest.capabilities},null,2));
    el('details').showModal();
  }
  function controls(){
    const ready=data.ready==='true',done=data.state==='complete',live=source==='live';
    el('play').disabled=!ready||done||(pending&&!playing);
    el('step').disabled=!ready||done||playing||pending;
    el('reset').disabled=data.state==='loading';
    el('download').hidden=!live;
    el('download').disabled=!live||!done||!checkpoint;
    el('seek').hidden=live;
    el('track').hidden=!live;
    text('step',live?'Step':'Frame');
    el('play').classList.toggle('running',playing);
    text('play',playing?'Pause':live?'Run':'Play');
    text('indicator',(live?'Live':'Read-only replay')+' · '+data.state+
      (live&&limitedMs?' · Overload · '+Math.round(limitedMs)+' ms skipped':''));
  }
  function paint(sample,frame){
    current=sample;
    const result=sample.result;
    if(source==='live')points.push(sample);
    view.draw(frame);
    data.tick=sample.tick;
    text('clock',(sample.tick*dt).toFixed(3)+' s');
    text('tickLabel','Tick '+sample.tick);
    el('fill').style.width=(100*(sample.tick-first)/(active.final_tick-first))+'%';
    for(const [id,key] of Object.entries({position:'x_mm',force:'gate_n',peakGate:'peak_gate_n',peakPush:'peak_push_n',support:'support_n'})){
      text(id,sample[key].toFixed(3));
    }
    text('stable',sample.stable_samples);
    text('reserved',Number(result?.reserved??(inventory.reservations[transfer.id]?.lot===transfer.lot)));
    text('credit',result?.credit??inventory.history.events.length);
    const recorded=source==='replay';
    view.panel.update(()=>({
      events:[
        (recorded?'Read-only replay':'Live simulation')+' · Tick '+sample.tick,
        sample.goal?'Command '+sample.goal+' of '+active.goals.length:'At fork',
        'Gate '+sample.gate_n.toFixed(3)+' N · Push '+sample.push_n.toFixed(3)+' N',
        'Bed support '+sample.support_n.toFixed(3)+' N',
        result?.code??sample.stable_samples+' settled samples',
      ].join('\n'),
      assumptions:[
        'MuJoCo '+manifest.engine+' · '+dt*1000+' ms steps',
        'Goal '+target+' ± '+tolerance+' mm · '+transfer.minimum_support_n+' N minimum support',
        recorded?'Native measurements every '+manifest.recording_stride+' ticks and at the final tick.':
          'Dispatch requires release and 10 settled samples.',
      ].join('\n'),
      lineage:[
        ...active.lineage.map(edge=>edge.parent_run_id+' → fork at tick '+edge.fork_tick),
        'Run '+active.run_id,
        (recorded?'Recording '+active.recording_sha256:'Export input '+active.source_sha256),
      ].join('\n'),
    }));
    const msg=!sample.goal?'Paused after the first obstruction.':sample.gate_n>0?'Gate contact · carton under load':
      sample.push_n>0?'Pusher in contact':sample.goal===1?(branch==='blocked'?'Holding gate down':'Lifting gate'):
      sample.goal===2?'Advancing pusher':'Withdrawing pusher';
    text('notice',result?(result.credit?'Delivered · carton settled on the bed':'Blocked · carton returned outside the target'):msg);
    text('receipt',(recorded?'Recorded · ':'')+(result?(result.credit?
      'Dispatch confirmed. One carton left the reserved stock.':'Transfer unconfirmed. The same carton remains reserved.'):
      'Waiting for release and 10 settled samples at the destination.'));
    text('match',recorded?'Native replay':data.match==='true'?'Native match':'');
    plot();
  }
  function stop(){
    playing=false;
    cancelAnimationFrame(raf);
    clearTimeout(timer);
    worker?.terminate();worker=null;pending=false;
  }
  function fail(error){
    stop();data.state='error';data.ready='false';data.match='false';
    text('notice',(source==='live'?'Live simulation':'Replay')+' unavailable. '+error.message);
    text('receipt',source==='live'?'Select Replay to inspect the recorded native run.':'No new measurements or credit.');text('match','');
    controls();
  }
  function replayAt(index){
    position=index;el('seek').value=position;
    points=frames.slice(0,index+1).map(f=>f.sample);
    const {sample,frame}=frames[index];
    if(sample.result)playing=false;
    data.state=sample.result?'complete':playing?'running':'paused';
    paint(sample,frame);controls();
  }
  function schedule(){
    if(playing)raf=requestAnimationFrame(animate);
  }
  function animate(now){
    if(!playing||pending)return;
    if(source==='live'){
      // Throttle only the live worker. A late display frame during replay
      // should jump directly to the recorded tick at the source time.
      const elapsed=Math.max(0,now-last);
      limitedMs+=Math.max(0,elapsed-120);
      debt+=Math.min(120,elapsed)*Number(el('speed').value)/(1000*dt);
      last=Math.max(last,now);
      const count=Math.min(100,Math.floor(debt));
      if(!count)return schedule();
      debt-=count;pending=true;
      worker.postMessage({op:'advance',count});
    }else{
      const next=replayClock.index(now);
      if(next!==position)replayAt(next);
      schedule();
    }
  }
  async function load(mode,name){
    stop();
    view.panel.clear();
    const id=++generation;
    source=mode;branch=name;active=branches[name];
    limitedMs=0;
    checkpoint=current=frames=null;points=[];
    Object.assign(data,{ready:'false',mode,branch:name,state:'loading',match:'false',tick:first});
    select(['live','replay'],mode);select(['blocked','recovered'],name);
    text('identity','Run '+active.run_id.slice(5,15));
    text('prompt',name==='blocked'?'Keep the gate down. Watch the carton spring back when the pusher releases.':
      'Lift the gate '+active.goals[0][manifest.lift_axis]+' mm. Repeat the same push and check where the carton settles.');
    text('notice',mode==='live'?'Restoring the fork…':'Reading native frames…');
    el('fill').style.width='0%';
    for(const key of ['peakGate','peakPush','force','position','stable','credit','reserved','support','tickLabel','clock','receipt','match'])text(key,'—');
    el('plot').getContext('2d').clearRect(0,0,el('plot').width,el('plot').height);
    controls();
    try {
      if(mode==='replay'){
        const [model,rows]=await Promise.all([unpack('geometry',manifest.geometry_sha256),
          unpack('record-'+name,active.recording_sha256)]);
        if(generation!==id)return;
        frames=read(rows);view.init(read(model),transfer);
        replayClock=new ReplayClock(frames.map(row=>row.sample.tick*dt));
        el('seek').max=frames.length-1;
        data.ready='true';replayAt(0);return;
      }
      const [js,forma,mujoco,bytes]=await Promise.all([kit('worker'),kit('forma'),kit('mujoco'),
        unpack('fork-'+name,active.source_sha256)]);
      if(generation!==id)return;
      const url=URL.createObjectURL(new Blob([js],{type:'text/javascript'}));
      try{worker=new Worker(url);}finally{URL.revokeObjectURL(url);}
      timer=setTimeout(()=>{if(generation===id)fail(Error('Worker startup timed out.'));},30000);
      worker.onerror=e=>{if(generation===id)fail(Error(e.message||'Worker failed.'));};
      worker.onmessage=async ({data:reply})=>{
        if(generation!==id)return;
        clearTimeout(timer);
        try{
          if(reply.error)throw Error(reply.error);
          const {sample,frame,model}=reply;
          if(model)view.init(model,transfer);
          if(sample.result){
            const digest=await hash(reply.checkpoint);
            if(generation!==id)return;
            if(digest!==active.final_sha256||JSON.stringify(sample.result)!==JSON.stringify(active.result)||
                sample.result.run_id!==active.run_id||sample.tick!==active.final_tick)throw Error('Native comparison failed.');
            checkpoint=reply.checkpoint;
            data.match='true';seen[active.run_id]='Matched';stop();
          }
          pending=false;data.ready='true';
          data.state=sample.result?'complete':playing?'running':'paused';
          paint(sample,frame);controls();schedule();
        }catch(e){if(generation===id)fail(e);}
      };
      worker.postMessage({op:'load',forma,mujoco,bytes,goals:active.goals,gate:manifest.gate,
        parent:manifest.parent_sha256,tick:first,run:active.run_id},[forma.buffer,mujoco.buffer,bytes.buffer]);
    }catch(e){if(id===generation)fail(e);}
  }
  el('play').onclick=()=>{
    playing=!playing;
    if(source==='replay')replayClock.rate(performance.now(),playing?Number(el('speed').value):0);
    if(playing){
      last=performance.now();debt=0;data.state='running';schedule();
    }else{
      cancelAnimationFrame(raf);
      if(!pending)data.state='paused';
    }
    controls();
  };
  el('speed').onchange=e=>{
    if(source==='replay'&&playing)replayClock.rate(performance.now(),Number(e.target.value));
  };
  el('step').onclick=()=>{
    if(source==='replay'){
      replayClock.seek(position+1);
      return replayAt(position+1);
    }
    pending=true;controls();worker.postMessage({op:'advance',count:1});
  };
  el('seek').oninput=()=>{
    if(source!=='replay'||!frames)return;
    playing=false;cancelAnimationFrame(raf);
    replayClock.seek(Number(el('seek').value));replayAt(Number(el('seek').value));
  };
  for(const mode of ['live','replay'])el(mode).onclick=()=>{if(mode!==source)load(mode,branch);};
  for(const name of ['blocked','recovered'])el(name).onclick=()=>{if(name!==branch)load(source,name);};
  el('reset').onclick=()=>load(source,branch);
  for(const preset of ['iso','top','side'])el(preset).onclick=()=>{
    if(!current)return;
    view.fit(preset);select(['iso','top','side'],preset);
  };
  el('evidence').onclick=evidence;
  el('close').onclick=()=>el('details').close();
  el('download').onclick=()=>{if(source==='live'&&checkpoint)download(branch+'.forma.zip',checkpoint,'application/zip');};
  el('json').onclick=()=>download('delivery-manifest.json',JSON.stringify(manifest,null,2),'application/json');
  el('license').onclick=async()=>download('notices.txt',await kit('notices'),'text/plain');
  await load('live','blocked');
};
