// Keep generated machines and runtime binaries out of version control.
import { build } from 'esbuild';
import { readFile, writeFile, mkdir } from 'node:fs/promises';
import { fileURLToPath } from 'node:url';
import { resolve, dirname } from 'node:path';
export async function buildLab(url, filename) {
  const out = resolve(process.argv[2] || filename);
  process.chdir(fileURLToPath(new URL('.', url)));
  async function bundle(file) {
    const result = await build({
      absWorkingDir: process.cwd(), entryPoints: [file], bundle: true, write: false,
      format: 'iife', platform: 'browser', target: 'es2022',
      define: { 'import.meta.url': 'location.href' }, minify: true, external: ['node:*', 'module'],
    });
    return result.outputFiles[0].contents;
  }
  const assets = {
    forma: await readFile('../../browser/pkg/forma_wasm_bg.wasm'),
    mujoco: await readFile('../../browser/node_modules/@mujoco/mujoco/mujoco.wasm'),
    worker: await bundle('worker.js'),
  };
  const tags = Object.entries(assets).map(([id, bytes]) =>
    `<script id="${id}" type="application/octet-stream">${Buffer.from(bytes).toString('base64')}</script>`).join('');
  const notices = await Promise.all(['LICENSE', 'LICENSES_THIRD_PARTY.md'].map(f =>
    readFile('../../../target/studio-licenses/' + f, 'utf8')));
  const app = Buffer.from(await bundle('app.js')).toString();
  const html = (await readFile('index.html', 'utf8')).replace('<!--bundle-->', () =>
    tags + '<script>' + app + '</script><template>' +
    notices.join('\n').replaceAll('&', '&amp;').replaceAll('<', '&lt;') + '</template>');
  await mkdir(dirname(out), {recursive:true});
  await writeFile(out, html);
}
