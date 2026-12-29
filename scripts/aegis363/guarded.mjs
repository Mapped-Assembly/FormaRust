// Real MuJoCo integration with a protected scene and a removable obstacle.
import assert from "node:assert/strict";
import {readFileSync, readdirSync} from "node:fs";
import {openGuardedRuntime, openRuntime} from "../../bindings/browser/index.js";

const folder = "fixtures/runtime-slide";
const files = new Map(readdirSync(folder).map(name => [name, readFileSync(`${folder}/${name}`)]));
const guard = JSON.parse(readFileSync("fixtures/non-penetration/guarded-slide.json", "utf8"));
const wasm = {module_or_path: readFileSync("bindings/browser/pkg/forma_wasm_bg.wasm")};

// Compare every integration word, including velocities, warm start and controls.
function integration(runtime) {
  const {spec, values} = runtime.integrationState();
  assert.equal(spec, 32767);
  assert.ok(values.every(Number.isFinite));
  return Buffer.from(Float64Array.from(values).buffer);
}

// A fresh engine must recover the same scheduler, solver state and next decision.
async function checkRestart(source) {
  const before = source.snapshot();
  const bytes = integration(source);
  const saved = source.checkpoint();
  assert.equal(typeof saved, "string");
  const fresh = await openGuardedRuntime(files, guard, wasm);
  try {
    const initial = fresh.snapshot();
    const initialBytes = integration(fresh);
    assert.throws(() => fresh.restore(saved.slice(0, -1)));
    assert.deepEqual(fresh.snapshot(), initial);
    assert.deepEqual(integration(fresh), initialBytes);
    fresh.restore(saved);
    assert.throws(() => fresh.restore(saved));
    assert.deepEqual(fresh.snapshot(), before);
    assert.deepEqual(integration(fresh), bytes);
    assert.equal(fresh.checkpoint(), saved);
    const preview = source.preview();
    assert.deepEqual(fresh.preview(), preview);
    assert.deepEqual(fresh.tick(), {...preview, committed: preview.accepted});
    assert.deepEqual(source.snapshot(), before);
    assert.deepEqual(integration(source), bytes);
  } finally {
    fresh.dispose();
  }
  return saved;
}

await assert.rejects(openGuardedRuntime(files, undefined, wasm));
const guarded = await openGuardedRuntime(files, guard, wasm);
let midSweep;
try {
  assert.equal(guarded.advance, undefined);
  assert.throws(() => guarded.checkpoint());
  let accepted = 0;
  for (;;) {
    assert.ok(accepted < 1500, "Expected the plate to stop the slide");
    const before = guarded.snapshot();
    assert.equal(before.accepted_tick, accepted);
    const state = integration(guarded);
    const preview = guarded.preview();
    assert.equal(preview.committed, false);
    assert.deepEqual(guarded.snapshot(), before);
    assert.deepEqual(integration(guarded), state);
    const report = guarded.tick();
    assert.deepEqual(report, {...preview, committed: preview.accepted});
    assert.equal(report.start_tick, accepted);
    assert.equal(report.resulting_tick, accepted + Number(report.accepted));
    if (report.accepted) {
      assert.equal(report.sweep.decision, "verified");
      accepted++;
      if (accepted === 37) midSweep = await checkRestart(guarded);
      continue;
    }
    assert.equal(report.sweep.decision, "blocked");
    assert.equal(report.sweep.rule_id, guard.scene.non_penetration.rules[0].id);
    assert.deepEqual(report.sweep.surface_ids, ["base-shell", "plate-shell"]);
    assert.equal(report.resulting_revision, before.scene.revision);
    // The 10 mm triangle must stay 2 mm plus two half-thicknesses from X=25 mm.
    const x = before.execution.feedback.positions.slide;
    assert.ok(x > 11 && x <= 12, `Stopped at ${x} mm`);
    assert.equal(before.execution.feedback.observations.max_penetration_mm, 0);
    assert.equal(before.execution.receipts.length, 0);
    assert.equal(before.execution.status, "running");
    assert.deepEqual(guarded.tick(), report);
    await checkRestart(guarded);
    assert.deepEqual(guarded.snapshot(), before);
    assert.deepEqual(integration(guarded), state);

    const withdrawal = {
      scene_revision: before.scene.revision,
      interpolation: "linear_xyz",
      frames: [{id: "plate", end: {translation_m: [0.075, 0, 0], rotation_xyz_deg: [0, 0, 0]}}],
    };
    const bypass = {...withdrawal, frames: [{...withdrawal.frames[0], id: "base"}]};
    assert.throws(() => guarded.moveObstacle(bypass), {code: "NON_PENETRATION_BINDING"});
    assert.deepEqual(guarded.snapshot(), before);
    const moved = guarded.moveObstacle(withdrawal);
    assert.equal(moved.accepted_fraction, 1);
    assert.equal(moved.sweep.decision, "verified");
    assert.throws(() => guarded.moveObstacle(withdrawal), {code: "NON_PENETRATION_STALE"});
    assert.deepEqual(guarded.snapshot().execution, before.execution);
    assert.deepEqual(integration(guarded), state);
    assert.equal(guarded.snapshot().accepted_tick, accepted);
    await checkRestart(guarded);
    const retry = guarded.preview();
    assert.equal(retry.accepted, true);
    assert.deepEqual(integration(guarded), state);
    assert.deepEqual(guarded.tick(), {...retry, committed: true});
    accepted++;
    break;
  }
  while (guarded.snapshot().execution.status === "running") {
    assert.ok(accepted < 1500, "Task failed to finish after withdrawal");
    assert.equal(guarded.tick().committed, true);
    accepted++;
    if (accepted === 310) await checkRestart(guarded);
  }
  assert.throws(() => guarded.checkpoint());
  const {execution} = guarded.snapshot();
  assert.equal(execution.status, "completed");
  assert.equal(execution.receipts.length, 1);
  assert.ok(Math.abs(execution.feedback.positions.slide - 40) < 0.1);
  // The interrupted task must match an uninterrupted run at the same tick.
  const reference = await openRuntime(files, "machine-package.json", "task.json", wasm);
  try {
    reference.start();
    for (let i = 0; i < accepted; ++i) reference.advance(0.002);
    assert.deepEqual(execution, reference.snapshot());
    assert.deepEqual(integration(guarded), integration(reference));
  } finally {
    reference.dispose();
  }
  console.log(`Guarded MuJoCo slide resumed and matched uninterrupted execution at tick ${accepted}`);
} finally {
  guarded.dispose();
}

// The initial gap can be proven by bounds alone. The first tick requiring
// triangle queries must stall if there is no budget for the narrow phase.
const limited = await openGuardedRuntime(files, {...guard, max_queries: 0}, wasm);
try {
  // Even a valid save must not override a different deterministic work limit.
  assert.equal(typeof midSweep, "string");
  const initial = limited.snapshot();
  const bytes = integration(limited);
  assert.throws(() => limited.restore(midSweep));
  assert.deepEqual(limited.snapshot(), initial);
  assert.deepEqual(integration(limited), bytes);
  for (let i = 0; ; i++) {
    assert.ok(i < 1500, "Expected the narrow phase to exhaust its budget");
    const before = limited.snapshot();
    const state = integration(limited);
    const result = limited.tick();
    if (result.committed) continue;
    assert.equal(result.accepted, false);
    assert.equal(result.sweep.decision, "unresolved");
    assert.equal(result.sweep.safe_fraction, 0);
    assert.deepEqual(limited.snapshot(), before);
    assert.deepEqual(integration(limited), state);
    break;
  }
} finally {
  limited.dispose();
}
