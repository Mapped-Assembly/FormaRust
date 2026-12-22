// Standalone host. All decisions and generated files come from the Rust session.
import { Wllama } from '@wllama/wllama';
import init, { Studio, part_recipes, catalog_checkpoint } from '../browser/pkg/forma_wasm.js';

const $ = (id) => document.getElementById(id);
function bytes(id) {
  return Uint8Array.from(atob($(id).textContent), (c) => c.charCodeAt(0));
}
function objectUrl(data, type) {
  return URL.createObjectURL(new Blob([data], { type }));
}
const embedded = {
  workerUrl: objectUrl(bytes('physics-worker'), 'text/javascript'),
  forma: bytes('forma-wasm'),
  mujoco: bytes('mujoco-wasm'),
};
const wasm = init({ module_or_path: embedded.forma });
const db = new Promise((resolve, reject) => {
  const req = indexedDB.open('forma-studio-v1', 1);
  req.onupgradeneeded = () => req.result.createObjectStore('projects', { keyPath: 'id' });
  req.onsuccess = () => resolve(req.result);
  req.onerror = () => reject(req.error);
});
async function transaction(method, ...args) {
  const database = await db;
  return new Promise((resolve, reject) => {
    const tx = database.transaction('projects', method === 'put' ? 'readwrite' : 'readonly');
    const op = tx.objectStore('projects')[method](...args);
    tx.oncomplete = () => resolve(op.result);
    tx.onabort = () => reject(tx.error || Error('Browser storage unavailable'));
  });
}

$('local').hidden = false;
let live, artifacts, info, started;
$('stop').onclick = () => location.reload();
$('gguf').onchange = () => {
  $('weights').hidden = !!$('gguf').files.length;
};

function selected() {
  const file = $('gguf').files[0];
  if (!file?.size) throw Error('Select a local GGUF model before building.');
  return file;
}
function snapshot(row) {
  const { source, cad, motion, choices } = JSON.parse(row.checkpoint).state;
  return {
    id: row.id,
    brief: row.brief,
    model: row.model,
    motion,
    attempts: choices + source.revision + (cad?.state.attempts.length || 0),
    accepted: cad?.accepted,
    task: source.next_action?.task_id,
    feature: cad?.next?.task_id,
    parts: source.decomposition?.components,
    findings: source.next_action?.findings,
    cad_findings: cad?.findings,
    exhausted:
      source.status === 'exhausted' || cad?.remaining_attempts === 0 || (!motion && choices >= 4),
    done: !!artifacts,
    busy: !!live?.busy,
    error: row.error,
    info:
      info && started
        ? info + ' · ' + Math.floor((performance.now() - started) / 1000) + ' s'
        : info,
  };
}

async function drive(row, job, file) {
  const modelUrl = objectUrl(bytes('llm-wasm'), 'application/wasm');
  const llm = new Wllama({ default: modelUrl }, { suppressNativeLog: true });
  llm.setCompat(null);
  try {
    $('gguf').disabled = true;
    $('stop').hidden = false;
    info = 'Loading weights from disk…';
    await llm.loadModel([file], { n_ctx: 4096, n_batch: 512, n_gpu_layers: 0, n_threads: 1 });
    for (;;) {
      const step = JSON.parse(job.next(file.name));
      row.checkpoint = job.checkpoint();
      // Commit before starting inference, including the interrupted-attempt marker.
      await transaction('put', row);
      if (step.files) {
        artifacts = step.files;
        $('local').hidden = true;
        break;
      }
      started = performance.now();
      info = step.task + ' · generating on this device';
      const answer = await llm.createChatCompletion(step.request);
      job.answer(answer.choices[0].message.content ?? '');
      row.checkpoint = job.checkpoint();
      await transaction('put', row);
    }
  } catch (e) {
    row.error = e.message || String(e);
    await transaction('put', row);
  } finally {
    info = '';
    started = null;
    $('stop').hidden = true;
    live.busy = false;
    $('gguf').disabled = false;
    job.free();
    URL.revokeObjectURL(modelUrl);
    await llm.exit();
  }
}

async function launch(id, brief, profile) {
  const file = selected();
  await wasm;
  return new Promise((resolve, reject) => {
    navigator.locks
      .request('forma-studio-' + id, { ifAvailable: true }, async (lock) => {
        if (!lock) throw Error('Already building in another tab.');
        const previous = await transaction('get', id);
        const job = previous ? Studio.restore(previous.checkpoint) : new Studio(id, brief, profile);
        const row = {
          id,
          brief: previous?.brief || brief,
          model: file.name,
          checkpoint: job.checkpoint(),
        };
        await transaction('put', row);
        live = { row, busy: true };
        resolve({ id });
        await drive(row, job, file);
      })
      .catch((e) => {
        if (live?.row.id === id) {
          live.busy = false;
          live.row.error = e.message;
        }
        reject(e);
      });
  });
}

export const host = {
  embedded,
  recipes: () => JSON.parse(part_recipes()),
  async makePart(name, material, size, bore) {
    await wasm;
    const id = crypto.randomUUID();
    const checkpoint = catalog_checkpoint(id, name, material, ...size, bore);
    const brief = JSON.parse(checkpoint).state.source.continuation.state.brief;
    await transaction('put', { id, brief, model: 'catalog', checkpoint });
    return id;
  },
  async list() {
    await wasm;
    const rows = await transaction('getAll');
    return { projects: rows, model: 'Browser WASM' };
  },
  async importSaved() {
    await wasm;
    const checkpoint = new TextDecoder().decode(bytes('saved-machine'));
    const job = Studio.restore(checkpoint);
    try {
      const state = JSON.parse(checkpoint).state;
      if (!state.cad?.complete) throw Error('Incomplete machine');
      const id = crypto.randomUUID();
      await transaction('put', {
        id, checkpoint, model: state.cad.state.attempts.at(-1).model,
        brief: state.source.continuation.state.brief,
      });
      return id;
    } finally {
      job.free();
    }
  },
  start(brief, motion) {
    return launch(crypto.randomUUID(), brief, motion || '');
  },
  resume(id) {
    return launch(id);
  },
  async get(id) {
    const row = live?.row || (await transaction('get', id));
    if (!row) throw Error('This project is not in this browser profile.');
    const state = snapshot(row);
    if (!live && !state.exhausted && !row.error) {
      row.error = 'Build stopped. Select a GGUF file to continue from the saved task.';
      state.error = row.error;
    }
    if (!live && JSON.parse(row.checkpoint).state.cad?.complete) {
      // Check the journal and rebuild the machine in memory, without loading weights.
      const job = Studio.restore(row.checkpoint);
      try {
        artifacts = JSON.parse(job.next(row.model)).files;
        if (!artifacts) throw Error('Incomplete machine checkpoint');
      } finally {
        job.free();
      }
      state.done = true;
      $('local').hidden = true;
    }
    return state;
  },
  partFiles: () => Object.keys(artifacts).filter((name) => /^\d+-.+\.step$/.test(name)),
  href: (_, name) =>
    objectUrl(
      artifacts[name],
      name.endsWith('.json') ? 'application/json' : 'application/octet-stream',
    ),
  bytes: (_, name) => new TextEncoder().encode(artifacts[name]),
};

// Workbench shares Studio's offline WASM loader and local sampler.
import { CadDocument } from '../browser/pkg/forma_wasm.js';
import { mountWorkbench } from './workbench/index.js';

async function propose(file,request){
  const url=objectUrl(bytes('llm-wasm'),'application/wasm');
  const llm=new Wllama({default:url},{suppressNativeLog:true});
  llm.setCompat(null);
  try{
    await llm.loadModel([file],{n_ctx:2048,n_batch:512,n_gpu_layers:0,n_threads:1});
    const answer=await llm.createChatCompletion(request);
    return JSON.parse(answer.choices[0].message.content);
  }finally{URL.revokeObjectURL(url);await llm.exit()}
}
wasm.then(()=>{
 const launch=document.createElement('button');
 launch.textContent='CAD workbench';launch.id='workbench';
 $('engine').after(launch);
 launch.onclick=()=>mountWorkbench(new CadDocument(),propose);
 if(document.body.hasAttribute('data-workbench')&&!location.hash)launch.click();
});
