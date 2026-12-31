// Use real callback arrival times. Charge work to the interval ending at
// the next callback, including the last draw and excluding reset gaps.
async ({duration, full}) => {
  const frame=()=>new Promise(resolve=>requestAnimationFrame(()=>resolve(performance.now())));
  const rows=[];
  let previous=await frame(), deadline, debt=0, dt=0;
  const warmup=previous+1100;
  while(true) {
    let steps=0, physics, draw, calls, triangles, submitted, shadows=0, submit;
    if(full) {
      [steps,physics,draw,calls,triangles,submitted]=driver.full(dt);
      submit=null;
    } else {
      const t=performance.now();
      for(debt+=dt;debt>=1/45;debt-=1/45){driver.tick();steps++;}
      physics=performance.now()-t;
      [draw,calls,triangles,submitted,shadows,submit]=fleetDraw(steps);
    }
    const counts=driver.counts();
    const now=await frame();
    if(previous>=warmup) {
      deadline ??= previous+duration;
      rows.push([now-previous,steps,physics,draw,calls,triangles,submitted,shadows,submit,...counts]);
      if(now>=deadline)break;
    }
    dt=Math.min(.13,(now-previous)/1000);
    previous=now;
  }
  return {rows,wasm:driver.memory(),heap:performance.memory.usedJSHeapSize};
}
