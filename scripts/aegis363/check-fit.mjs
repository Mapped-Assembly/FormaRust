// Exercise the generated web bindings without a renderer, engine or network.
import assert from "node:assert/strict";
import {readFileSync} from "node:fs";
import {initSync, Scene, surface_revision} from "../../bindings/browser/pkg/forma_wasm.js";

initSync({module: readFileSync("bindings/browser/pkg/forma_wasm_bg.wasm")});
const doc = JSON.parse(readFileSync("fixtures/non-penetration/mount.json", "utf8"));
const policy = doc.non_penetration;
const rule = policy.rules[0];
for (const [i, selector] of [rule.a, rule.b].entries()) {
  assert.equal(surface_revision(JSON.stringify(policy.surfaces[i])), selector.revision);
}
const open = () => new Scene(JSON.stringify(doc), doc.id);
const scene = open();
const fit = JSON.parse(scene.non_penetration_report());
assert.equal(fit.path_verified, false);
assert.equal(fit.pairs[0].closest.gap_mm, 2);

const start = scene.snapshot();
const plate = doc.instances[1];
plate.transform.translation_m[2] = 0.001;
function blocked(error) {
  assert.equal(error.code, "NON_PENETRATION");
  assert.equal(error.details.rule_id, rule.id);
  assert.equal(error.details.a_feature, "seat");
  assert.equal(error.details.b_feature, "pad");
  assert.equal(error.details.gap_mm, 0);
  return true;
}
const apply = (revision, action) => scene.apply(JSON.stringify({
  schema_version: "0.1.0", scene_id: doc.id, expected_scene_revision: revision,
  command_id: "edit-" + revision, action,
}));
const seat = {operation: "set_instance_transform", instance_id: plate.id, transform: plate.transform};
assert.throws(open, blocked);
assert.throws(() => apply(0, seat), blocked);
assert.equal(scene.snapshot(), start);
apply(0, {operation: "set_non_penetration_phase", phase: "locked"});
apply(1, seat);
const restored = new Scene(scene.snapshot(), doc.id);
const contact = JSON.parse(restored.non_penetration_report()).pairs[0].closest;
assert.equal(contact.contact_allowed, true);
assert.equal(contact.gap_mm, 0);
restored.free();
scene.free();
console.log("Static fit, blocked edit, scoped contact and reload passed in WASM");

// Exercise one continuous request through the same binding as the viewer.
// The support function below is independent of the triangle verifier.
const trial = JSON.parse(readFileSync("fixtures/non-penetration/rotating-plate.json", "utf8"));
const motion = JSON.stringify(trial.request);
const controls = [0, 7.5, 15];
const offsets = [...controls, ...Array.from({length: 36}, (_, i) => -6.25 + i * 0.5)];
for (const offset of offsets) {
  trial.scene.instances[1].transform.translation_m[0] = offset / 1000;
  const editor = new Scene(JSON.stringify(trial.scene), trial.scene.id);
  const initial = editor.snapshot();
  const report = JSON.parse(editor.verify_sweep(motion));
  const theta = u => (u - 0.5) * Math.PI / 3;
  const gap = u => 295 + offset - 300 * Math.cos(theta(u)) - 20 * Math.abs(Math.sin(theta(u)));
  for (const u of [0, 0.217, 0.5, 0.73, 1]) {
    const pose = JSON.parse(editor.sample_sweep(motion, u)).instances[0].transform;
    assert.ok(Math.abs(pose.rotation_xyz_deg[2] * Math.PI / 180 - theta(u)) < 1e-12);
  }
  const radius = Math.hypot(300, 20);
  const clear = 295 + offset - radius > 2;
  if (clear) {
    assert.equal(report.decision, "verified");
    assert.equal(report.safe_fraction, 1);
    assert.equal(report.bracket, null);
  } else {
    assert.equal(report.decision, "blocked");
    const [lo, hi] = report.bracket;
    assert.equal(report.safe_fraction, lo);
    assert.ok(0 < lo && lo < hi && hi - lo <= 1e-5);
    const first = 0.5 - (Math.atan2(20, 300) + Math.acos((293 + offset) / radius)) / (Math.PI / 3);
    assert.ok(lo <= first && first <= hi);
    assert.ok(gap(lo) >= 2 && gap(hi) < 2);
    assert.equal(report.witness.a_feature, "arm");
    assert.equal(report.witness.b_feature, "plate");
  }
  assert.equal(report.path_verified, clear);
  assert.equal(editor.snapshot(), initial);
  editor.free();
  if (controls.includes(offset)) console.log("WASM sweep", offset, report.decision, report.safe_fraction, report.bracket);
}
console.log("WASM matched the continuous support oracle at", offsets.length, "plate positions");

// Runtime preview and publication share the same proof. Withdraw the plate
// independently and resume the same arm without reopening the scene.
trial.scene.instances[1].transform.translation_m[0] = 0;
const live = new Scene(JSON.stringify(trial.scene), trial.scene.id);
try {
  const original = live.snapshot();
  const preview = JSON.parse(live.preview_motion(motion));
  assert.equal(live.snapshot(), original);
  assert.equal(preview.sweep.decision, "blocked");
  assert.equal(preview.recheck.path_verified, true);
  assert.ok(preview.accepted_fraction > 0 && preview.accepted_fraction <= 0.2203326066435);
  assert.deepEqual(JSON.parse(live.advance_motion(motion)), preview);
  const held = JSON.parse(live.snapshot());
  assert.equal(held.instances[0].transform.rotation_xyz_deg[2], -30 + 60 * preview.accepted_fraction);
  assert.throws(() => live.advance_motion(motion), {code: "NON_PENETRATION_STALE"});
  const target = JSON.parse(motion);
  target.scene_revision = held.revision;
  assert.equal(JSON.parse(live.advance_motion(JSON.stringify(target))).accepted_fraction, 0);
  assert.deepEqual(JSON.parse(live.snapshot()), held);
  const withdrawal = {
    scene_revision: held.revision, interpolation: "linear_xyz",
    frames: [{id: held.instances[1].id, end: {translation_m: [0.015, 0, 0], rotation_xyz_deg: [0, 0, 0]}}],
  };
  const cleared = JSON.parse(live.advance_motion(JSON.stringify(withdrawal)));
  assert.equal(cleared.accepted_fraction, 1);
  target.scene_revision = cleared.resulting_revision;
  assert.equal(JSON.parse(live.advance_motion(JSON.stringify(target))).accepted_fraction, 1);
  assert.equal(JSON.parse(live.snapshot()).instances[0].transform.rotation_xyz_deg[2], 30);
} finally {
  live.free();
}
console.log("WASM stopped at the rechecked pose and resumed after plate withdrawal");
