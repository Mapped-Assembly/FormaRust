// Read-only playback uses recorded seconds. Never feed a display delay to a solver.
export class ReplayClock {
  constructor(times) {
    if (!times.length || times.some((t,i)=>!Number.isFinite(t) || (i && t<times[i-1])))
      throw Error('Invalid source timestamps. Export the recording again.');
    this.times=times;
    this.seek(0);
  }

  seek(index) {
    this.source=this.times[index];
    this.anchor=null;
  }

  // Preserve fractional frames across pauses and speed changes. A browser
  // animation timestamp may be a few milliseconds older than the last click.
  rate(now, speed) {
    this.source=this.at(now);
    this.anchor=speed ? now : null;
    this.speed=speed;
  }

  at(now) {
    return this.anchor===null ? this.source :
      this.source+Math.max(0,now-this.anchor)*this.speed/1000;
  }

  index(now) {
    // Last sample at or before the source time, including staged handoffs
    // that share a timestamp. A suspended tab can jump many frames at once.
    const limit=this.at(now)+1e-9;
    let lo=0, hi=this.times.length;
    while(lo+1<hi){
      const mid=Math.floor((lo+hi)/2);
      if(this.times[mid]<=limit)lo=mid;
      else hi=mid;
    }
    return lo;
  }
}
