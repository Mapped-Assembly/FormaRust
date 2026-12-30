// Exercise the same distance surface used by both offline viewers.
// The analytic fixture covers a face, a free edge and a rounded corner.
import assert from "node:assert/strict";
import {readFileSync} from "node:fs";
import {runInNewContext} from "node:vm";

const width = 48, rows = 48, radius = 4.5;
const depth = new Float64Array(width * rows);
const pixels = new Uint8ClampedArray(depth.length * 4);
const source = readFileSync(new URL("coverage.js", import.meta.url), "utf8");
const draw = runInNewContext(source + "\ndrawCoverage", {width, rows, depth, pixels});
const base = [10,10,0, 38,10,0, 10,38,0];
const ink = [80,140,210];
function hit(x, y, expected) {
  const i = y*width+x;
  assert.ok(Math.abs(depth[i]-expected)<1e-9, `unexpected depth at ${x},${y}`);
  assert.equal(pixels[4*i+3],255);
}
for (const indices of [null, [0,1,2], [2,1,0]]) {
  depth.fill(-Infinity);
  pixels.fill(0);
  draw(base, indices, radius, ink);
  hit(15,15,radius);
  hit(15,7,Math.sqrt(radius**2-9));
  hit(7,7,Math.sqrt(radius**2-18));
  assert.equal(depth[6*width+6], -Infinity);
  // Displace the same topology to catch a stale pose or cached projection.
  draw(base.map((v,i)=>i%3===2 ? v+3 : v), indices, radius, ink);
  hit(15,15,radius+3);
  draw(base, indices, radius, ink);
  hit(15,15,radius+3);
}
depth.fill(-Infinity);
draw([10,10,0, 10,10,20, 30,10,0],null,radius,ink);
hit(10,10,20+radius);
console.log("Aegis cover face, edges, vertices and depth order passed");
