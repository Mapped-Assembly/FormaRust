// Replay native transactions through the same binding used by offline Studio.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { initSync, CadDocument } from '../bindings/browser/pkg/forma_wasm.js';

initSync({ module: readFileSync('bindings/browser/pkg/forma_wasm_bg.wasm') });
const trace = JSON.parse(readFileSync(process.argv[2], 'utf8'));
const doc = new CadDocument();
for (const { rev, request, outcome } of trace) {
  if (outcome.error) {
    assert.throws(() => doc.edit(rev, request, false), { message: outcome.error });
  } else {
    const { revision, nodes, undo, redo } = JSON.parse(doc.edit(rev, request, false));
    assert.deepEqual({ revision, nodes, undo, redo }, outcome);
    const fresh = new CadDocument();
    const loaded = JSON.parse(fresh.edit(0, JSON.stringify({ op: 'load', nodes }), false));
    assert.deepEqual(loaded.nodes, nodes);
    assert.equal(loaded.revision, 1);
    fresh.free();
  }
}
doc.free();
console.log(`Native and WASM matched on ${trace.length} Workbench transactions`);
