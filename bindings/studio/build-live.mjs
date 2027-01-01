// Distribution build only. Installed exports consume this data directory with Rust.
import { build } from 'esbuild';
import { createHash } from 'node:crypto';
import { execFileSync } from 'node:child_process';
import { mkdir, readFile, writeFile } from 'node:fs/promises';
import { fileURLToPath } from 'node:url';
import { resolve } from 'node:path';
import { gzipSync } from 'node:zlib';

const delivery = process.argv.includes('--delivery');
const noticeArg = process.argv.indexOf('--licenses');
const licenses = noticeArg === -1 ? '../../target/studio-licenses' : resolve(process.argv[noticeArg+1]);
const out = resolve(process.argv[2] || 'target/live-kit');
process.chdir(fileURLToPath(new URL('.', import.meta.url)));
const metadata = async path => JSON.parse(await readFile(path,'utf8'));
const manifest = {
  schema:delivery ? 'forma.delivery-kit/1' : 'forma.live-kit/1',
  version:JSON.parse(execFileSync('cargo',['metadata','--no-deps','--format-version','1'])).packages.find(p=>p.name==='forma-service').version,
  revision:execFileSync('git',['rev-parse','HEAD'],{encoding:'utf8'}).trim(),
  mujoco:(await metadata('../browser/node_modules/@mujoco/mujoco/package.json')).version,
  three:(await metadata('node_modules/three/package.json')).version,
  ...(!delivery && {indexed_mesh:true}),
  hashes:{},
};
async function bundle(entry) {
  const result = await build({
    absWorkingDir:process.cwd(),entryPoints:[entry],bundle:true,write:false,format:'iife',target:'es2022',
    external:['node:*','module'],minify:true,define:{'import.meta.url':'location.href'},
  });
  return result.outputFiles[0].contents;
}
const notices = await Promise.all(['node_modules/three/LICENSE',resolve(licenses,'LICENSE'),
  resolve(licenses,'LICENSES_THIRD_PARTY.md')].map(path=>readFile(path,'utf8')));
const assets = {
  viewer:await bundle(delivery ? 'delivery-viewer.js' : 'live-viewer.js'),
  worker:await bundle(delivery ? 'delivery-worker.js' : '../browser/worker.js'),
  forma:await readFile('../browser/pkg/forma_wasm_bg.wasm'),
  mujoco:await readFile('../browser/node_modules/@mujoco/mujoco/mujoco.wasm'),
  notices:notices.join('\n'),
};
await mkdir(out,{recursive:true});
for(const [name,source] of Object.entries(assets)){
  const bytes=gzipSync(source,{level:9});
  manifest.hashes[name]=createHash('sha256').update(bytes).digest('hex');
  await writeFile(resolve(out,name+'.gz'),bytes);
}
await writeFile(resolve(out,'runtime.json'),JSON.stringify(manifest));
