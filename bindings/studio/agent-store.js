// Local data never supplies an attachment, revision or action to the worker.
const $ = id => document.getElementById(id);

export function validGoal({axes}, goal) {
  if (axes.length === 1 && Number.isFinite(goal))
    return goal >= axes[0].minimum && goal <= axes[0].maximum;
  return !!goal && typeof goal === 'object' && !Array.isArray(goal) &&
    Object.keys(goal).length === axes.length && axes.every(({axis, minimum, maximum}) =>
      Object.hasOwn(goal, axis) && Number.isFinite(goal[axis]) && goal[axis] >= minimum && goal[axis] <= maximum);
}

export function describe({axes}, goal) {
  return axes.map(({axis, unit}) => {
    const value = typeof goal === 'number' ? goal : goal[axis];
    return axis + ' ' + value + ' ' + unit;
  }).join(' · ');
}

function prefix(binding, kind) {
  const {world_id, scene_id, scene_revision, instance_id, configuration_sha256, axes} = binding;
  return 'forma.agent.v1.' + kind + '.' +
    JSON.stringify([world_id, scene_id, scene_revision, instance_id, configuration_sha256, axes]) + '.';
}

function storage(operation, fallback) {
  try { return operation(localStorage); }
  catch {
    $('storeWarning').textContent = 'Local storage unavailable or full. Changes may not persist.';
    return fallback;
  }
}

function records(binding, kind) {
  const start = prefix(binding, kind);
  return storage(store => {
    const rows = [];
    for (const key of Object.keys(store)) {
      if (!key.startsWith(start)) continue;
      try {
        const row = JSON.parse(store.getItem(key));
        // Programs describe the machine. Session history belongs to one run.
        if (kind === 'history' && row?.run !== binding.run_id) continue;
        if (Number.isFinite(row?.time)) rows.push({...row, key});
      } catch { /* Ignore damaged entries independently. */ }
    }
    return rows.sort((a,b) => b.time - a.time);
  }, []);
}

export function showHistory(binding) {
  $('historyPanel').hidden = false;
  const archive = $('agentArchive');
  archive.replaceChildren();
  for (const row of records(binding, 'history')) {
    if (!validGoal(binding, row.goal) || typeof row.session !== 'string' ||
        typeof row.status !== 'string' || typeof row.source !== 'string') continue;
    const line = document.createElement('small');
    line.textContent = new Date(row.time).toLocaleString() + ' · ' + binding.instance_id +
      ' · session ' + row.session + (typeof row.action === 'string' ? ' · ' + row.action : '') +
      ' · ' + row.source + ' · ' + describe(binding, row.goal) +
      ' → ' + row.status + (typeof row.measured === 'string' ? ' · ' + row.measured : '');
    archive.append(line);
  }
  if (!archive.childElementCount) archive.textContent = 'No saved moves for ' + binding.instance_id + '.';
}

// One key per move avoids replacing another tab's journal. An interrupted
// dispatch stays unconfirmed until a terminal receipt is actually observed.
export function journal(binding, goal, source) {
  const key = prefix(binding, 'history') + crypto.randomUUID();
  const row = {time:Date.now(), session:binding.session_id.slice(0,8), goal, source};
  function update(status, receipt, measured) {
    const positions = receipt?.feedback_valid ? Object.fromEntries(
      binding.axes.map(({axis}) => [axis, receipt.feedback.positions[axis]])) : undefined;
    storage(store => store.setItem(key, JSON.stringify({
      ...row, status, measured, positions, action:receipt?.action_id,
      revision:receipt?.runtime_revision, time_s:receipt?.time_s, error:receipt?.error,
      epoch:binding.epoch, run:binding.run_id,
    })));
  }
  storage(store => records(binding, 'history').slice(99).forEach(old => store.removeItem(old.key)));
  update('unconfirmed');
  return update;
}

export function programEditor(readGoal, play) {
  const list = $('programList'), name = $('programName');
  let binding, programs, steps, enabled;
  function render() {
    const lines = steps.map(step => {
      const li = document.createElement('li');
      li.textContent = describe(binding, step);
      return li;
    });
    $('steps').replaceChildren(...lines);
    $('undoStep').disabled = $('runProgram').disabled = !enabled || !steps.length;
    $('saveProgram').disabled = !enabled || !steps.length || !name.value.trim();
    $('deleteProgram').disabled = !enabled || !list.value;
    $('addStep').disabled = !enabled || steps.length >= 32;
    name.disabled = list.disabled = !enabled;
  }
  function choose() {
    const program = programs.find(p => p.key === list.value);
    steps = program?.steps.slice() ?? [];
    name.value = program?.name ?? '';
    render();
  }
  function refresh(key = '') {
    programs = records(binding, 'program').filter(p => typeof p.name === 'string' &&
      p.name.length <= 64 && Array.isArray(p.steps) && p.steps.length && p.steps.length <= 32 &&
      p.steps.every(step => validGoal(binding, step)));
    list.replaceChildren(new Option('New program',''), ...programs.map(p => new Option(p.name, p.key)));
    list.value = key;
    choose();
  }
  name.oninput = render;
  name.onkeydown = event => { if (event.key === 'Enter') event.preventDefault(); };
  list.onchange = choose;
  $('addStep').onclick = () => {
    const goal = readGoal();
    if (goal !== undefined) steps.push(goal);
    render();
  };
  $('undoStep').onclick = () => { steps.pop(); render(); };
  $('saveProgram').onclick = () => {
    const key = prefix(binding, 'program') + crypto.randomUUID();
    storage(store => {
      store.setItem(key, JSON.stringify({name:name.value.trim(), steps, time:Date.now()}));
      refresh(key);
    });
  };
  $('deleteProgram').onclick = () => storage(store => {
    store.removeItem(list.value);
    refresh();
  });
  $('runProgram').onclick = () => play(steps.slice(), name.value.trim() || 'Draft');
  return {
    clear() {
      binding = undefined;
      programs = steps = [];
      list.replaceChildren();
      $('steps').replaceChildren();
      $('agentForm').reset();
      $('agentBound').textContent = '';
    },
    bind(copy, remaining) {
      binding = copy;
      refresh();
      if (remaining?.length) {
        steps = remaining.slice();
        name.value = 'Remaining steps';
        $('programs').open = true;
        render();
      }
    },
    enable(value) { if (binding && enabled !== value) { enabled = value; render(); } },
  };
}

// One origin-local recovery slot. A request succeeding does not imply that the
// transaction committed (in particular on quota failure).
export async function recovery({read, write, validate} = {}) {
  const db = await new Promise((resolve, reject) => {
    const req = indexedDB.open('forma-live-v1', 1);
    req.onupgradeneeded = () => req.result.createObjectStore('checkpoints');
    req.onsuccess = () => resolve(req.result);
    req.onerror = () => reject(req.error);
  });
  try {
    return await new Promise((resolve, reject) => {
      const tx = db.transaction('checkpoints', write ? 'readwrite' : 'readonly');
      const store = tx.objectStore('checkpoints');
      let request;
      tx.oncomplete = () => resolve(request?.result);
      tx.onabort = () => reject(tx.error || Error('Recovery storage transaction aborted'));
      try {
        if (!write) request = read ? store.get(read) : store.getAllKeys();
        else {
          let last;
          for (const [key, bytes] of Object.entries(write)) last = store.put(bytes, key);
          // The last success callback is still inside the abortable transaction.
          if (validate) last.onsuccess = () => {
            try { validate(); }
            catch (error) { tx.abort(); reject(error); }
          };
        }
      } catch (error) {
        tx.abort();
        reject(error);
      }
    });
  } finally {
    db.close();
  }
}
