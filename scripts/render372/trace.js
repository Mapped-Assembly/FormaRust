async () => {
  const frames=[], images=[], counts=[], hashes=[];
  async function hash(value){
    const data=new TextEncoder().encode(JSON.stringify(value));
    return Array.from(new Uint8Array(await crypto.subtle.digest('SHA-256',data)),
      v=>v.toString(16).padStart(2,'0')).join('');
  }
  for(let tick=0;tick<=90;tick++){
    if(tick)driver.tick();
    const poses=driver.roots();
    if(!poses.every(row=>row.length===7 && row.every(Number.isFinite)))throw Error('Bad pose');
    counts.push(driver.counts());
    if(tick%15===0){
      frames.push(poses);
      if(window.checkFrame)images.push(checkFrame(poses,tick===90));
    }
    hashes.push(await hash([poses,driver.state(),driver.counts()]));
  }
  return {frames,images,counts,digest:await hash(hashes)};
}
