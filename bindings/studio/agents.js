import {describe, journal, recovery, programEditor, showHistory, validGoal} from './agent-store.js';

// A physical timeout with a recorded final pose is a valid stopped world.
// Preserve the error for the operator and never advance a timed-out program.
export function invalidSnapshot(state) {
  if (!state?.error) return false;
  return !(state.status === 'waiting_for_action' && state.feedback_valid &&
    state.requests?.some(r => r.status === 'timed_out' && r.feedback_valid &&
      r.error === state.error && r.time_s === state.feedback?.time_s));
}

// Studio renders the active worker's decisions. Only the host chooses a binding.
const $ = id => document.getElementById(id);

async function readCell(list) {
  const byPath = new Map();
  for (const file of list) {
    const path = file.webkitRelativePath.split('/').slice(1).join('/');
    if (!path || byPath.has(path)) throw Error('Choose one workcell folder.');
    byPath.set(path, file);
  }
  const files = new Map();
  let bytes = 0;
  async function read(path, limit) {
    const file = byPath.get(path);
    if (!file) throw Error('Missing workcell file ' + path);
    if (file.size > limit || (bytes += file.size) > 152 * 1024 * 1024)
      throw Error('Workcell file limit exceeded.');
    files.set(path, new Uint8Array(await file.arrayBuffer()));
  }
  for (const name of ['configuration.json','machine-package.json','observation.json'])
    await read(name, 8 * 1024 * 1024);
  const config = JSON.parse(new TextDecoder().decode(files.get('configuration.json')));
  if (!config.instance_controls && !config.cartesian) throw Error('No supported controls in this package.');
  for (const {path} of config.artifacts) {
    if (files.has(path)) throw Error('Duplicate workcell file ' + path);
    await read(path, 128 * 1024 * 1024);
  }
  return files;
}

export function mountAgents(load, stage, propose, editCopy) {
  const input = $('cellFiles'), archive = $('liveFile'), status = $('agentStatus'), attach = $('agentAttach'),
    send = $('agentSend'), stop = $('agentStop');
  let runtime, viewer, selected, active, busy = false, lastRevision, pending, thinking = false, fields = [];
  let savedProgram;
  const editor = programEditor(readGoal, play);
  $('agentModel').hidden = !propose;

  function worldFiles() {
    const list = $('worldAsset'), edit = $('worldEdit');
    const assets = runtime.assets;
    if (!assets.length) return;
    $('worldPanel').hidden = false;
    list.replaceChildren(...assets.map(a => new Option(a.path, a.path)));
    const selectedAsset = () => assets[list.selectedIndex];
    list.onchange = () => {
      const a = selectedAsset();
      edit.hidden = !editCopy || !(a.editable_for || a.path.endsWith('.forma.json'));
    };
    list.onchange();
    $('worldDownload').onclick = async () => {
      const path = list.value;
      try {
        const bytes = await runtime.asset(path);
        const link = document.createElement('a');
        link.href = URL.createObjectURL(new Blob([bytes], {type:'application/octet-stream'}));
        link.download = path.split('/').pop();
        link.click();
        setTimeout(() => URL.revokeObjectURL(link.href), 30000);
      } catch (e) { status.textContent = String(e); }
    };
    edit.onclick = async () => {
      const {path, sha256} = selectedAsset();
      try {
        const source = await runtime.asset(path);
        if (runtime.snapshot().frozen) await editCopy(JSON.parse(new TextDecoder().decode(source)), sha256);
      } catch (e) { status.textContent = String(e); }
    };
  }

  function controls() {
    const state = runtime?.snapshot();
    const frozen = state?.frozen;
    $('replaceFile').disabled = $('recoverPrevious').disabled = busy || thinking;
    $('liveCancel').disabled = busy;
    $('worldEdit').disabled = !frozen || busy || thinking;
    $('liveSave').disabled = busy || thinking || invalidSnapshot(state) ||
      !['running','waiting_for_action'].includes(state?.status);
    $('liveFork').hidden = !frozen || !state?.target?.run_id;
    $('liveFork').disabled = $('liveSave').disabled || !!state?.error;
    $('liveHtml').hidden = !globalThis.exportLiveHtml;
    $('liveHtml').disabled = $('liveSave').disabled || state?.status !== 'running';
    $('liveStep').hidden = !frozen || state.status !== 'running';
    $('liveResume').hidden = !frozen;
    $('liveCancel').hidden = !!active || frozen || state?.status !== 'running';
    $('liveStep').disabled = $('liveResume').disabled = busy;
    if (state) $('liveTick').textContent = (frozen ? 'Paused · ' : '') + 'Tick ' + state.tick;
    const idle = !frozen && state?.status === 'waiting_for_action' && !state.error && !busy;
    $('toolPanel').hidden = !runtime?.cartesian;
    $('toolPanel').disabled = !idle;
    attach.hidden = !!active || !!runtime?.cartesian;
    attach.disabled = !idle || !selected;
    $('agentForm').hidden = !active;
    const ready = idle && !!active && !thinking && !pending;
    for (const field of fields) field.disabled = !ready;
    send.disabled = $('agentAsk').disabled = !ready;
    editor.enable(ready);
    $('agentFile').disabled = $('agentPrompt').disabled = thinking;
    stop.disabled = busy || !active || frozen;
    stop.textContent = state?.status === 'running' ? 'Cancel run' : 'End session';
  }
  async function command(request, accepted, rejected) {
    if (busy) return;
    busy = true;
    controls();
    try {
      const result = await runtime.agent(request);
      accepted(result);
    } catch (e) {
      rejected?.();
      status.textContent = e.message;
    } finally {
      busy = false;
      controls();
    }
  }

  function select(copy, button) {
    selected = copy;
    viewer.select(copy.axes.map(a => a.body));
    if (!active) showHistory(copy);
    for (const b of $('parts').children) {
      b.classList.toggle('selected', b === button);
      b.setAttribute('aria-pressed', String(b === button));
    }
    $('fixture').textContent = 'Selected · ' + copy.instance_id;
    controls();
  }

  let factoryRevision;
  function showFactory(state) {
    if (!state) return;
    $('factoryPanel').hidden = false;
    $('factoryStatus').textContent = state.name + ' · Tick ' + state.tick + ' · ' + state.status.replaceAll('_', ' ');
    // Render the Rust projection only on inventory, schedule or binding changes.
    const revision = [state.receipts.length, state.in_flight].join('/');
    if (revision === factoryRevision) return;
    factoryRevision = revision;
    const rows = document.createDocumentFragment();
    function line(text, tag = 'small') {
      const node = document.createElement(tag);
      node.textContent = text;
      rows.append(node);
    }
    const amounts = entries => entries.map(a => a.quantity + ' ' + a.unit + ' ' + a.material).join(', ');
    line('On hand', 'strong');
    line(amounts(state.balances) || 'Empty');
    for (const [id, items] of Object.entries(state.inventory)) {
      const location = state.ledger.active[id];
      line(id + ' · ' + amounts(items) + (location.at ? ' at ' + location.at : ' inside ' + location.inside));
    }
    line('Reservations', 'strong');
    for (const [id, job] of Object.entries(state.running)) {
      const goal = state.goals[id];
      const end = goal ? (state.in_flight === id ? 'in motion' : 'awaiting move') : 'until tick ' + job.until;
      line(id + ' · ' + job.resource + ' · ' + end + ' · ' + job.locks.join(', '));
      if (goal) line(Object.entries(goal).map(([axis, value]) => axis + ' = ' + value).join(', '));
    }
    if (!Object.keys(state.running).length) line('None');
    if (state.held.length) line('Held · ' + state.held.join(', '));
    line('Orders', 'strong');
    line('Pending · ' + (state.pending.join(', ') || 'None'));
    line('Completed · ' + (state.completed.join(', ') || 'None'));
    line('Opening lots', 'strong');
    for (const lot of state.ledger.history.initial) line(lot.source + ' · ' + lot.entity.id);
    $('factoryDetails').replaceChildren(rows);
  }

  let animation;
  function frame() {
    const snap = runtime.snapshot();
    if (lastRevision !== snap.runtime_revision || invalidSnapshot(snap)) {
      lastRevision = snap.runtime_revision;
      showFactory(snap.factory);
      if (snap.error) status.textContent = snap.error;
      for (const line of $('liveReceipts').children) {
        const record = snap.requests.find(r => r.request_id === line.dataset.request);
        if (record) line.textContent = (record.target?.instance_id ?? runtime.cartesian?.site) + ' · ' + record.action_id + ' · ' + record.status;
      }
      const receipt = pending && snap.requests?.find(r => r.request_id === pending.id);
      if (receipt && receipt.status !== 'accepted') {
        const {binding, update, program} = pending;
        pending = undefined;
        const measured = receipt.feedback_valid ? describe(binding, Object.fromEntries(
          binding.axes.map(({axis}) => [axis, Number(receipt.feedback.positions[axis].toFixed(3))]))) : '';
        update(receipt.status, receipt, measured);
        showHistory(active || selected);
        const line = document.createElement('small');
        line.textContent = binding.instance_id + ' · ' + receipt.status + (measured ? ' · ' + measured : '');
        line.dataset.request = receipt.request_id;
        line.dataset.session = binding.session_id;
        $('agentHistory').prepend(line);
        if (active === binding && (snap.frozen || busy) && receipt.status === 'completed' && program?.steps.length) {
          savedProgram = {instance:binding.instance_id, steps:program.steps};
          editor.bind(active, program.steps);
        } else if (active === binding && !busy && !snap.error) {
          const completed = receipt.status === 'completed' && receipt.feedback_valid;
          if (completed && program?.steps.length && receipt.target.session_id === binding.session_id) {
            advance(binding, receipt.runtime_revision, program);
          } else {
            status.textContent = completed ? 'Ready for another goal on ' + binding.instance_id + '.'
              : 'Motion stopped · ' + receipt.status;
          }
        }
      }
      controls();
    }
    if (!invalidSnapshot(snap)) animation = requestAnimationFrame(frame);
  }

  const current = $('recoverCurrent'), previous = $('recoverPrevious'), replace = $('replaceFile');
  recovery().then(keys => {
    if (!runtime && keys.includes('current')) current.hidden = false;
    if (keys.includes('previous')) previous.hidden = false;
  }).catch(() => {});

  function remaining() {
    return pending?.program?.steps ?? savedProgram?.steps ?? [];
  }

  async function openWorld(picker, key) {
    if (busy || thinking || (picker && !picker.files.length)) return;
    const old = runtime;
    const fork = key === 'fork';
    if (fork && !old?.snapshot().frozen) return;
    busy = true;
    input.disabled = archive.disabled = current.disabled = previous.disabled = replace.disabled = true;
    $('design').inert = $('library').inert = $('parts').inert = true;
    if (old) controls();
    status.textContent = 'Checking world…';
    let candidate, staged, backup, instances, files;
    try {
      if (fork) {
        // Stage the frozen child before committing either recovery slot.
        ({parent:backup, child:files} = await old.checkpoint('fork', remaining()));
      } else if (old) {
        // Stop the worker clock before any file, database or engine work.
        await old.checkpoint('freeze');
        backup = await old.checkpoint('save', remaining());
        await recovery({write:{current:backup}});
      }
      if (key && !fork) {
        files = await recovery({read:key});
        if (!(files instanceof Uint8Array)) throw Error('Recovery checkpoint unavailable.');
      } else if (picker === input) {
        files = await readCell(input.files);
      } else if (picker) {
        const file = picker.files[0];
        if (file.size > 256 * 1024 * 1024) throw Error('Checkpoint exceeds 256 MiB.');
        files = new Uint8Array(await file.arrayBuffer());
      }
      candidate = await load(files);
      const discovery = await candidate.agent({op:'discover'});
      if (discovery.active) throw Error('Expected a world without an active session.');
      instances = discovery.instances;
      if (!instances.length && !candidate.cartesian) throw Error('No authorized position controls in this workcell.');
      staged = stage(candidate, candidate.axes);
      if (old) {
        await recovery({write:{previous:backup, current:files}, validate:staged.validate});
        previous.hidden = false;
      }
      viewer = staged.commit();
    } catch (e) {
      staged?.discard();
      candidate?.dispose();
      const state = old?.snapshot();
      status.textContent = (state?.frozen ? 'World kept at tick ' + state.tick + '. ' : '') + (e.message || String(e));
      if (!old) $('design').inert = $('library').inert = false;
      return;
    } finally {
      if (picker) picker.value = '';
      busy = false;
      $('parts').inert = false;
      input.disabled = archive.disabled = current.disabled = previous.disabled = replace.disabled = false;
      if (old) controls();
    }

    runtime = candidate;
    old?.dispose();
    active = selected = pending = lastRevision = factoryRevision = undefined;
    fields = [];
    editor.clear();
    savedProgram = runtime.pendingProgram;
    for (const id of ['parts','agentHistory','agentArchive','liveReceipts','factoryDetails','agentAxes','worldAsset'])
      $(id).replaceChildren();
    for (const id of ['factoryPanel','historyPanel','worldPanel','cellPicker','recoverCurrent']) $(id).hidden = true;
    $('agentLoad').hidden = false;
    $('swapPanel').open = false;
    worldFiles();
    for (const copy of instances) {
      const button = document.createElement('button');
      button.textContent = copy.instance_id + ' · ' + copy.axes.map(a => a.axis).join(', ');
      button.dataset.instance = copy.instance_id;
      button.setAttribute('aria-pressed','false');
      button.onclick = () => select(copy,button);
      $('parts').append(button);
    }
    const info = runtime.cartesian || instances[0];
    $('cellName').textContent = info.scene_id + ' · Revision ' + info.scene_revision;
    const {target, lineage} = runtime.snapshot();
    const parent = lineage?.at(-1);
    $('liveRun').hidden = !target?.run_id;
    $('liveRun').textContent = target?.run_id ? 'Run ' + target.run_id : '';
    $('liveLineage').hidden = !parent;
    $('liveLineage').textContent = parent ? 'Forked from ' + parent.parent_run_id + ' at tick ' + parent.fork_tick : '';
    $('liveLineage').title = parent ? 'Parent SHA-256 ' + parent.parent_sha256 : '';
    if (runtime.cartesian) {
      for (const id of ['toolX','toolY','toolZ','toolId']) $(id).value = '';
      $('toolReading').textContent = '';
    }
    if (runtime.snapshot().frozen) {
      status.textContent = runtime.cartesian ? 'Checkpoint paused. Resume to use the simulated tool.' :
        'Checkpoint paused. Resume to continue this simulation. Start a fresh session for new goals.';
      if (savedProgram?.steps.length) status.textContent += ' ' + savedProgram.steps.length +
        ' remaining steps for ' + savedProgram.instance + ' await review.';
      for (const request of runtime.snapshot().requests) {
        const line = document.createElement('small');
        line.dataset.request = request.request_id;
        $('liveReceipts').append(line);
      }
    } else status.textContent = runtime.cartesian ? 'Ready for a simulated tool move.' :
      'Select a machine to start a local position agent.';
    controls();
    if (!old) frame();
  }
  archive.onchange = input.onchange = replace.onchange = event => openWorld(event.target);
  current.onclick = () => openWorld(null, 'current');
  previous.onclick = () => openWorld(null, 'previous');
  $('liveFork').onclick = () => openWorld(null, 'fork');

  // Live journals belong to this workcell worker, never the standalone IndexedDB slot.
  globalThis.formaLiveInventory = async input => {
    if (!runtime || busy || thinking || !runtime.snapshot().frozen)
      throw Error("Open a frozen workcell first.");
    if (typeof input !== "string") throw TypeError("Expected inventory request JSON text");
    return runtime.liveInventory(input);
  };

  async function checkpoint(op) {
    if (!runtime || busy || thinking) return;
    busy = true;
    controls();
    try {
      const html = op === 'html';
      const bytes = await runtime.checkpoint(html ? 'save' : op, remaining());
      const snap = runtime.snapshot();
      if (html || op === 'save') {
        const link = document.createElement('a');
        link.href = URL.createObjectURL(new Blob([html ? await globalThis.exportLiveHtml(bytes, runtime) : bytes], {type:html?'text/html':'application/zip'}));
        link.download = 'workcell-tick-' + snap.tick + (html ? '.html' : '.forma.zip');
        link.click();
        setTimeout(() => URL.revokeObjectURL(link.href), 30000);
        status.textContent = 'Paused at tick ' + snap.tick + '. Check the download before closing.';
      } else {
        status.textContent = snap.frozen ? 'Paused at tick ' + snap.tick :
          runtime.cartesian ? 'Ready for a simulated tool move.' :
          'Simulation resumed. Select a machine to start a new session when idle.';
      }
    } catch (error) {
      const message = error.message || String(error);
      status.textContent = op === 'html' ? 'Live HTML export failed. ' + message : message;
    } finally {
      busy = false;
      controls();
    }
  }
  $('liveHtml').onclick = () => checkpoint('html');
  $('liveSave').onclick = () => checkpoint('save');
  $('liveStep').onclick = () => checkpoint('step');
  $('liveCancel').onclick = () => {
    runtime.cancel();
    status.textContent = 'Run cancelled. Reopen a checkpoint to continue from its saved tick.';
  };
  $('liveResume').onclick = () => checkpoint('resume');

  async function tool(op) {
    if (busy || !runtime?.cartesian || runtime.snapshot().frozen) return;
    const point = ['toolX','toolY','toolZ'].map(id=>$(id).valueAsNumber);
    if (op==='move' && !point.every(Number.isFinite)) {
      status.textContent = 'Enter all three scene coordinates.';
      return;
    }
    busy = true;
    controls();
    try {
      const {receipt,observation} = await runtime.moveTool({op,point,
        id:$('toolId').value.trim() || crypto.randomUUID(),samples:$('toolSamples').valueAsNumber,
        revision:runtime.snapshot().runtime_revision});
      $('toolReading').textContent = 'Measured XYZ · ' + observation.tcp_scene_m.map(x=>x.toFixed(6)).join(', ');
      status.textContent = receipt ? receipt.request_id + ' · ' + receipt.status : 'Hold completed.';
      if (receipt) $('toolId').value = '';
    } catch (error) { status.textContent = error.message; }
    finally { busy=false; controls(); }
  }
  $('toolMove').onclick=()=>tool('move');
  $('toolHold').onclick=()=>tool('hold');

  attach.onclick = () => {
    if (!selected || active) return;
    command({op:'attach', instance_id:selected.instance_id, nonce:crypto.randomUUID(),
      revision:runtime.snapshot().runtime_revision}, binding => {
      active = binding;
      $('agentAxes').replaceChildren();
      fields = binding.axes.map(({axis, minimum, maximum, unit}, i) => {
        const label = document.createElement('label'), field = document.createElement('input');
        Object.assign(field, {id:i ? 'agentGoal' + i : 'agentGoal', type:'number',
          required:true, step:'any', min:minimum, max:maximum});
        label.textContent = axis + ' · ' + minimum + '–' + maximum + ' ' + unit;
        label.append(field);
        $('agentAxes').append(label);
        return field;
      });
      editor.bind(binding, savedProgram?.instance === binding.instance_id ? savedProgram.steps : undefined);
      showHistory(binding);
      $('agentPrompt').value = '';
      $('agentBound').textContent = 'Bound to ' + binding.instance_id;
      status.textContent = 'Changing the selection keeps this session on ' + binding.instance_id + '.';
    });
  };
  function readGoal() {
    if (!active || !fields.every(field => field.reportValidity())) return;
    return fields.length === 1 ? fields[0].valueAsNumber :
      Object.fromEntries(active.axes.map(({axis}, i) => [axis, fields[i].valueAsNumber]));
  }
  function play(steps, name) {
    const binding = active, revision = runtime.snapshot().runtime_revision;
    command({op:'validate_program', session_id:binding.session_id, revision, steps}, () => {
      // Run after command() releases its lock. The validated copy stays private.
      queueMicrotask(() => advance(binding, revision, {steps, name, total:steps.length}));
    });
  }
  function advance(binding, revision, program) {
    if (active !== binding || busy || pending) return;
    const goal = program.steps.shift();
    const source = program.name + ' · ' + (program.total - program.steps.length) + '/' + program.total;
    move(binding, revision, goal, source, program);
  }
  function move(binding, revision, position, source, program) {
    const update = journal(binding, position, source);
    return command({op:'goal', session_id:binding.session_id, revision, position}, receipt => {
      update('acknowledged · outcome unconfirmed', receipt);
      savedProgram = undefined;
      pending = {id:receipt.request_id, binding, update, program};
      lastRevision = undefined;
      status.textContent = source + ' · Command accepted for ' + binding.instance_id + '.';
    }, () => {
      update(runtime.snapshot().error ? 'unconfirmed' : 'rejected');
      showHistory(binding);
    });
  }
  $('agentForm').onsubmit = event => {
    event.preventDefault();
    if (!active || busy || thinking || pending) return;
    const goal = readGoal();
    if (goal !== undefined) move(active, runtime.snapshot().runtime_revision, goal, 'Manual');
  };
  $('agentAsk').onclick = async () => {
    const binding = active, file = $('agentFile').files[0], instruction = $('agentPrompt').value.trim();
    if (!binding || busy || thinking || !propose) return;
    if (!file || !instruction) {
      status.textContent = 'Choose a GGUF and enter a position instruction.';
      return;
    }
    thinking = true;
    controls();
    try {
      const reading = await runtime.agent({op:'observe', session_id:binding.session_id});
      if (active !== binding || busy) return;
      status.textContent = 'Running locally for ' + binding.instance_id + '…';
      const ids = binding.axes.map(a => a.axis);
      const schema = ids.length === 1 ? {type:'number'} : {
        type:'object', properties:Object.fromEntries(ids.map(id => [id,{type:'number'}])),
        required:ids, additionalProperties:false,
      };
      const result = await propose(file, {
        model:file.name, temperature:0, seed:42, max_tokens:48 * ids.length, stream:false,
        messages:[
          {role:'system', content:'Return one JSON object with position, ' +
            (ids.length === 1 ? 'an absolute numeric target. ' : 'an object mapping each axis ID to its absolute number. ') +
            'Use the current position and limits in these units. ' + JSON.stringify(reading)},
          {role:'user', content:instruction},
        ],
        response_format:{type:'json_schema',json_schema:{name:'move',strict:true,schema:{
          type:'object', properties:{position:schema}, required:['position'], additionalProperties:false,
        }}},
      });
      if (active !== binding || busy) return;
      if (!validGoal(binding, result?.position) || Object.keys(result).length !== 1)
        throw Error('Invalid position from model.');
      await move(binding, reading.revision, result.position, 'Local model');
    } catch (error) {
      if (active === binding) status.textContent = error.message;
    } finally {
      thinking = false;
      controls();
    }
  };
  stop.onclick = () => {
    if (!active) return;
    command({op:'stop', session_id:active.session_id}, result => {
      active = null;
      showHistory(selected);
      status.textContent = result.status === 'cancelled'
        ? 'Run cancelled. Open a new workcell to restart.' : 'Session ended. The workcell retains its state.';
    });
  };
  window.addEventListener('pagehide', event => {
    if (event.persisted) return;
    active = null;
    cancelAnimationFrame(animation);
    runtime?.dispose();
  });
}
