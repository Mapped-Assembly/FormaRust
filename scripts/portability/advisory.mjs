// Host I/O stays in the test harness. Only the generated entry runs in each sandbox.
import assert from "node:assert/strict";
import {readFileSync} from "node:fs";
import {createContext, runInContext, SourceTextModule} from "node:vm";
import {chromium} from "playwright";

const requests = JSON.parse(readFileSync(0, "utf8"));
const read = path => readFileSync(new URL("../../bindings/browser/" + path, import.meta.url));
const {exports: entries} = JSON.parse(read("package.json"));
const js = read(entries["./advisory"].import);
const wasm = read(entries["./advisory.wasm"]);

function probe(requests) {
  const api = globalThis.advisory;
  const tracer = JSON.parse(requests.find(req => req.name === "tracer").input);
  return {
    capabilities: api.capabilities(),
    exports: Object.keys(api).sort(),
    malformed: api.planProduction("{"),
    unexpected: api.evaluateEco(JSON.stringify({...tracer, write: true})),
    replies: requests.map(({operation, input}) => api[operation](input)),
  };
}

function check(report) {
  const caps = JSON.parse(report.capabilities);
  assert.equal(caps.schema_id, "forma.advisory-capabilities/1");
  assert.equal(caps.protocol_version, "1");
  assert.equal(caps.eco.schema_id, "forma.eco/1");
  assert.deepEqual(caps.eco.models, ["water_budget", "conservative_tracer", "moisture_retention"]);
  assert.equal(caps.eco.persistent_environment_state, false);
  assert.deepEqual(caps.local, ["planProduction", "evaluateEco"]);
  assert.deepEqual([...report.exports], [...caps.local, "capabilities", "hostCapabilities", "negotiate", "default", "initSync"].sort());
  for (const key of ["virtual_execution", "connected", "measured_physics"]) {
    assert.equal(caps[key], false);
  }
  for (const reply of [report.malformed, report.unexpected]) {
    const {error} = JSON.parse(reply);
    assert.equal(error.code, "DECODE");
    assert.equal(error.path, "$");
  }
  return report.replies;
}

async function headless() {
  // No DOM, fetch, process, filesystem, require or dependency resolver in this realm.
  const context = createContext({TextEncoder, TextDecoder, wasm, requests});
  const entry = new SourceTextModule(js.toString(), {context});
  await entry.link(specifier => { throw Error("Unexpected advisory import " + specifier); });
  await entry.evaluate();
  context.advisory = entry.namespace;
  runInContext("advisory.initSync({module: wasm})", context);
  return runInContext(`(${probe})(requests)`, context);
}

async function offline(browser) {
  const context = await browser.newContext({serviceWorkers: "block"});
  const page = await context.newPage();
  const origin = "https://fixture.invalid";
  const assets = new Map([
    [origin + "/", ["text/html", "<body/>"]],
    [origin + "/forma_advisory.js", ["text/javascript", js]],
    [origin + "/forma_advisory_bg.wasm", ["application/wasm", wasm]],
  ]);
  const seen = [];
  page.on("request", request => seen.push(request.url()));
  await context.route("**/*", route => {
    const asset = assets.get(route.request().url());
    return asset ? route.fulfill({contentType: asset[0], body: asset[1]}) : route.abort();
  });
  await page.goto(origin);
  await page.evaluate(async () => {
    globalThis.advisory = await import("/forma_advisory.js");
    await advisory.default();
  });
  await context.unrouteAll();
  await context.setOffline(true);
  assert.equal(await page.evaluate(() => navigator.onLine), false);
  const report = await page.evaluate(probe, requests);
  assert.deepEqual(seen, [...assets.keys()]);
  return report;
}

const node = await headless();
const browser = await chromium.launch({executablePath: process.env.CHROME_PATH || undefined});
try {
  const web = await offline(browser);
  assert.equal(node.capabilities, web.capabilities);
  // Uncompressed response bodies, excluding the test page. The full binding alone
  // is a conservative baseline since this omits its separate MuJoCo assets.
  const bytes = {
    advisory: js.length + wasm.length,
    execution: read("pkg/forma_wasm.js").length + read("pkg/forma_wasm_bg.wasm").length,
  };
  assert.ok(bytes.advisory < bytes.execution, "advisory entry must stay smaller than execution");
  console.log(JSON.stringify({node: check(node), chromium: check(web), bytes}));
} finally {
  await browser.close();
}
