// Repeat the nine native #124 trials through the production browser binding.
// Rust owns acceptance on both hosts. Compare their records without re-scoring.
import assert from 'node:assert/strict';
import { readFileSync, readdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { openRuntime } from '../../bindings/browser/index.js';

const root = process.argv[2];
if (!root) throw Error('Usage: node scripts/html/verify_physical_wasm.mjs RESULTS');
const wasm = readFileSync(new URL('../../bindings/browser/pkg/forma_wasm_bg.wasm', import.meta.url));

// Allow numerical noise only in solver readings, never in clocks, evidence
// bindings, completeness flags, thresholds, decisions or inventory.
function compare(web, native, path) {
  if (web === native) return;
  if (web && native && typeof web === 'object' && typeof native === 'object') {
    assert.equal(Array.isArray(web), Array.isArray(native), path);
    assert.deepEqual(Object.keys(web).sort(), Object.keys(native).sort(), path);
    for (const key of Object.keys(native)) compare(web[key], native[key], `${path}.${key}`);
  } else if (Number.isFinite(web) && Number.isFinite(native) &&
      /\.(positions|observations|joints)\.|\.recovery\.force_n$/.test(path) &&
      !path.endsWith('_pairs_complete')) {
    assert(Math.abs(web - native) <= 1e-8 * Math.max(1, Math.abs(native)),
      `${path}: WASM ${web}, native ${native}`);
  } else {
    assert.equal(web, native, path);
  }
}

function inputs(dir) {
  return new Map(readdirSync(dir).map(name => [name, readFileSync(join(dir, name))]));
}

const open = (files, pkg = 'machine-package.json') =>
  openRuntime(files, pkg, 'task.json', { module_or_path: wasm });

// Accept only the same Rust error as the native host. An unrelated loader
// error or digest mismatch must not pass in place of a rejected binding.
async function rejectInvalid(dir, files) {
  const altered = [...files.keys()].filter(name => /^invalid-.*\.json$/.test(name));
  assert(altered.length >= 6, 'Missing native contact mutations');
  for (const name of altered) {
    const message = files.get(name.replace(/\.json$/, '.stderr')).toString().trim();
    await assert.rejects(open(files, name), { message }, name);
  }
  const repinned = readdirSync(dir, { withFileTypes: true })
    .filter(entry => entry.isDirectory() && entry.name !== 'line');
  assert(repinned.length >= 3, 'Missing native binding mutations');
  for (const { name } of repinned) {
    const bad = inputs(join(dir, name));
    const message = bad.get('stderr.txt').toString().trim();
    await assert.rejects(open(bad), { message }, name);
  }
  console.log(altered.length + repinned.length, 'native/WASM input rejections agree');
}

async function replay(trial) {
  const dir = join(root, trial);
  const files = inputs(join(dir, 'line'));
  const { engine_version, host, wall_seconds, ...native } = JSON.parse(readFileSync(join(dir, 'report.json')));
  assert.equal(host, 'native-rust');
  assert.equal(engine_version, '4.1.0');
  assert(native.transfer_evidence && native.factory?.ledger && native.receipts, trial);
  const sim = await open(files);
  try {
    assert.equal(sim.engineVersion, engine_version);
    sim.start();
    const cancel = trial.startsWith('cancel-');
    // Two 3.5 s attempts plus one host interval for terminal reporting.
    const stop = cancel ? 2400 : 7020;
    let previous = [];
    for (let ms = 20; ms <= stop; ms += 20) {
      try {
        sim.advance(0.02);
      } catch (error) {
        if (native.status !== 'faulted' || error.message !== native.error) throw error;
        break;
      }
      if (ms % 500 !== 0) continue;
      const snap = sim.snapshot();
      if (snap.status !== 'running') break;
      // Terminal snapshots drain independent virtual work. Before that,
      // the ledger must follow the live clock and preserve every earlier event.
      const events = snap.factory.ledger.history.events;
      assert.equal(snap.factory.tick, ms, trial);
      assert(Math.abs(snap.feedback.time_s * 1000 - ms) < 1e-5, trial);
      assert.deepEqual(events.slice(0, previous.length), previous, trial);
      assert.deepEqual(events, native.factory.ledger.history.events.slice(0, events.length), trial);
      previous = events;
    }
    if (cancel) sim.cancel();
    const web = sim.snapshot();
    writeFileSync(join(dir, 'wasm.json'), JSON.stringify(web));
    compare(web, native, trial);
    console.log(trial, web.status, web.receipts.length, 'receipts, native/WASM agree');
  } catch (error) {
    writeFileSync(join(dir, 'wasm.json'), JSON.stringify(sim.snapshot()));
    throw error;
  } finally {
    sim.dispose();
  }

  if (trial === 'open-1') await rejectInvalid(dir, files);
}

await replay('open-1');
for (const lane of [2, 9]) {
  for (const mode of ['clear', 'jam', 'miss', 'cancel']) await replay(`${mode}-${lane}`);
}
