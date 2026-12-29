// Replay the dispatch and delivery cases through the production browser binding.
import assert from 'node:assert/strict';
import { readFileSync, readdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { openRuntime } from '../../bindings/browser/index.js';

const root = process.argv[2];
if (!root) throw Error('Usage: node scripts/html/verify_truck_wasm.mjs RESULTS');
const wasm = readFileSync(new URL('../../bindings/browser/pkg/forma_wasm_bg.wasm', import.meta.url));

// Check the complete shape, ordering and clock. Only physical readings can
// differ by tiny amounts between native and WASM math libraries.
function compare(actual, expected, path, delivery) {
  if (actual === expected) return;
  if (expected && actual && typeof expected === 'object' && typeof actual === 'object') {
    assert.equal(Array.isArray(actual), Array.isArray(expected), path);
    assert.deepEqual(Object.keys(actual).sort(), Object.keys(expected).sort(), path);
    for (const key of Object.keys(expected)) compare(actual[key], expected[key], `${path}.${key}`, delivery);
    return;
  }
  if (Number.isFinite(actual) && Number.isFinite(expected) &&
      /\.(observations|positions|joints)\.|_(mm|n|mm_s|m_s|rad_s|deg|n_in_transit)$/.test(path) &&
      !path.endsWith('_pairs_complete')) {
    // With a free yaw hinge even tiny differences in trigonometry accumulate.
    // Allow 10 nm in translation and 1e-7 in angles or rotation components.
    // These are host comparisons only. The Rust contact gates stay identical.
    let tolerance = 1e-8 * Math.max(1, Math.abs(expected));
    if (delivery && path.endsWith('_mm')) tolerance = 1e-5;
    if (delivery && /(_deg|:rotation_[0-8])$/.test(path)) tolerance = 1e-7;
    assert(Math.abs(actual - expected) <= tolerance,
      `${path}: WASM ${actual}, native ${expected}`);
    return;
  }
  assert.equal(actual, expected, path);
}

function inputs(dir) {
  return new Map(readdirSync(dir).map(name => [name, readFileSync(join(dir, name))]));
}

const open = (files, pkg = 'machine-package.json') =>
  openRuntime(files, pkg, 'task.json', { module_or_path: wasm });

// Reuse native's mutated inputs. An unrelated digest or schema rejection
// must not pass for an invalid physical binding.
async function rejectInvalid(dir, files, delivery, rounds) {
  for (const name of files.keys()) {
    if (/^invalid-.*\.json$/.test(name)) await assert.rejects(open(files, name), /transfer contact.*move9/);
  }
  const invalid = rounds ? [
    ['wrong-finger', /reload finger/],
    ['reused-stock', /reload carton/],
    ['wrong-comb', /reload comb/],
    ['short-bed', /reload bed capacity/],
    ['missing-stock', /MANIFEST/],
    ['forward-only', /cannot reverse/],
  ] : delivery ? [
    ['swapped-steering', /delivery steering/],
    ['shared-bed', /delivery bed/],
    ['wrong-face', /delivery pusher/],
    ['shared-slide', /delivery pusher/],
    ['missing-bay', /delivery bay/],
    ['virtual', /MANIFEST/],
  ] : [
    ['swapped-tires', /driven tire/],
    ['wrong-pusher', /matching pusher/],
    ['wrong-payload', /free payload/],
    ['wrong-driver', /matching pusher/],
    ['virtual', /MANIFEST/],
  ];
  for (const [fault, message] of invalid) {
    await assert.rejects(open(inputs(join(dir, fault))), message, fault);
  }
}

async function replay(trial) {
  const dir = join(root, trial);
  const files = inputs(join(dir, 'line'));
  const spec = JSON.parse(files.get('configuration.json')).truck_dispatch;
  const delivery = !!spec.delivery, rounds = !!spec.round_trips;
  const { engine_version, host, wall_seconds, ...native } = JSON.parse(readFileSync(join(dir, 'report.json')));
  assert.equal(host, 'native-rust');
  assert.equal(engine_version, '4.1.0');
  assert(native.factory?.ledger && native.truck_dispatch?.events && native.receipts, trial);
  const sim = await open(files);
  try {
    assert.equal(sim.engineVersion, engine_version);
    sim.start();
    const cancel = trial === 'cancel' || trial.startsWith('cancel-');
    // The runtime stops its own clock on completion. Leave enough headroom
    // for a lane recovery, a full drive and the braking timeout.
    const stop = rounds ? (cancel ? 24000 : 150000) : cancel ? (delivery ? 15800 : 2400) : 32000;
    let previous = [], clock = 0;
    for (let ms = 0; ms < stop; ms += 20) {
      try {
        sim.advance(0.02);
      } catch (error) {
        if (native.status !== 'faulted' || error.message !== native.error) throw error;
        assert.equal(sim.snapshot().status, 'faulted', trial);
        break;
      }
      if (rounds && (ms+20)%2000 === 0) {
        // Earlier receipts must survive later trips intact on one monotone clock.
        const snap = sim.snapshot(), f = snap.factory;
        assert(f.tick > clock && Math.abs(f.tick - snap.feedback.time_s*1000)<1e-5);
        const events = f.ledger.history.events;
        assert.deepEqual(events.slice(0,previous.length),previous);
        assert.deepEqual(events,native.factory.ledger.history.events.slice(0,events.length));
        assert.deepEqual(f.ledger.history.initial,native.factory.ledger.history.initial);
        previous = events;
        clock = f.tick;
        if (snap.status === 'completed') break;
      }
    }
    if (cancel) sim.cancel();
    const web = sim.snapshot();
    writeFileSync(join(dir, 'wasm.json'), JSON.stringify(web));
    assert.deepEqual(web.factory, native.factory, `${trial}.factory`);
    compare(web, native, trial, delivery);
    console.log(trial, web.status, web.truck_dispatch.phase, web.factory.tick, 'ms, native/WASM agree');
  } finally {
    sim.dispose();
  }
  if (trial === 'open-1' || trial === 'open') await rejectInvalid(dir, files, delivery, rounds);
}

const trials = readdirSync(root, { withFileTypes: true }).filter(entry => entry.isDirectory());
assert(trials.length, 'No native truck trials');
for (const trial of trials) await replay(trial.name);
