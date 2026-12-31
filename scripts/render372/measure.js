// Bundle with the shipped viewport functions. Nothing here steps a simulation.
window.measure = (live, candidate, samples) => {
  const canvas = document.querySelector('canvas');
  const gl = canvas.getContext('webgl2', {antialias:true, alpha:live});
  const pixel = new Uint8Array(4);
  const check = (ok, message) => { if (!ok) throw Error(message); };
  let counts, shadow = false;
  function observe(method, count) {
    const original = gl[method].bind(gl);
    gl[method] = (...args) => { count(...args); return original(...args); };
  }
  function reset() {
    counts = {color:0, shadow:0, triangles:0, bytes:0};
  }
  reset();
  observe('bindFramebuffer', (target, fb) => {
    if (target !== gl.READ_FRAMEBUFFER) shadow = !!fb;
  });
  observe('bufferSubData', (_, offset, data, start=0, length) =>
    counts.bytes += (length || data.length-start)*data.BYTES_PER_ELEMENT);
  for (const name of ['drawArraysInstanced','drawElementsInstanced','drawElements']) {
    observe(name, (...args) => {
      counts[shadow ? 'shadow' : 'color']++;
      counts.triangles += (name==='drawArraysInstanced' ? args[2] : args[1]) *
        (name==='drawElements' ? 1 : args.at(-1))/3;
    });
  }
  function grid(side, count=side*side) {
    const bodies=[], geoms=[], poses=[];
    for (let i=0; i<count; ++i) {
      const index = 3*i+7;
      bodies.push({index,name:'part_'+i});
      geoms.push({type:6,body:index,size_mm:[5,5,5],position_mm:[0,0,0],
        quaternion:[1,0,0,0],color:[.7,.25,.1,1]});
      poses.unshift({index,rotation:[1,0,0,0,1,0,0,0,1],
        position_mm:[24*(i%side-(side-1)/2),24*(Math.floor(i/side)-(side-1)/2),5]});
    }
    return [{bodies,geoms},{bodies:poses}];
  }
  const [model, frame] = grid(live ? 16 : 32);
  const view = live ? viewport() : makeViewer(canvas,null);
  const rows = [], images = {};
  function record(label, action, capture=false) {
    reset();
    const start = performance.now();
    action();
    if (!live) view.draw(800,600);
    const submitMs = performance.now()-start;
    gl.readPixels(400,300,1,1,gl.RGBA,gl.UNSIGNED_BYTE,pixel);
    rows.push({label,...counts,submitMs,ms:performance.now()-start});
    check(!gl.getError(),label+' GL error');
    if (capture) images[label]=canvas.toDataURL().split(',')[1];
  }
  const move = () => {
    frame.bodies.at(-1).position_mm[0]++;
    if (live) view.update({...frame});
    else view.frame(frame);
  };
  let root;
  if (live) {
    root = build(model);
    view.install(root,frame,'part_0');
  } else view.build(model,frame);
  for (let i=0;i<3;i++) record('warm', live ? move : ()=>view.view('top'));
  for (let i=0;i<samples;i++) {
    record(live?'live':'camera', live ? move : ()=>view.view(i%2?'top':'iso'), i===0);
    if (candidate) {
      check(counts.color===1 && counts.shadow===Number(live),'unexpected draw count');
      if (live) check(counts.bytes===64 && counts.triangles===6144,'live sparse update');
      check(live || (counts.bytes===0 && counts.triangles===1025*12),'camera work');
    }
  }
  if (live) {
    record('same',()=>view.update(structuredClone(frame)));
    if (candidate) check(!counts.color && !counts.shadow,'unchanged frame');
    const body = root.getObjectByName('part_0');
    const point = body.position.clone().project(cameraForTest);
    const event = {isPrimary:true,button:0,pointerId:1,clientX:400*(1+point.x),clientY:300*(1-point.y)};
    document.getElementById('entity').selectedIndex=1;
    document.getElementById('entity').onchange();
    record('pick',()=>{
      for (const type of ['pointerdown','pointerup']) canvas.dispatchEvent(new PointerEvent(type,event));
    },true);
    check(document.getElementById('entity').value==='part_0','pick');
    if (candidate) {
      for (const n of [64,256,1024,2048,4096]) {
        const [m,f]=grid(Math.ceil(Math.sqrt(n)),n);
        const group=build(m);
        let reads=0;
        const get=group.byId.get.bind(group.byId);
        group.byId.get=id=>{ reads++; return get(id); };
        for (const [i,p] of f.bodies.entries()) {
          const a=i/n,c=Math.cos(a),s=Math.sin(a);
          p.rotation=[c,-s,0,s,c,0,0,0,1];
        }
        pose(group,f);
        check(reads===n,'lookup count');
        const mat=new THREE.Matrix4();
        for (const p of f.bodies) {
          const mesh=get(p.index).children[0];
          mesh.batch.getMatrixAt(mesh.slot,mat);
          const expected=new THREE.Matrix4().set(...p.rotation.slice(0,3),p.position_mm[0],
            ...p.rotation.slice(3,6),p.position_mm[1],...p.rotation.slice(6),p.position_mm[2],0,0,0,1);
          check(mat.elements.every((v,i)=>Math.abs(v-expected.elements[i])<1e-5),'instance identity');
        }
        for (const bad of [f.bodies.slice(1),[...f.bodies,{index:-1}],[...f.bodies,f.bodies[0]]]) {
          let rejected=false;
          try { pose(group,{bodies:bad}); } catch { rejected=true; }
          check(rejected,'invalid pose');
        }
      }
      const [replacement,home]=grid(2);
      view.install(build(replacement),home,'part_1');
      check(document.getElementById('entity').options.length===4,'replacement');
    }
  } else {
    record('move',move,true);
    if (candidate) check(counts.bytes===76 && counts.shadow===1,'sparse motion');
    record('select',()=>view.select(['part_1']),true);
    if (candidate) check(counts.bytes===76 && !counts.shadow,'selection');
    if (candidate) {
      record('light',()=>view.light(.3,1));
      check(!counts.bytes && counts.shadow===1,'light');
      view.light(-.64,1.07);
      record('restore',()=>{});
      record('unchanged',()=>view.frame(structuredClone(frame)));
      check(!counts.bytes && !counts.shadow,'unchanged Studio frame');
    }
    // Force the production lathe reducer through a detail boundary.
    const [assembly,home]=grid(2);
    const positions=[], indices=[];
    for (let i=0;i<96;i++) {
      const a=2*Math.PI*i/96;
      for (const [r,z] of [[5,-4],[5,4],[4,4],[4,-4]]) {
        positions.push(r*Math.cos(a),r*Math.sin(a),z);
      }
      for (let j=0;j<4;j++) {
        const k=(j+1)%4, u=i*4, v=(i+1)%96*4;
        indices.push(u+j,v+j,u+k,v+j,v+k,u+k);
      }
    }
    assembly.meshes={ring:{positions,indices}};
    Object.assign(assembly.geoms[0],{type:7,mesh_id:'ring'});
    const sections=assembly.bodies.map(()=>({profile:{diameter_mm:10},origins_mm:[[0,0,0]],
      component:{dimensions_mm:[10,10,8]}}));
    const inspection=makeViewer(canvas,null,sections);
    inspection.build(assembly,home);
    inspection.draw(800,600);
    const reduced=inspection.stats().triangles;
    function inspect(label, action) {
      reset();
      action();
      inspection.draw(800,600);
      inspection.check();
      check(counts.shadow===2,label+' stale shadow');
      images[label]=canvas.toDataURL().split(',')[1];
    }
    inspect('zoom',()=>inspection.scale(4));
    check(inspection.stats().triangles>reduced,'zoom detail');
    inspect('reset',()=>inspection.view('iso'));
    inspect('full',()=>inspection.select(['part_0']));
    check(!inspection.stats().simplified,'selected detail');
    inspect('split',()=>inspection.explode());
    if (candidate) {
      check(counts.bytes===3*76,'split transforms');
    }
  }
  return {rows,images};
};
