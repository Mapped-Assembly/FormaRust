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
