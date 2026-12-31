// Bundled beside the unmodified production build, pose and viewport functions.
window.installFleet = n => {
  const canvas=document.getElementById('scene');
  const gl=canvas.getContext('webgl2',{antialias:true});
  let count, shadow=false;
  function observe(name,fn) {
    const original=gl[name].bind(gl);
    gl[name]=(...args)=>{fn(...args);return original(...args);};
  }
  observe('bindFramebuffer',(target,fb)=>{if(target!==gl.READ_FRAMEBUFFER)shadow=!!fb;});
  function reset(){count={color:0,shadow:0,triangles:0,submitted:0};}
  reset();
  for(const method of ['drawElements','drawElementsInstanced']) {
    observe(method,(_,indices,type,offset,instances=1)=>{
      count.triangles+=instances*indices/3;
      if(shadow)count.shadow++;
      else {count.color++;count.submitted+=instances;}
    });
  }
  const bodies=Array.from({length:n},(_,index)=>({index,name:'unit-'+index}));
  const geoms=bodies.map(({index})=>({type:6,body:index,size_mm:[50,50,50],
    position_mm:[0,0,0],quaternion:[1,0,0,0],color:[.7,.3,.15,1]}));
  const view=viewport(), group=build({bodies,geoms});
  function frame(roots) {
    return {bodies:roots.map(([x,y,z,a,b,c,d],index)=>{
      const m=new THREE.Matrix4().makeRotationFromQuaternion(new THREE.Quaternion(a,b,c,d)).elements;
      return {index,position_mm:[x,y,z],rotation:[m[0],m[4],m[8],m[1],m[5],m[9],m[2],m[6],m[10]]};
    }).reverse()};
  }
  const pixel=new Uint8Array(4);
  function finish() {
    gl.readPixels(400,300,1,1,gl.RGBA,gl.UNSIGNED_BYTE,pixel);
    if(gl.getError() || gl.isContextLost() || canvas.width!==800 || canvas.height!==600)
      throw Error('Viewport failed');
  }
  view.install(group,frame(driver.roots()),'unit-0');
  const renderer=gl.getExtension('WEBGL_debug_renderer_info');
  window.fleetDraw=steps=>{
    reset();
    const start=performance.now();
    if(steps)view.update(frame(driver.roots()));
    const submit=performance.now()-start;
    if(steps)finish();
    return [performance.now()-start,count.color,count.triangles,count.submitted,count.shadow,submit];
  };
  window.checkFrame=(roots, pick)=>{
    reset();
    view.update(frame(roots));
    if(!count.color)view.fit(); // Replay can begin on the already installed pose.
    finish();
    const draws={...count};
    const expected=new THREE.Matrix4(), actual=new THREE.Matrix4();
    for(const [index,body] of group.children.entries()){
      const [x,y,z,a,b,c,d]=roots[index];
      expected.makeRotationFromQuaternion(new THREE.Quaternion(a,b,c,d)).setPosition(x,y,z);
      const mesh=body.children[0];
      if(mesh.batch)mesh.batch.getMatrixAt(mesh.slot,actual);
      else actual.copy(body.matrixWorld);
      if(body.userData.index!==index ||
          !actual.elements.every((v,i)=>Math.abs(v-expected.elements[i])<.001))
        throw Error('Pose mismatch '+index);
    }
    const png=canvas.toDataURL().split(',')[1];
    let hit;
    if(pick){
      const menu=el('entity'), rect=canvas.getBoundingClientRect();
      menu.selectedIndex=n-1;
      const point=group.children[0].position.clone().project(cameraForTest);
      const event={pointerId:1,button:0,isPrimary:true,
        clientX:rect.x+400*(1+point.x),clientY:rect.y+300*(1-point.y)};
      for(const type of ['pointerdown','pointerup'])canvas.dispatchEvent(new PointerEvent(type,event));
      hit=menu.value;
      if(!hit || hit==='unit-'+(n-1))throw Error('Missed pick');
    }
    return {draws,png,hit};
  };
  return renderer?gl.getParameter(renderer.UNMASKED_RENDERER_WEBGL):gl.getParameter(gl.RENDERER);
};
