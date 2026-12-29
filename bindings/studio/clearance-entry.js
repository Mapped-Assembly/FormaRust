// File-only entry. No URLs, network initialization or project persistence.
import init, { Scene } from '../browser/pkg/forma_wasm.js';
import { mountInspector } from './clearance.js';

const bytes = (id) => Uint8Array.from(atob(document.getElementById(id).textContent), (c) => c.charCodeAt(0));
async function boot() {
  const compressed = new Blob([bytes('core')]).stream();
  const wasm = await new Response(compressed.pipeThrough(new DecompressionStream('gzip'))).arrayBuffer();
  await init({ module_or_path: wasm });
  const entries = JSON.parse(new TextDecoder().decode(bytes('inputs')));
  mountInspector(
    document.getElementById('clearance-root'),
    (doc, id) => new Scene(JSON.stringify(doc), id),
    entries,
  );
}
boot().catch((error) => {
  document.getElementById('clearance-root').textContent = error.message;
});
