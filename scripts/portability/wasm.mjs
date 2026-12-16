// Run the identical diagnostic against the private generated bindings. No SDK claim.
import {readFileSync} from "node:fs";
import {createRequire} from "node:module";
import {SourceTextModule, createContext, runInContext} from "node:vm";
import {chromium} from "playwright";

function replay({scene, commands}) {
  const id = commands[0].scene_id;
  const editor = new globalThis.Scene(JSON.stringify(scene), id);
  try {
    const opening = JSON.parse(editor.snapshot());
    const steps = commands.map(command => {
      let result;
      try {
        result = {receipt: JSON.parse(editor.apply(JSON.stringify(command)))};
      } catch (error) {
        // The 0.4.8 binding exposes Display strings. Never accept an arbitrary throw.
        const code = /^([A-Z_]+) at /.exec(error.message)?.[1];
        if (!code) throw error;
        result = {error: code};
      }
      return {...result, state: JSON.parse(editor.snapshot())};
    });
    const reopened = new globalThis.Scene(editor.snapshot(), id);
    try {
      return {opening, steps, reopened: JSON.parse(reopened.snapshot())};
    } finally {
      reopened.free();
    }
  } finally {
    editor.free();
  }
}

async function headless(js, bytes, input) {
  // Evaluate only pinned JS with codecs and WASM. No fetch, DOM, require or imports.
  const context = createContext({TextEncoder, TextDecoder, bytes, input});
  const module = new SourceTextModule(js, {context});
  await module.link(() => { throw Error("Unexpected binding dependency"); });
  await module.evaluate();
  context.initSync = module.namespace.initSync;
  context.Scene = module.namespace.Scene;
  return runInContext(`initSync({module: bytes}); (${replay})(input)`, context);
}

async function offline(browser, js, bytes, input) {
  const context = await browser.newContext({serviceWorkers: "block"});
  try {
    const page = await context.newPage();
    const origin = "https://fixture.invalid";
    // Fulfil every asset from memory. No server, DNS or cached app resources.
    await context.route("**/*", route => {
      switch (route.request().url()) {
        case origin + "/": return route.fulfill({contentType: "text/html", body: "<body/>"});
        case origin + "/forma_wasm.js": return route.fulfill({contentType: "text/javascript", body: js});
        case origin + "/forma_wasm_bg.wasm": return route.fulfill({contentType: "application/wasm", body: bytes});
        default: return route.abort();
      }
    });
    await page.goto(origin);
    await page.evaluate(async () => {
      const mod = await import("/forma_wasm.js");
      await mod.default();
      globalThis.Scene = mod.Scene;
    });
    await context.unrouteAll();
    await context.setOffline(true);
    if (await page.evaluate(() => navigator.onLine)) throw Error("Chromium still online");
    return await page.evaluate(replay, input);
  } finally {
    await context.close();
  }
}

const input = JSON.parse(readFileSync("input.json"));
const browser = await chromium.launch({executablePath: process.env.CHROME_PATH || undefined});
try {
  const traces = {};
  for (const profile of ["workspace", "npm"]) {
    const js = readFileSync(profile + "/forma_wasm.js", "utf8");
    const wasm = readFileSync(profile + "/forma_wasm_bg.wasm");
    traces["node-" + profile] = await headless(js, wasm, input);
    traces["chromium-" + profile] = await offline(browser, js, wasm, input);
  }
  console.log(JSON.stringify({traces, node: process.version, chromium: browser.version(),
    playwright: createRequire(import.meta.url)("playwright/package.json").version}));
} finally {
  await browser.close();
}
