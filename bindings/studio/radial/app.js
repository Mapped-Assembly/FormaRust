import {makeViewer} from '../viewer.js';
const $ = id => document.getElementById(id);
const bytes = id => Uint8Array.from(atob($(id).textContent), c=>c.charCodeAt(0));
const workerUrl = URL.createObjectURL(new Blob([bytes('worker')], {type:'text/javascript'}));
const forma=bytes('forma'), mujoco=bytes('mujoco');
let worker;
function launch(banks,rate,mode,benchmark,receive,preview=false) {
  worker?.terminate();
  worker = new Worker(workerUrl);
  worker.onerror = e=>receive({error:e.message});
  worker.onmessage = ({data})=>receive(data);
  worker.postMessage({banks,rate,mode,benchmark,forma,mujoco,preview});
}
window.bench=(banks,rate,mode)=>new Promise((resolve,reject)=>{
  launch(banks,rate,mode,true,data=>{
    if(data.error) reject(Error(data.error+' '+data.stack));
    if(data.result) resolve(data.result);
  });
});

function download(name, data) {
  const a = document.createElement('a');
  a.href = URL.createObjectURL(new Blob([data]));
  a.download = name;
  a.click();
  setTimeout(()=>URL.revokeObjectURL(a.href),5000);
}

function startLab() {
  const viewer = makeViewer($('view'),null,null,true);
  let displayed;
  function draw() {
    viewer.draw();
    const stats = viewer.stats();
    if (stats && $('view').style.visibility!=='hidden' && displayed!==stats.triangles) {
      displayed=stats.triangles;
      $('gpu').textContent=stats.drawsPerPass+' draws/pass · '+stats.triangles.toLocaleString('en-US')+' triangles';
      $('gpu').title=stats.simplified+' of '+stats.instances+' instances use reduced detail';
    }
    requestAnimationFrame(draw);
  }
  draw();
  const text = (id,v)=>$(id).textContent=v;
  const ms = v=>v.toFixed(0)+' ms';
  const mm = v=>v.toFixed(2)+' mm';
  let selected, paused, result, readings, cells;
  function inspect(i) {
    selected = selected===i ? null : i;
    viewer.select(selected===null ? [] : ['ram_'+i,'shoe_'+i]);
    cells.forEach((el,k)=>el.classList.toggle('chosen',k===selected));
    detail();
  }
  function detail() {
    const i=selected;
    text('detail',i==null || !readings ? 'Select a cell to inspect a follower.' :
      `Bank ${1+Math.floor(i/12)} · #${1+i%12} · ${readings.loads[i].toFixed(2)} N · max gap ${readings.gaps[i].toFixed(4)+" mm"}`);
  }
  function update(r) {
    readings=r;
    text('clock',r.seconds.toFixed(3)+' s  /  '+r.deg.toFixed(1)+'°');
    text('loaded',r.loaded+' / '+cells.length);
    text('stroke',mm(r.minStroke));
    text('gap',r.maxGap.toFixed(4)+' mm');
    text('force',r.peakN.toFixed(2)+' N');
    text('peak',r.peakDeg.toFixed(2)+'°');
    cells.forEach((el,i)=>{
      el.style.background = r.gaps[i]>.1 ? 'var(--hot)' : r.loads[i]>=.1 ? 'var(--mint)' : '';
    });
    detail();
  }
  function finish(r) {
    result=r;
    update(r);
    $('pause').disabled=true;
    $('json').disabled=false;
    text('stage',r.banks+(r.banks===1?' bank':' banks')+'  /  '+r.rate+'°/s  /  '+r.mode);
    text('status',r.audited.status);
    text('grade',r.pass ? 'Cycle passed' : 'Inspection failed');
    $('grade').className=r.pass ? 'good' : 'warn';
    const notes=[];
    if (r.audited.fault) {
      text('grade','Stopped at tick '+r.ticks);
      notes.push(r.audited.fault.message.replace('EXECUTION at runtime: ','')+'.');
      notes.push('Showing rejected sample. Last accepted tick '+Math.round(r.audited.seconds*1000)+'.');
    } else if (r.audited.error) notes.push(r.audited.error);
    if (!r.inRange) notes.push('Shaft exceeded the −1° to 361° envelope.');
    if (r.lost) notes.push(`${r.lost} of ${cells.length} followers separated by over 0.10 mm.`);
    if (r.audited.status==='completed' && r.minStroke<9.8) notes.push('Stroke below 9.80 mm.');
    if (r.pass) notes.push('All strokes reached 9.80 mm. No gap exceeded 0.10 mm. Shaft within limits.');
    const run=r.baseline || r.audited;
    text('advance',ms(run.ms));
    text('rtf',(r.seconds*1000/run.ms).toFixed(2)+'×');
    if (r.profile) {
      text('raw',ms(r.replayMs));
      notes.push(`Feedback ${(r.profile.feedbackBytes/1e6).toFixed(1)} MB in ${ms(r.profile.feedbackMs)} (${(100*r.profile.feedbackMs/run.ms).toFixed(0)}% of advance). Replay error ${r.ramErrorMm.toExponential(1)} mm.`);
    } else notes.push('Benchmark to isolate physics and feedback costs.');
    text('reason',notes.join(' '));
    window.lastResult=r;
  }
  function begin(benchmark) {
    const banks=+$('banks').value, rate=+$('rate').value, mode=$('mode').value;
    paused=false;
    selected=readings=result=window.lastResult=null;
    $('pause').disabled=$('step').disabled=$('json').disabled=true;
    $('view').style.visibility='hidden';
    text('stage','Building '+banks+' × 12 followers…');
    displayed=undefined;
    text('gpu','');
    text('pause','Pause');
    text('grade',benchmark ? 'Profiling cycle' : 'Cycle inspection');
    $('grade').className='';
    text('reason',benchmark ? 'Two full runs plus a physics replay. Rendering resumes when profiling ends.' :
      'Forward one turn, then reverse. Springs press the followers against the cams.');
    for (const id of ['stroke','peak','loaded','gap','force','status','cad','solids','setup','advance','raw','rtf','clock']) text(id,'—');
    cells=Array.from({length:12*banks},(_,i)=>{
      const el=document.createElement('button');
      el.title='Bank '+(1+Math.floor(i/12))+' · follower '+(1+i%12);
      el.disabled=true;
      el.onclick=()=>inspect(i);
      return el;
    });
    $('pads').replaceChildren(...cells);
    detail();
    launch(banks,rate,mode,benchmark,data=>{
      if(data.error) {
        text('stage','Stopped');
        text('reason',data.error);
        $('pause').disabled=true;
        console.error(data.error,data.stack);
        return;
      }
      if(data.file) download('Radial-'+banks+'-'+mode+'.step',data.bytes);
      if(data.info) {
        text('solids',data.info.solids);
        text('cad',ms(data.times.cadMs));
        text('setup',ms(data.times.setupMs));
        text('stage',benchmark ? 'Auditing strokes…' : 'Running · '+mode);
        text('status','running');
        $('step').disabled=false;
        $('pause').disabled=benchmark;
      }
      if(data.model) {
        viewer.build(data.model,data.frame);
        viewer.view('iso');
        viewer.scale(1.12);
        $('view').style.visibility='visible';
        cells.forEach(el=>el.disabled=false);
      } else if(data.frame) viewer.frame(data.frame);
      if(data.stage) text('stage',data.stage+'…');
      if(data.readings) update(data.readings);
      if(data.result) finish(data.result);
    },true);
  }
  $('iso').onclick=()=>viewer.view('iso');
  $('top').onclick=()=>viewer.view('top');
  $('step').onclick=()=>worker.postMessage({file:'assembly.step'});
  $('json').onclick=()=>download('radial-results.json',JSON.stringify(result,null,2));
  $('go').onclick=()=>begin(false);
  $('profile').onclick=()=>begin(true);
  $('pause').onclick=()=>{
    paused=!paused;
    worker.postMessage({paused});
    text('pause',paused?'Continue':'Pause');
    text('stage',paused?'Paused':'Running');
  };
  begin(false);
}
if (location.hash!=='#bench') startLab();
