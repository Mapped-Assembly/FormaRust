// Run with node --experimental-vm-modules from the repository root.
import assert from "node:assert/strict";
import {execFileSync} from "node:child_process";
import {readFileSync} from "node:fs";
import {createContext, SourceTextModule, runInContext} from "node:vm";
import {chromium} from "playwright";

const read = path => readFileSync(path, "utf8");
const document = read("fixtures/room-table.oi.json");
const [command] = JSON.parse(read("fixtures/edit-commands.json"));
const id = command.scene_id;
const probe = (operation, extra={}) => ({schema_id:"forma.capability-request/1", operation, ...extra});
const cases = [
  ["negotiate", probe("scene.apply")],
  ["apply", command],
  ["negotiate", probe("scene.unknown"), "UNSUPPORTED_OPERATION"],
  ["negotiate", probe("asset.publish"), "SERVICE_DISCONNECTED"],
  ["negotiate", probe("physics.interactive"), "ADAPTER_UNAVAILABLE"],
  ["negotiate", probe("scene.apply",{schema_id:"future"}), "SCHEMA"],
  ["apply", {...command,command_id:"schema",schema_version:"future"}, "SCHEMA"],
  ["apply", {...command,command_id:"stale"}, "REVISION_CONFLICT"],
  ["apply", {...command,expected_scene_revision:1}, "COMMAND_ID_REUSED"],
  ["apply", {...command,command_id:"unknown",expected_scene_revision:1,action:{operation:"unknown"}}, "COMMAND_DECODE"],
  ["apply", command],
];
const requests = cases.flatMap(([op, value]) => [
  {op:"snapshot"}, {op:"capabilities"}, {op,input:JSON.stringify(value)}, {op:"snapshot"}, {op:"capabilities"}
]);
const input = {id,document,requests,command,narrow:JSON.stringify(probe("scene.apply"))};

// Self-contained consumer. No engine, SDK, file access, network or child processes.
function consume({id,document,requests,command,narrow}) {
  const host = JSON.parse(api.hostCapabilities());
  const probe = JSON.parse(api.negotiate(narrow));
  if (!api.Scene) {
    if (api.hostCapabilities()!==JSON.stringify(host)) throw Error("Advisory profile changed");
    return {host,probe};
  }
  const editor = new api.Scene(document,id);
  try {
    const trace = requests.map(({op,input}) => {
      if (op==="snapshot") return JSON.parse(editor.snapshot());
      if (op==="capabilities") {
        const report=JSON.parse(editor.hostCapabilities());
        if (JSON.stringify(report.scene.capabilities)!==JSON.stringify(
            JSON.parse(editor.capabilities()),Object.keys(report.scene.capabilities).sort()))
          throw Error("Scoped editor capabilities differ");
        return report;
      }
      return JSON.parse(op==="apply" ? editor.applyChecked(input) : editor.negotiate(input));
    });
    const before=editor.snapshot();
    let rejected=false;
    try { editor.apply(JSON.stringify({ ...command,command_id:"legacy" })); }
    catch (error) {
      rejected=error instanceof Error && error.message.startsWith("REVISION_CONFLICT at ") &&
        error.code==="REVISION_CONFLICT" && error.path==="expected_scene_revision" && !!error.details;
    }
    if (!rejected || before!==editor.snapshot()) throw Error("Legacy error or state changed");
    return {host,probe,trace};
  } finally { editor.free(); }
}

async function headless(js,bytes) {
  const context=createContext({TextEncoder,TextDecoder,bytes,input});
  const mod=new SourceTextModule(js,{context});
  await mod.link(() => {throw Error("Unexpected dependency");});
  await mod.evaluate();
  context.api=mod.namespace;
  return JSON.parse(runInContext(`api.initSync({module:bytes}); JSON.stringify((${consume})(input))`,context));
}

async function offline(browser,js,bytes) {
  const context=await browser.newContext({serviceWorkers:"block"});
  try {
    const page=await context.newPage();
    const origin="https://fixture.invalid";
    await context.route("**/*", route => {
      switch(route.request().url()) {
        case origin+"/": return route.fulfill({contentType:"text/html",body:"<body/>"});
        case origin+"/binding.js": return route.fulfill({contentType:"text/javascript",body:js});
        case origin+"/binding.wasm": return route.fulfill({contentType:"application/wasm",body:bytes});
        default: return route.abort();
      }
    });
    await page.goto(origin);
    await page.evaluate(async () => {
      globalThis.api=await import("/binding.js");
      await api.default({module_or_path:"/binding.wasm"});
    });
    await context.unrouteAll();
    await context.setOffline(true);
    assert.equal(await page.evaluate(()=>navigator.onLine),false);
    const attempted=[];
    page.on("request",r=>attempted.push(r.url()));
    const result=await page.evaluate(consume,input);
    assert.deepEqual(attempted,[]);
    return result;
  } finally { await context.close(); }
}

function native(binary) {
  const run=(op,input="")=>execFileSync(binary,[op],{input,encoding:"utf8"});
  return {
    host:JSON.parse(run("capabilities")),
    probe:JSON.parse(run("negotiate",input.narrow)),
    trace:run("scene-session",[{id,document},...requests].map(x=>JSON.stringify(x)).join("\n")+"\n")
      .trim().split("\n").map(JSON.parse)
  };
}

function rejection(result,code) {
  assert.equal(result.ok,false);
  assert.equal(result.error.code,code);
  assert.ok(result.error.path && result.error.message && result.error.details);
}

const results={};
let control;
function verify(label,profile,{host,probe,trace}) {
  assert.equal(host.schema_id,"forma.host-capabilities/1");
  assert.equal(host.profile,profile);
  assert.equal(host.protocol_version,"1");
  assert.ok(host.version);
  results[label]={host,rejections:[]};
  if (profile==="advisory") {
    assert.deepEqual(Object.keys(host.operations).sort(),["evaluateEco","planProduction"]);
    rejection(probe,"UNSUPPORTED_OPERATION");
    results[label].rejections.push(probe.error);
    return;
  }
  assert.equal(probe.ok,true);
  assert.equal(host.operations["physics.interactive"].available,profile==="native-mujoco");
  assert.equal(host.operations.factory.kind,"virtual_execution");
  assert.equal(trace.length,requests.length);
  for (const [i,[op,value,code]] of cases.entries()) {
    const [before,scope,result,after,next]=trace.slice(i*5);
    assert.equal(scope.scene.revision,before.revision);
    assert.equal(scope.scene.capabilities.physical_geometry_edits,false);
    assert.equal(scope.scene.id,id);
    if (i!==1) {
      assert.deepEqual(after,before);
      assert.deepEqual(next,scope);
    }
    if (code && !(profile==="native-mujoco" && value.operation==="physics.interactive")) {
      rejection(result,code);
      results[label].rejections.push(result.error);
    } else {
      assert.equal(result.ok,true);
      if (op==="apply") {
        assert.equal(after.revision,1);
        assert.deepEqual(result.receipt,trace[7].receipt);
      }
    }
  }
  assert.equal(trace[0].revision,0);
  assert.equal(trace[8].revision,1);
  control ??= trace[8];
  assert.deepEqual(trace.at(-2),control);
  results[label].revision=control.revision;
}

verify("default","native",native("target/forma-default"));
verify("mujoco","native-mujoco",native("target/debug/forma-service"));
const browser=await chromium.launch({executablePath:process.env.CHROME_PATH || undefined});
try {
  for(const profile of ["wasm","advisory"]) {
    const root="bindings/browser/";
    const entries=JSON.parse(read(root+"package.json")).exports;
    const entry=profile==="wasm" ? "./scene" : "./advisory";
    const js=read(root+entries[entry].import),bytes=readFileSync(root+entries[entry+".wasm"]);
    const node=await headless(js,bytes);
    const web=await offline(browser,js,bytes);
    assert.deepEqual(web,node);
    verify("node-"+profile,profile,node);
    verify("browser-"+profile,profile,web);
  }
  console.log(JSON.stringify({chromium:browser.version(),results},null,2));
} finally { await browser.close(); }
