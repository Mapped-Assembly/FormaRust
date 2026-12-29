// The same document can be packaged by the CLI or exported from offline Studio.
import { build } from 'esbuild';
import { readFile, writeFile, mkdir } from 'node:fs/promises';
import { gzipSync } from 'node:zlib';
import { fileURLToPath } from 'node:url';
import { basename, dirname, resolve } from 'node:path';

const here = dirname(fileURLToPath(import.meta.url));
export async function clearanceShell() {
  const js = await build({
    absWorkingDir: here,
    entryPoints: ['clearance-entry.js'],
    bundle: true,
    format: 'iife',
    target: 'es2022',
    write: false,
    minify: true,
    define: { 'import.meta.url': 'location.href' },
  });
  const code = js.outputFiles[0].text.replace(/<\/script/gi, '<\\/script');
  return `<!doctype html>
<html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; script-src 'unsafe-inline' 'wasm-unsafe-eval'; style-src 'unsafe-inline'; base-uri 'none'; form-action 'none'">
<title>FormaRust · Clearance inspector</title>
<style>body{margin:0;background:#0c131c;color:white}#clearance-root{height:100vh;height:100dvh}</style></head>
<body><div id="clearance-root">Loading clearance inspector…</div>
<script type="application/octet-stream" id="core">__CORE_BYTES__</script>
<script type="application/octet-stream" id="inputs">__INPUT_BYTES__</script>
<script>${code}</script></body></html>`;
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const [, , out = 'target/inspection.html', ...paths] = process.argv;
  if (!paths.length) paths.push(resolve(here, '../../fixtures/non-penetration/rotating-plate.json'));
  const inputs = await Promise.all(
    paths.map(async (path) => {
      const input = JSON.parse(await readFile(path, 'utf8'));
      if (!input.scene?.non_penetration || !input.request) throw Error('Expected protected sweep in ' + path);
      return { name: basename(path, '.json').replaceAll('-', ' '), input };
    }),
  );
  const core = await readFile(resolve(here, '../browser/pkg/forma_wasm_bg.wasm'));
  const html = (await clearanceShell())
    .replace('__CORE_BYTES__', gzipSync(core).toString('base64'))
    .replace('__INPUT_BYTES__', Buffer.from(JSON.stringify(inputs)).toString('base64'));
  await mkdir(dirname(resolve(out)), { recursive: true });
  await writeFile(out, html);
  console.log(out);
}
