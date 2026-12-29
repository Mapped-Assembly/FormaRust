// Inline both runtimes, the sampler and the physics worker for a file:// launch.
import { build } from 'esbuild';
import { readFile, writeFile, mkdir } from 'node:fs/promises';
import { fileURLToPath } from 'node:url';
import { resolve, dirname } from 'node:path';
const out = resolve(process.argv[2] || 'target/forma-studio.html');
const project = process.argv[3] && resolve(process.argv[3]);
process.chdir(fileURLToPath(new URL('.', import.meta.url)));
const read = (path) => readFile(path, 'utf8');
const plugin = {
  name: 'offline-studio',
  setup(api) {
    api.onResolve({ filter: /^\.\/host\.js$/ }, () => ({ path: resolve('browser.js') }));
    api.onResolve({ filter: /^\/runtime\/index\.js$/ }, () => ({
      path: resolve('../browser/index.js'),
    }));
    api.onLoad({ filter: /wllama\/esm\/index\.js$/ }, async ({ path }) => {
      // Chromium blocks ES module workers from opaque file origins. The single-thread
      // worker is self-contained, so instantiate it as a classic Blob worker.
      const src = await read(path);
      const worker = 'new Worker(workerURL, { type: "module" })';
      if (!src.includes(worker)) throw Error('Check the installed wllama worker API');
      return { contents: src.replace(worker, 'new Worker(workerURL)'), loader: 'js' };
    });
  },
};
async function bundle(file) {
  const result = await build({
    absWorkingDir: process.cwd(),
    entryPoints: [file],
    bundle: true,
    loader: { '.html': 'text', '.css': 'text' },
    write: false,
    format: 'iife',
    platform: 'browser',
    target: 'es2022',
    plugins: [plugin],
    define: {
      'import.meta.url': 'location.href',
    },
    minify: true,
    external: ['node:*', 'module'],
  });
  return result.outputFiles[0].contents;
}
// Build the same pinned export kit used by the installed native command.
const kit = resolve('../../target/live-kit');
const {execFileSync} = await import('node:child_process');
execFileSync(process.execPath,['build-live.mjs',kit]);
const {clearanceShell} = await import('./build-clearance.mjs');
const assets = {
  'clearance-shell': Buffer.from(await clearanceShell()),
  'forma-wasm': await readFile('../browser/pkg/forma_wasm_bg.wasm'),
  'mujoco-wasm': await readFile('../browser/node_modules/@mujoco/mujoco/mujoco.wasm'),
  'llm-wasm': await readFile('node_modules/@wllama/wllama/esm/wasm/wllama.wasm'),
  'physics-worker': await bundle('../browser/worker.js'),
};
for (const name of ['runtime.json','worker.gz','forma.gz','viewer.gz','mujoco.gz','notices.gz']) {
  assets['export-'+name]=await readFile(resolve(kit,name));
}
// Optional completed project. Embed opaque journal bytes, never executable markup.
if (project) {
  const checkpoint = await readFile(project);
  if (!JSON.parse(checkpoint).state?.cad?.complete) throw Error('Expected a finished Studio build');
  assets['saved-machine'] = checkpoint;
}
const tags = Object.entries(assets)
  .map(
    ([id, v]) =>
      `<script type="application/octet-stream" id="${id}">${Buffer.from(v).toString('base64')}</script>`,
  )
  .join('\n');
const app = Buffer.from(await bundle('app.js'))
  .toString('utf8')
  .replace(/<\/script/gi, '<\\/script');
const css = await read('style.css');
const policy =
  "default-src 'none'; script-src 'unsafe-inline' 'unsafe-eval' blob:; worker-src blob:; connect-src blob:; style-src 'unsafe-inline'; base-uri 'none'; form-action 'none'";
const notices = await Promise.all(
  [
    'node_modules/@wllama/wllama/LICENCE',
    '../../target/studio-licenses/LICENSE',
    '../../target/studio-licenses/LICENSES_THIRD_PARTY.md',
  ].map(read),
);
const html = (await read('index.html'))
  .replace('<body>',process.env.FORMA_WORKBENCH === "1" ? "<body data-workbench>" : "<body>")
  .replace(
    '<link rel="stylesheet" href="/style.css" />',
    `<meta http-equiv="Content-Security-Policy" content="${policy}"><style>${css}</style>`,
  )
  .replace(
    '<script type="module" src="/app.js"></script>',
    () =>
      `${tags}<script>${app}</script><template id="licenses">${notices.join('\n').replaceAll('&', '&amp;').replaceAll('<', '&lt;')}</template>`,
  );
await mkdir(dirname(out), { recursive: true });
await writeFile(out, html);
console.log(out);
