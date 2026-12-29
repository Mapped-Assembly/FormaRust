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
function native(slot, operation) {
  const run = promisify(execFile);
  return {
    async send(request) {
      const child = run(resolve(process.platform==="win32" ? "target/forma-default.exe" : "target/forma-default"),[operation,join(root,slot)],{maxBuffer:16*1024*1024});
      child.child.stdin.end(JSON.stringify(request));
      return JSON.parse((await child).stdout);
    },
    async restart() {}, // Every command already starts a fresh process.
  };
}

async function nodeHost(slot, operation) {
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
    inventory = binding.namespace[operation];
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

async function studio(context,slot, api) {
  let page;
  async function restart() {
    await page?.close();
    page = await context.newPage();
    await page.goto(pathToFileURL(resolve("target/agent-studio.html")).href);
    await page.waitForFunction(name=>typeof globalThis[name]==="function",api);
    assert.equal(await page.evaluate(()=>navigator.onLine),false);
  }
  await restart();
  return {
    restart,
    async send(request) {
      const raw = await page.evaluate(([name,key,text])=>globalThis[name](key,text),
        [api,slot,JSON.stringify(request)]);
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
            console.debug("forma:inventory-write-aborted");
          }
          return request;
        };
      });
    },
  };
}

export async function compareInventory(exercise, race, operation="inventory") {
  const browser = await chromium.launch({executablePath:process.env.CHROME_PATH || undefined});
  try {
    const context = await browser.newContext({offline:true,serviceWorkers:"block"});
    let abortedStudioWrite = false;
    context.on("console", message => {
      if (message.type() === "debug" && message.text() === "forma:inventory-write-aborted") {
        abortedStudioWrite = true;
      }
    });
    const requests = [];
    context.on("request",r=>{if (/^https?:/.test(r.url())) requests.push(r.url());});
    const hosts = {
      native: key => native(key,operation),
      node: key => nodeHost(key,operation),
      studio: key => studio(context,key,operation==="schedule"?"formaSchedule":"formaInventory"),
    };
    const control = await exercise(await hosts.node("control"),false,hosts.node);
    const winners = {};
    for (const [name,make] of Object.entries(hosts)) {
      const trace = await exercise(await make(name),true,key=>make(name+"-"+key));
      assert.deepEqual(trace,control,name+" diverged from uninterrupted control");
      const key = name+"-race";
      const first = await make(key);
      winners[name] = await race(first,name==="node" ? first : await make(key));
    }
    assert.deepEqual(requests,[]);
    assert.ok(abortedStudioWrite);
    console.log(JSON.stringify({chromium:browser.version(),winners,hosts:Object.keys(winners),
      abortedStudioWrite,trace:control},null,2));
  } finally {
    await browser.close();
    rmSync(root,{recursive:true,force:true});
  }
}
