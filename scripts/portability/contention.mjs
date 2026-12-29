// Run the same commands through the CLI, a fresh DOM-free WASM consumer and file-only Studio.
import assert from "node:assert/strict";
import {execFile} from "node:child_process";
import {mkdtempSync, readFileSync, renameSync, rmSync, writeFileSync} from "node:fs";
import {tmpdir} from "node:os";
import {join, resolve} from "node:path";
import {pathToFileURL} from "node:url";
import {promisify} from "node:util";
import {createContext, runInContext, SourceTextModule} from "node:vm";
import {chromium} from "playwright";

const root = mkdtempSync(join(tmpdir(), "forma-inventory-"));
const manifest = JSON.parse(readFileSync("fixtures/factory/inventory/contention.json"));
const open = {open:manifest};
const [east,west] = manifest.machines;
const amount = quantity => ({material:"steel",unit:"mg",quantity});
const reserve = (lot,qty,tool=null) => ({kind:"reserve",lot,amount:amount(qty),tool});
const release = reservation => ({kind:"release",reservation});
const commit = (reservation,qty,product,remainder=null) =>
  ({kind:"commit",reservation,used:amount(qty),product,remainder});
const command = (operation,owner,expected_revision,action,tick=17+expected_revision) =>
  ({apply:{operation,owner,expected_revision,action,tick}});
const claim = command("a",east,0,reserve("blank",1000,"clamp"));
const rival = command("b",west,0,reserve("blank",1000,"clamp"));
const cut = command("cut",east,1,commit("a",600,"plate","offcut"));
const quantity = (state,id) => state.lots[id].quantity;

function native(slot) {
  const run = promisify(execFile);
  return {
    async send(request) {
      const child = run(resolve("target/forma-default"),["inventory",join(root,slot)]);
      child.child.stdin.end(JSON.stringify(request));
      return JSON.parse((await child).stdout);
    },
    async restart() {}, // Every command already starts a fresh process.
  };
}

async function nodeHost(slot) {
  const path = join(root,slot+".json");
  let inventory;
  async function restart() {
    const context = createContext({TextEncoder,TextDecoder});
    const binding = new SourceTextModule(readFileSync("bindings/browser/pkg/forma_wasm.js","utf8"),{context});
    await binding.link(() => { throw Error("Unexpected dependency"); });
    await binding.evaluate();
    context.bytes = readFileSync("bindings/browser/pkg/forma_wasm_bg.wasm");
    context.initSync = binding.namespace.initSync;
    runInContext("initSync({module:bytes})",context);
    inventory = binding.namespace.inventory;
  }
  await restart();
  return {
    restart,
    async send(request) {
      // One synchronous writer. The VM receives only JSON text, including after restart.
      let saved = "";
      try { saved = readFileSync(path,"utf8"); }
      catch (error) { if (error.code!=="ENOENT") throw error; }
      const {checkpoint,...reply} = JSON.parse(inventory(saved,JSON.stringify(request)));
      if (checkpoint!==undefined) {
        writeFileSync(path+".tmp",checkpoint,{flush:true});
        renameSync(path+".tmp",path);
      }
      return reply;
    },
  };
}

async function studio(context,slot) {
  let page;
  async function restart() {
    await page?.close();
    page = await context.newPage();
    await page.goto(pathToFileURL(resolve("target/agent-studio.html")).href);
    await page.waitForFunction(()=>typeof globalThis.formaInventory==="function");
    assert.equal(await page.evaluate(()=>navigator.onLine),false);
  }
  await restart();
  return {
    restart,
    async send(request) {
      const raw = await page.evaluate(([key,text])=>globalThis.formaInventory(key,text),
        [slot,JSON.stringify(request)]);
      const {checkpoint,...reply} = JSON.parse(raw);
      return reply;
    },
    async abortNextWrite() {
      await page.evaluate(()=>{
        const put = IDBObjectStore.prototype.put;
        IDBObjectStore.prototype.put = function(...args) {
          const request = put.apply(this,args);
          if (this.name==="journals") {
            IDBObjectStore.prototype.put = put;
            this.transaction.abort();
          }
          return request;
        };
      });
    },
  };
}

async function exercise(host,reopen) {
  const trace = [];
  async function inspect() {
    const result = await host.send("inspect");
    assert.equal(result.ok,true);
    return result.state;
  }
  async function step(request,code) {
    const before = await inspect();
    const result = await host.send(request);
    const after = await inspect();
    if (code) {
      assert.equal(result.ok,false);
      assert.equal(result.error.code,code);
      assert.deepEqual(after,before);
    } else {
      assert.equal(result.ok,true,JSON.stringify(result.error));
      if (request.preview) assert.deepEqual(after,before);
      else assert.deepEqual(after,result.state);
    }
    assert.equal(Object.values(after.lots).reduce((n,a)=>n+a.quantity,0),1000);
    assert.equal(after.revision,after.receipts.length);
    trace.push({request,result,after});
    return result;
  }
  async function restart() {
    if (!reopen) return;
    const before = await inspect();
    await host.restart();
    assert.deepEqual(await inspect(),before);
  }
  assert.equal((await host.send(open)).ok,true);
  await step({preview:claim.apply});
  const original = await step(claim);
  await step(rival,"REVISION");
  await step(command("race",west,1,reserve("blank",1)),"RESERVED");
  await step(command("steal",west,1,release("a")),"OWNER");
  await restart();
  assert.deepEqual((await step(claim)).receipt,original.receipt);
  await step(command("a",east,0,reserve("blank",999)),"CONFLICT");
  await step(command("bad",east,1,commit("a",1001,"plate")),"OVERDRAW");
  await step(command("missing",east,1,commit("a",600,"plate")),"BALANCE");
  await step(command("wrong",east,1,{...commit("a",600,"plate","offcut"),
    used:{...amount(600),unit:"piece"}}),"DIMENSION");
  await step({preview:cut.apply});
  if (host.abortNextWrite) {
    const before = await inspect();
    await host.abortNextWrite();
    await assert.rejects(host.send(cut),/Inventory write aborted/);
    await host.restart();
    assert.deepEqual(await inspect(),before);
  }
  const split = await step(cut);
  assert.equal(quantity(split.state,"plate"),600);
  assert.equal(quantity(split.state,"offcut"),400);
  assert.deepEqual(split.state.reservations,{});
  await restart();
  assert.deepEqual((await step(cut)).receipt,split.receipt);
  await step(command("again",east,2,cut.apply.action),"NOT_RESERVED");
  await step(command("spent",west,2,reserve("blank",1)),"MISSING");
  await step(command("hold",west,2,reserve("offcut",400,"clamp")));
  await step(command("busy",east,3,reserve("plate",1,"clamp")),"BUSY");
  await restart();
  const cancel = command("cancel",west,3,release("hold"));
  const cancelled = await step(cancel);
  assert.deepEqual(cancelled.state.reservations,{});
  assert.deepEqual(cancelled.state.lots,split.state.lots);
  await restart();
  assert.deepEqual((await step(cancel)).receipt,cancelled.receipt);
  await step(command("late",west,4,commit("hold",400,"ghost")),"NOT_RESERVED");
  await step(command("rollback",west,4,reserve("offcut",1),1),"TIME");
  await step(command("left",east,4,reserve("offcut",250,"clamp")));
  await step(command("right",west,5,reserve("offcut",150)));
  await step(command("excess",west,6,reserve("offcut",1)),"RESERVED");
  await step(command("second",east,6,commit("left",250,"washer","tail")));
  await restart();
  assert.equal((await inspect()).reservations.right.lot,"tail");
  await step(command("full",west,7,commit("right",100,"ring","scrap")),"CAPACITY");
  const final = await step(command("last",west,7,commit("right",150,"ring")));
  assert.deepEqual(final.state.lots,{plate:amount(600),washer:amount(250),ring:amount(150)});
  assert.deepEqual(final.state.reservations,{});
  assert.equal(final.state.revision,8);
  await restart();
  const retry = await step(cut);
  assert.deepEqual(retry.receipt,split.receipt);
  assert.deepEqual(retry.state,final.state);
  return trace;
}

async function race(first,second) {
  assert.ok((await first.send(open)).ok);
  const results = await Promise.all([first.send(claim),second.send(rival)]);
  const winner = results.find(r=>r.ok);
  assert.equal(results.filter(r=>r.ok).length,1);
  assert.equal(results.find(r=>!r.ok).error.code,"REVISION");
  await second.restart();
  const {state} = await second.send("inspect");
  assert.deepEqual(state,winner.state);
  assert.equal(state.receipts.length,1);
  assert.equal(Object.keys(state.reservations).length,1);
  return state.receipts[0].command.owner;
}

const browser = await chromium.launch({executablePath:process.env.CHROME_PATH || undefined});
try {
  const context = await browser.newContext({offline:true,serviceWorkers:"block"});
  const requests = [];
  context.on("request",r=>{if (/^https?:/.test(r.url())) requests.push(r.url());});
  const control = await exercise(await nodeHost("control"),false);
  const winners = {};
  for (const [name,make] of Object.entries({native,node:nodeHost,studio:key=>studio(context,key)})) {
    const trace = await exercise(await make(name),true);
    assert.deepEqual(trace,control,name+" diverged from uninterrupted control");
    const key = name+"-race";
    const first = await make(key);
    winners[name] = await race(first,name==="node" ? first : await make(key));
  }
  assert.deepEqual(requests,[]);
  console.log(JSON.stringify({chromium:browser.version(),winners,hosts:Object.keys(winners),
    abortedStudioWrite:true,trace:control},null,2));
} finally {
  await browser.close();
  rmSync(root,{recursive:true,force:true});
}
