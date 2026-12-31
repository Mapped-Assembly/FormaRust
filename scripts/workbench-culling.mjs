async ([sources, encoded, renderer, samples]) => {
  const check = (ok, message) => { if (!ok) throw Error(renderer+' '+message); };
  const bytes = Uint8Array.from(atob(encoded), c => c.charCodeAt(0));
  const stream = new DataView(bytes.buffer);
  const groups = new Map();
  for (let i=0; i<bytes.length; i+=37) {
    const id = stream.getUint8(i);
    if (!groups.has(id)) groups.set(id, []);
    const point = j => [100*stream.getFloat32(j,true), -100*stream.getFloat32(j+8,true),
      100*stream.getFloat32(j+4,true)];
    groups.get(id).push([point(i+1),point(i+13),point(i+25)]);
  }
  const bodies = Array.from(groups, ([id,mesh]) => {
    const points = mesh.flat();
    const bounds = [Math.min,Math.max].map(fn => [0,1,2].map(k => fn(...points.map(p=>p[k]))));
    return {id,mesh,bounds};
  });
  check(groups.size===17 && bytes.length===17528*37,'unexpected Aegis geometry');
  const scene = {bodies,clashes:[],profiles:{}};
  const gpu = renderer==='webgl2';
  const canvas = () => {
    const c = document.createElement('canvas');
    c.style.cssText='position:absolute;left:0;top:0;width:800px;height:600px';
    document.body.append(c);
    return c;
  };
  const views = [];
  for (const [index,source] of sources.entries()) {
    const surface=canvas(), ink=canvas();
    if (!gpu) surface.getContext=()=>null;
    const gl=surface.getContext('webgl2',{alpha:true,antialias:true});
    const work={parts:0, triangles:0, uploads:0, deletes:0};
    if (gl) {
      for (const method of ['drawArrays','bufferData','bufferSubData','deleteBuffer']) {
        const call=gl[method].bind(gl);
        gl[method]=(...args)=>{
          if (method==='drawArrays') { work.parts++; work.triangles+=args[2]/3; }
          else if (method==='deleteBuffer') work.deletes++;
          else work.uploads++;
          return call(...args);
        };
      }
    }
    const {viewport}=await import(source);
    const api=index ? viewport(surface,ink) : viewport(surface,ink,'XYZ',{cull:false});
    check(ink.dataset.renderer===renderer,'wrong backend');
    api.fit(scene);
    const pixel=new Uint8Array(4);
    function draw(shown=scene, selected=1) {
      work.parts=work.triangles=0;
      api.draw(shown,selected);
      if (gl) gl.readPixels(400,300,1,1,gl.RGBA,gl.UNSIGNED_BYTE,pixel);
    }
    draw();
    if (gl) check(work.uploads===17,'initial buffers');
    work.uploads=0;
    function image() {
      const layers=[ink.getContext('2d').getImageData(0,0,ink.width,ink.height).data];
      if (gl) {
        const pixels=new Uint8Array(surface.width*surface.height*4);
        gl.readPixels(0,0,surface.width,surface.height,gl.RGBA,gl.UNSIGNED_BYTE,pixels);
        check(!gl.getError(),'WebGL error');
        layers.push(pixels);
      }
      return layers;
    }
    views.push({api,work,draw,image});
  }
  const pans=[], checks=[];
  let pickCount=0, hitCount=0;
  function compare(label,points) {
    const [a,b]=views.map(view=>view.image());
    for (let i=0;i<a.length;i++) {
      const left=new Uint32Array(a[i].buffer), right=new Uint32Array(b[i].buffer);
      for (let j=0;j<left.length;j++) if (left[j]!==right[j]) throw Error(label+' pixel '+j);
    }
    for (const [x,y,expected] of points) {
      const [a,b]=views.map(view=>view.api.pick(x,y));
      check(a===b && (expected===undefined || b===expected),label+' pick '+[x,y,a,b,expected]);
      pickCount++;
      if (a!==undefined) hitCount++;
    }
    checks.push(label);
  }
  const probes=[];
  for (let y=30;y<600;y+=60) for (let x=20;x<800;x+=40) probes.push([x,y]);
  let previous=0;
  for (const pan of [0,350,440,3000,0]) {
    for (const view of views) {
      view.api.pan(pan-previous,0);
      view.draw();
      view.draw();
    }
    previous=pan;
    const row={pan,before:{ms:[]},after:{ms:[]}};
    const sides=[row.before,row.after];
    if (pans.length<4) for (let t=0;t<samples;t++) {
      for (const i of t%2 ? [1,0] : [0,1]) {
        const start=performance.now();
        views[i].draw();
        sides[i].ms.push(+(performance.now()-start).toFixed(3));
      }
    }
    for (const [i,{work,draw}] of views.entries()) {
      // Count actual software mesh traversals only on the untimed control draw.
      if (!gpu) for (const {mesh} of bodies) mesh[Symbol.iterator]=function() {
        work.parts++;
        work.triangles+=this.length;
        return Array.prototype.values.call(this);
      };
      draw();
      if (!gpu) for (const {mesh} of bodies) delete mesh[Symbol.iterator];
      Object.assign(sides[i],work);
      check(!work.uploads && !work.deletes,'camera buffer churn');
    }
    check(row.before.parts===17 && row.before.triangles===17528,'unculled control');
    if (!pan) check(row.after.parts===17,'missing armor');
    if (pan===440) check(row.after.parts===10 && row.after.triangles===11552,'partial cull');
    if (pan===3000) check(row.after.parts===0,'offscreen submissions');
    compare(pans.length===4?'return':'pan '+pan,probes);
    pans.push(row);
  }
  check(hitCount>0,'all armor picks missed');
  // A second scene decouples the collision box from the displayed solid.
  const quad=(x,z)=>[[x-5,-5,z],[x+5,-5,z],[x+5,5,z],[x-5,5,z]];
  const bounds=x=>[[x-5,-5,0],[x+5,5,1]];
  const anchor={...scene,bodies:[{id:30,bounds:[[-50,-50,0],[50,50,0]],mesh:[]}]};
  const preview={id:31,mesh:[quad(-200,0)],delta:[200,0,0],bounds:bounds(0)};
  const boolean={id:32,mesh:[quad(180,1)],delta:[-160,0,0],bounds:bounds(210),boolean_result:{}};
  const sheet={id:33,mesh:[quad(-20,1)],bounds:bounds(-20)};
  const mixed={...scene,bodies:[preview,boolean],surfaces:[sheet],clashes:[[31,32]]};
  for (const {api,draw} of views) { api.top(); api.fit(anchor); draw(mixed,33); }
  const px=views[0].api.scale;
  compare('translated, Boolean and sheet',[[400,300,31],[400+20*px,300,32],[400-20*px,300,33]]);
  const path={id:34,points:[[-30,0,2],[30,0,2]]};
  for (const {api,draw} of views) { api.zoom(2); draw({...mixed,paths:[path]},34); }
  compare('zoom and probe priority',[[400,300,34],[400+40*px,300,34]]);
  for (const {api,draw} of views) { api.pan(400+10*px-0.75,0); draw(mixed); }
  compare('subpixel edge',[[799.75,300,31]]);
  for (const {api,draw} of views) { api.pan(0,-800); draw(mixed); }
  compare('vertical rejection',[[400,300]]);
  if (gpu) check(!views[1].work.parts,'vertical cull failed');
  // The ID stays fixed after a Boolean edit, while the mesh object changes.
  const edited={...boolean,mesh:[quad(0,1)],delta:[0,0,0]};
  for (const {api,draw} of views) {
    api.fit(anchor);
    draw({...scene,bodies:[edited]});
  }
  compare('replaced Boolean mesh',[[400,300,32]]);
  for (const view of views) view.api.destroy();
  return {pans,checks,pickCount,hitCount};
}
