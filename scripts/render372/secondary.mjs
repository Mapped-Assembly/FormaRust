async ({worker,host,material,chart,optimized,real,cold}) => {
  const check=(ok,msg)=>{if (!ok) throw Error(msg);};
  const blob=source=>URL.createObjectURL(new Blob([source],{type:'text/javascript'}));
  const clock=()=>performance.timeOrigin+performance.now();
  // A real Worker runs the production timer and transport. A deterministic
  // runtime makes every receipt and terminal frame comparable across runs.
  const mock = `
    let tickNumber=0, status='ready';
    const bodies=Array.from({length:256},(_,index)=>({index,position_mm:[index,0,0],rotation:[1,0,0,0,1,0,0,0,1]}));
    const receipts=[];
    async function openRuntime(){
      return {model:{bodies},start(){status='running';},
        advance(){
          if (status!=='running') return;
          tickNumber++;
          bodies[0].position_mm[0]=tickNumber;
          if (tickNumber%40===0) receipts.push({completed:tickNumber});
          if (tickNumber>=160) status='completed';
        },
        snapshot(){return {status,action_index:receipts.length,receipts,feedback:{time_s:tickNumber/250}};},
        frame(){return {bodies,time_s:tickNumber/250};},
        asset(){return 'asset reply';}
      };
    }
  `;
  const rows=[];
  const script = `
    const post=self.postMessage.bind(self);
    self.postMessage=(data,...rest)=>{
      if(data.frame) data.posted=performance.timeOrigin+performance.now();
      post(data,...rest);
    };
  `+(real ? worker : mock+worker.replace(/^import .*$/gm,''));
  const url=blob(script);
  const Native=window.Worker;
  let done;
  const terminal=new Promise(resolve=>done=resolve);
  const events=[],commands=[];
  window.Worker=class extends Native {
    postMessage(message,...args){
      commands.push(message.command);
      super.postMessage(message,...args);
    }
    constructor(...args){
      super(...args);
      let count=0;
      this.addEventListener('message',({data})=>{
        if (!data.frame) return;
        const received=clock();
        const {frame,snapshot,posted}=data;
        const n=snapshot.receipts.length;
        const preview=snapshot.status==='running' && snapshot.feedback.time_s>0 && count===n;
        if (n!==count) events.push(structuredClone(snapshot.receipts));
        count=n;
        const bytes=new TextEncoder().encode(JSON.stringify({snapshot,frame})).length;
        const row={posted,received,preview,bytes,age:received-posted};
        rows.push(row);
        if (preview) {
          // Deliberately stall the main thread while the worker continues.
          const until=performance.now()+65;
          while(performance.now()<until) {}
        }
        row.end=clock();
        if (snapshot.status==='completed'||snapshot.status==='faulted') setTimeout(done,0);
      });
    }
  };
  const {openWorkerRuntime}=await import(blob(host));
  const bytes=s=>Uint8Array.from(atob(s),c=>c.charCodeAt(0));
  const files=real?new Map(Object.entries(real.files).map(([name,s])=>[name,bytes(s)])):new Map();
  const embedded={workerUrl:url};
  if (real) {
    const stream=new Blob([bytes(real.forma)]).stream().pipeThrough(new DecompressionStream('gzip'));
    embedded.forma=new Uint8Array(await new Response(stream).arrayBuffer());
    embedded.mujoco=bytes(real.mujoco);
  }
  const runtime=await openWorkerRuntime(files,'machine-package.json','task.json',embedded);
  runtime.start();
  const reply=real?null:runtime.asset('probe');
  await Promise.race([terminal,new Promise((_,reject)=>setTimeout(()=>reject(Error('worker timeout')),15000))]);
  if (reply) check(await reply==='asset reply','missing reply');
  const last=runtime.snapshot(), finalFrame=runtime.frame();
  check(last.status==='completed' && !last.error,JSON.stringify(last).slice(0,200));
  if (!real) {
    check(finalFrame.bodies[0].position_mm[0]===160,'final pose');
    check(JSON.stringify(events.map(e=>e.at(-1).completed))==='[40,80,120,160]','receipt stream');
  }
  runtime.dispose();
  window.Worker=Native;
  URL.revokeObjectURL(url);
  // A slow consumer may alter preview cadence, never solver commands.
  const expected=real ? ['load','start'] : ['load','start','asset'];
  check(JSON.stringify(commands)===JSON.stringify(expected),'unexpected worker commands '+commands);
  const previews=rows.filter(r=>r.preview);
  const peak=Math.max(...previews.map(({posted})=>previews.filter(r=>r.posted<=posted && r.end>=posted).length));
  check(previews.length>0 && (!optimized || peak<=1),'preview bound '+peak);
  const handoff={peak,previews:previews.length,totalBytes:rows.reduce((s,r)=>s+r.bytes,0),
    ageMs:previews.map(r=>+r.age.toFixed(2)),receiptCounts:events.map(e=>e.length),
    finalTime:finalFrame.time_s, finalReceipts:last.receipts.length};
  if (real) return {...handoff,final:{frame:finalFrame,feedback:last.feedback,receipts:last.receipts}};

  const image=(ctx)=>ctx.getImageData(0,0,ctx.canvas.width,ctx.canvas.height).data;
  const equal=(a,b)=>a.length===b.length && a.every((v,i)=>v===b[i]);
  const contexts=()=>[0,1].map(()=>document.createElement('canvas').getContext('2d',{willReadFrequently:true}));
  const ctx=contexts();
  const alloc=[0,0];
  const draw=material.map((src,i)=>{
    const create=ctx[i].createImageData.bind(ctx[i]);
    ctx[i].createImageData=(w,h)=>{alloc[i]+=w*h*4;return create(w,h);};
    class Depth extends Float32Array {
      constructor(n){super(n);alloc[i]+=n*4;}
    }
    return new Function('Float32Array','let zoom=1;'+src+';return drawMaterial')(Depth);
  });
  const face=(x,z,rgb)=>({rgb,pts:[[x,-90,z],[x+260,-90,z],[x+260,90,z],[x,90,z]]});
  const materials=[[],[]];
  for(let k=0;k<20;k++){
    const [w,h]=k<16||k===19?[1080,640]:[640,1080];
    const faces=k===6||k===17?[]:[face(k*7-170,5-k,[1,.3,0]),face(-30,0,[0,.5,1])];
    for(const i of [k%2,1-k%2]){
      const c=ctx[i].canvas;
      if(c.width!==w||c.height!==h){c.width=w;c.height=h;}
      if (cold && !i) draw[i].image=draw[i].depth=undefined;
      const start=performance.now();
      draw[i](ctx[i],w,h,faces);
      materials[i].push(+(performance.now()-start).toFixed(3));
    }
    check(equal(image(ctx[0]),image(ctx[1])),'material pixels '+k);
  }
  check(alloc[0]===20*1080*640*8 && alloc[1]===3*1080*640*8,'material allocation '+alloc);

  // Exercise the shipped draw and seek functions with independent DOM controls.
  const readings=[0,1].map(z=>Array.from({length:5000},(_,i)=>({
    time:i*(1+z*.01),value:Math.sin(i/112+z)*31+i/112,label:String(i)})));
  const charts=contexts().map((c,i)=>{
    const controls={camera:{value:'front'}};
    const get=id=>controls[id]??={};
    const canvas=c.canvas;
    Object.defineProperties(canvas,{clientWidth:{value:800,writable:true},clientHeight:{value:360}});
    let measures=0;
    const measure=c.measureText.bind(c);
    c.measureText=label=>{measures++;return measure(label);};
    const setup=new Function('canvas','ctx','get','pair',`
      const format=n=>Number(n.toPrecision(5)).toString(),sides=['a','b'];
      let project={clock_unit:'s',unit:'mm'},duration=pair[1].at(-1).time,position;
      ${chart[i]}
      return {seek,reset(){draw.cache=null;},swap(){pair=[pair[1],pair[0]];}};
    `);
    return {ctx:c,controls,measures:()=>measures,...setup(canvas,c,get,readings)};
  });
  const chartMs=[[],[]];
  for (const [k,p] of [0,.5,.9,.1,1,.25,.3,.6,.8,.7,.4,.4,0,1].entries()) {
    for(const i of [k%2,1-k%2]){
      const c=charts[i];
      if(k===7)c.controls.camera.value='iso';
      if(k===10)c.ctx.canvas.clientWidth=465;
      if(k===12)c.swap();
      if (cold && !i) c.reset();
      const start=performance.now();
      c.seek(p);
      chartMs[i].push(+(performance.now()-start).toFixed(3));
    }
    check(equal(image(charts[0].ctx),image(charts[1].ctx)),'chart pixels '+k);
    check(JSON.stringify(charts[0].controls)===JSON.stringify(charts[1].controls),'reading '+k);
  }
  const labelMeasures=charts.map(c=>c.measures());
  check(labelMeasures[0]===70 && labelMeasures[1]===20,'chart invalidation '+labelMeasures);
  return {handoff,material:{alloc,ms:materials},chartMs,labelMeasures};
}
