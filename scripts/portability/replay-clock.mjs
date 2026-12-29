// Exercise the same time lookup used in both standalone viewers.
import assert from 'node:assert/strict';
import { ReplayClock } from '../../bindings/studio/replay-clock.js';

// Two hours of 2 ms source ticks sampled every 10 steps. Adjacent runs can
// have an identical handoff timestamp and a final sample off the stride.
const seconds=7200;
const times=Array.from({length:seconds*50+1},(_,i)=>i/50);
times.splice(90000,0,1800);
times.push(seconds+.002);
const clock=new ReplayClock(times);
clock.rate(100,4);
assert.equal(clock.index(98),0);
for(let t=0;t<=seconds*250;t+=137){
  const source=t*4/1000;
  assert.equal(clock.index(100+t),Math.floor(t/5)+(source>=1800?1:0));
}
assert.equal(clock.index(450100),90001);
clock.rate(450101,0);
assert.equal(clock.index(86400000),90001);
clock.rate(86400000,.25);
assert.equal(clock.index(86400063),90001);
assert.equal(clock.index(86400064),90002);
clock.rate(86400064,1);
assert.equal(clock.index(86400084),90003);
clock.seek(times.length-2);
clock.rate(100,1);
assert.equal(clock.index(101),times.length-2);
assert.equal(clock.index(102),times.length-1);
assert.throws(()=>new ReplayClock([1,0]));
assert.throws(()=>new ReplayClock([0,NaN]));
console.log('Two-hour replay passed with',times.length,'samples');
