// Observe the two clients at the worker boundary. Keep wall clocks and render
// cadence out of the comparison, but require both hosts to step a fresh solver.
async function digest(input) {
  const bytes = await crypto.subtle.digest('SHA-256', input);
  return Array.from(new Uint8Array(bytes), n => n.toString(16).padStart(2, '0')).join('');
}
const probe = window.projectProbe = {draws: 0, contexts: 0, loads: 0, commands: []};
for (const proto of [HTMLCanvasElement.prototype, OffscreenCanvas.prototype]) {
  const getContext = proto.getContext;
  proto.getContext = function (kind, ...args) {
    probe.contexts++;
    return getContext.call(this, kind, ...args);
  };
}
for (const name of ['drawElements', 'drawArrays', 'drawElementsInstanced', 'drawArraysInstanced']) {
  const draw = WebGL2RenderingContext.prototype[name];
  WebGL2RenderingContext.prototype[name] = function (...args) {
    probe.draws++;
    return draw.apply(this, args);
  };
}
window.Worker = class extends Worker {
  constructor(...args) {
    super(...args);
    this.addEventListener('message', ({data}) => {
      if (data.rejected || data.error) probe.error = data.rejected || data.error;
      if (!data.snapshot) return;
      const {feedback, status, tick, frozen, requests, receipts, lineage = []} = data.snapshot;
      if (data.model) probe.initial = {feedback, status, tick, frozen};
      if (status === 'waiting_for_action') {
        const moves = requests.map(({action_id, status}) => ({action_id, status}));
        probe.final = {feedback, status, tick, moves, receipts, lineage};
        const {inventory, program, study, result} = data.snapshot;
        if (inventory?.batch || inventory?.process || inventory?.assembly || inventory?.assay ||
            inventory?.routing || inventory?.production) {
          probe.final.inventory = inventory;
        }
        if (program) probe.final.trial = {program};
        if (study) {
          probe.final.trial = {study, result};
          probe.final.scenario = data.snapshot.target.scenario;
        }
      }
    });
  }
  postMessage(data, ...rest) {
    if (data.command === 'load') {
      probe.loads++;
      probe.loaded = Promise.all([data.files, data.forma, data.mujoco].map(digest));
    }
    probe.commands.push([data.command, data.request ?? null]);
    super.postMessage(data, ...rest);
  }
};

// No viewer bundle, canvas or requestAnimationFrame. Use only the installed
// worker protocol. No expected result or rendered recording enters this host.
window.openWithoutView = async () => {
  function read(name) {
    return document.getElementById(name).textContent;
  }
  function bytes(text) {
    return Uint8Array.from(atob(text), c => c.charCodeAt(0));
  }
  async function unpack(name) {
    const stream = new Blob([bytes(read(name))]).stream().pipeThrough(new DecompressionStream('gzip'));
    return new Uint8Array(await new Response(stream).arrayBuffer());
  }
  const url = URL.createObjectURL(new Blob([await unpack('worker')], {type:'text/javascript'}));
  const owner = new Worker(url);
  // Leave the worker idle while Playwright installs its canvas guard, so
  // the same unmodified worker bytes execute in both hosts.
  window.runWithoutView = async transfer => {
    let id = 0, snapshot;
    const ready = Promise.withResolvers(), terminal = Promise.withResolvers();
    const failed = Promise.withResolvers();
    const timer = setTimeout(() => failed.reject(Error('Worker timeout')), 180000);
    const replies = new Map();
    owner.onerror = e => failed.reject(Error(e.message));
    owner.onmessage = ({data}) => {
      if (data.error || data.rejected) failed.reject(Error(data.error || data.rejected));
      if (data.reply) replies.get(data.reply)(data.result);
      if (data.snapshot) {
        snapshot = data.snapshot;
        if (data.model) ready.resolve();
        if (snapshot.status === 'waiting_for_action') terminal.resolve();
      }
    };
    function request(command, request) {
      return new Promise(resolve => {
        replies.set(++id, resolve);
        owner.postMessage({command, request, id});
      });
    }
    const checkpoint = op => request('checkpoint', {op, steps:[], tick:snapshot.tick});
    const inventory = async req => JSON.parse(await request('inventory', JSON.stringify(req)));
    async function run() {
      owner.postMessage({
        command:'load', files:bytes(read('world-0')),
        forma:await unpack('forma'), mujoco:await unpack('mujoco'),
      });
      await ready.promise;
      const stock = transfer && (await inventory('inspect')).state;
      await checkpoint('resume');
      await terminal.promise;
      if (transfer) {
        await checkpoint('freeze');
        const result = await inventory({reconcile:{
          operation:'html-confirm', owner:transfer.owner, transfer:transfer.id,
          expected_revision:stock.revision, tick:snapshot.tick,
        }});
        if (!result.ok) await inventory('inspect');
      }
      return Array.from(await checkpoint('save'));
    }
    try {
      return await Promise.race([run(), failed.promise]);
    } finally {
      clearTimeout(timer);
      owner.terminate();
      URL.revokeObjectURL(url);
    }
  };
};
