// Cross-check the generated native evidence against the installed scene binding.
// Exercise a full intervention on the same live editor for both naming schemes.
import assert from "node:assert/strict";
import {createHash} from "node:crypto";
import {readFileSync, writeFileSync} from "node:fs";
import {join} from "node:path";
import {initSync, Scene} from "../../bindings/browser/pkg/forma_wasm.js";

initSync({module: readFileSync(new URL("../../bindings/browser/pkg/forma_wasm_bg.wasm", import.meta.url))});
const directory = process.argv[2];
const read = name => readFileSync(join(directory, name + ".json"));
const evidence = JSON.parse(read("evidence"));
const recovery = {};

// Renaming and reversing the input tables may change IDs only. Compare the
// full native reports, including work counts, witness indices and coordinates.
for (const suffix of ["", "-clear", "-unresolved"]) {
  const expected = structuredClone(evidence["panel" + suffix].sweep);
  const {ids, sweep} = evidence["panel-renamed" + suffix];
  if (expected.rule_id) {
    expected.rule_id = expected.rule_id.split("--").map(key => ids[key]).join("--");
    expected.surface_ids = expected.surface_ids.map(key => ids[key]).sort();
  }
  if (expected.witness) {
    for (const key of ["a_feature", "b_feature"]) expected.witness[key] = ids[expected.witness[key]];
  }
  assert.deepEqual(sweep, expected);
}

function input(name) {
  const bytes = read(name);
  assert.equal(createHash("sha256").update(bytes).digest("hex"), evidence[name].sha256);
  return JSON.parse(bytes);
}

function run(name) {
  const {scene, request} = input(name);
  const {ids, sweep} = evidence[name];
  const part = (state, id) => state.instances.find(p => p.id === ids[id]);
  const command = JSON.stringify(request);
  const live = new Scene(JSON.stringify(scene), scene.id);
  try {
    const start = live.snapshot();
    const preview = JSON.parse(live.preview_motion(command));
    assert.deepEqual(preview.sweep, sweep);
    assert.equal(live.snapshot(), start);
    if (sweep.decision === "blocked") {
      // The destination alone fits. The intermediate collision is genuine.
      const end = new Scene(live.sample_sweep(command, 1), scene.id);
      end.free();
      assert.throws(() => new Scene(live.sample_sweep(command, 0.5), scene.id),
        error => error.code === "NON_PENETRATION" && error.details.rule_id === sweep.rule_id);
    }
    assert.deepEqual(JSON.parse(live.advance_motion(command)), preview);
    if (sweep.decision === "unresolved") {
      assert.equal(preview.accepted_fraction, 0);
      assert.equal(live.snapshot(), start);
      return;
    }
    if (sweep.decision === "verified") {
      assert.equal(preview.accepted_fraction, 1);
      assert.deepEqual(part(JSON.parse(live.snapshot()), "carriage").transform, request.frames[0].end);
      return;
    }
    assert.equal(preview.accepted_fraction, sweep.safe_fraction);
    assert.equal(preview.recheck.path_verified, true);
    const held = JSON.parse(live.snapshot());
    const {pairs} = JSON.parse(live.non_penetration_report());
    assert.equal(pairs.length, 42);
    const gap = pairs.find(p => p.rule.id === sweep.rule_id).closest.gap_mm;
    assert.ok(gap >= 2 && Math.abs(gap - (230 - 760 * preview.accepted_fraction)) < 1e-7);
    const advance = frames => JSON.parse(live.advance_motion(JSON.stringify({
      interpolation: request.interpolation, scene_revision: JSON.parse(live.snapshot()).revision, frames,
    })));
    assert.equal(advance(request.frames).accepted_fraction, 0);
    assert.deepEqual(JSON.parse(live.snapshot()), held);

    const stop = part(input(name + "-clear").scene, "fixture");
    const withdrawal = advance([{id: stop.id, end: stop.transform}]);
    assert.equal(withdrawal.accepted_fraction, 1);
    const cleared = JSON.parse(live.snapshot());
    assert.deepEqual(part(cleared, "carriage"), part(held, "carriage"));
    const continuation = advance(request.frames);
    assert.equal(continuation.accepted_fraction, 1);
    const finish = JSON.parse(live.snapshot());
    assert.equal(finish.revision, scene.revision + 3);
    assert.deepEqual(part(finish, "carriage").transform, request.frames[0].end);
    // All local attachments and physical pins survive, including the held panel.
    for (const item of held.instances) {
      if (item.id !== ids.fixture && item.id !== ids.carriage)
        assert.deepEqual(finish.instances.find(i => i.id === item.id), item);
    }
    assert.deepEqual(finish.non_penetration, held.non_penetration);
    recovery[name] = {gap_mm: gap, preview, withdrawal, continuation};
  } finally {
    live.free();
  }
}

for (const name of ["panel", "panel-renamed"]) {
  for (const suffix of ["", "-clear", "-unresolved"]) run(name + suffix);
  console.log(name, "native and WASM agree on all three decisions, held gap (mm)", recovery[name].gap_mm);
}
assert.equal(recovery.panel.gap_mm, recovery["panel-renamed"].gap_mm);
assert.deepEqual(recovery.panel.withdrawal, recovery["panel-renamed"].withdrawal);
assert.deepEqual(recovery.panel.continuation, recovery["panel-renamed"].continuation);
writeFileSync(join(directory, "recovery.json"), JSON.stringify(recovery, null, 2) + "\n");
