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
  if (!config.instance_controls) throw Error('No instance controls in this package.');
  for (const {path} of config.artifacts) {
    if (files.has(path)) throw Error('Duplicate workcell file ' + path);
    await read(path, 128 * 1024 * 1024);
  }
  return {files, axes:config.definition.axes};
}

export function mountAgents(load, activate, propose) {
  const input = $('cellFiles'), status = $('agentStatus'), attach = $('agentAttach'),
    goal = $('agentGoal'), send = $('agentSend'), stop = $('agentStop');
  let runtime, viewer, selected, active, busy = false, lastRevision, lastReceipt, thinking = false;
  $('agentModel').hidden = !propose;

  function controls() {
    const state = runtime?.snapshot();
    const idle = state?.status === 'waiting_for_action' && !state.error && !busy;
    attach.hidden = !!active;
    attach.disabled = !idle || !selected;
    $('agentForm').hidden = !active;
    goal.disabled = send.disabled = $('agentAsk').disabled = !idle || !active || thinking;
    $('agentFile').disabled = $('agentPrompt').disabled = thinking;
    stop.disabled = busy || !active;
    stop.textContent = state?.status === 'running' ? 'Cancel run' : 'End session';
  }
  async function command(request, accepted) {
    if (busy) return;
    busy = true;
    controls();
    try {
      const result = await runtime.agent(request);
      accepted(result);
    } catch (e) {
      status.textContent = e.message;
    } finally {
      busy = false;
      controls();
    }
  }

  function select(copy, button) {
    selected = copy;
    viewer.select([copy.body]);
    for (const b of $('parts').children) {
      b.classList.toggle('selected', b === button);
      b.setAttribute('aria-pressed', String(b === button));
    }
    $('fixture').textContent = 'Selected · ' + copy.instance_id;
    controls();
  }

  function frame() {
    const snap = runtime.snapshot();
    if (lastRevision !== snap.runtime_revision || snap.error) {
      lastRevision = snap.runtime_revision;
      if (snap.error) status.textContent = snap.error;
      const receipt = snap.requests?.find(r => r.request_id === lastReceipt);
      if (receipt && receipt.status !== 'accepted') {
        const line = document.createElement('small');
        const target = receipt.target;
        const measured = receipt.feedback_valid && receipt.feedback?.positions?.[target.axis];
        line.textContent = target.instance_id + ' · ' + receipt.status +
          (Number.isFinite(measured) ? ' · ' + measured.toFixed(3) + ' ' + target.unit : '');
        line.dataset.request = receipt.request_id;
        line.dataset.session = target.session_id;
        $('agentHistory').prepend(line);
        if (active?.session_id === target.session_id) status.textContent = receipt.status === 'completed'
          ? 'Ready for another goal on ' + target.instance_id + '.' : 'Motion stopped · ' + receipt.status;
        lastReceipt = undefined;
      }
      controls();
    }
    if (!snap.error) requestAnimationFrame(frame);
  }

  input.onchange = async () => {
    if (!input.files.length || runtime) return;
    input.disabled = true;
    $('design').inert = $('library').inert = true;
    status.textContent = 'Checking machine bindings…';
    let candidate;
    try {
      const {files,axes} = await readCell(input.files);
      candidate = await load(files);
      const {instances} = await candidate.agent({op:'discover'});
      if (!instances.length) throw Error('No authorized position controls in this workcell.');
      viewer = activate(candidate, axes);
      runtime = candidate;
      $('parts').replaceChildren();
      for (const copy of instances) {
        const button = document.createElement('button');
        button.textContent = copy.instance_id + ' · ' + copy.axis;
        button.dataset.instance = copy.instance_id;
        button.setAttribute('aria-pressed','false');
        button.onclick = () => select(copy,button);
        $('parts').append(button);
      }
      $('agentLoad').hidden = false;
      $('cellPicker').hidden = true;
      $('cellName').textContent = instances[0].scene_id + ' · Revision ' + instances[0].scene_revision;
      status.textContent = 'Select a machine to start a local position agent.';
      controls();
      frame();
    } catch (e) {
      candidate?.dispose();
      status.textContent = e.message;
      input.value = '';
      input.disabled = false;
      $('design').inert = $('library').inert = false;
    }
  };

  attach.onclick = () => {
    if (!selected || active) return;
    command({op:'attach', instance_id:selected.instance_id, nonce:crypto.randomUUID(),
      revision:runtime.snapshot().runtime_revision}, binding => {
      active = binding;
      goal.min = binding.minimum;
      goal.max = binding.maximum;
      goal.value = $('agentPrompt').value = '';
      $('agentBound').textContent = 'Bound to ' + binding.instance_id + ' · ' + binding.axis;
      $('agentUnit').textContent = 'Goal · ' + binding.minimum + '–' + binding.maximum + ' ' + binding.unit;
      status.textContent = 'Changing the selection keeps this session on ' + binding.instance_id + '.';
    });
  };
  function move(binding, revision, position) {
    return command({op:'goal', session_id:binding.session_id, revision, position}, receipt => {
      lastReceipt = receipt.request_id;
      lastRevision = undefined;
      status.textContent = 'Command accepted for ' + binding.instance_id + '.';
    });
  }
  $('agentForm').onsubmit = event => {
    event.preventDefault();
    if (!active || busy || thinking || !goal.reportValidity()) return;
    move(active, runtime.snapshot().runtime_revision, goal.valueAsNumber);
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
      const result = await propose(file, {
        model:file.name, temperature:0, seed:42, max_tokens:48, stream:false,
        messages:[
          {role:'system', content:'Return one JSON object with position, an absolute numeric target. ' +
            'Use the current position and limits in these units. ' + JSON.stringify(reading)},
          {role:'user', content:instruction},
        ],
        response_format:{type:'json_schema',json_schema:{name:'move',strict:true,schema:{
          type:'object', properties:{position:{type:'number'}}, required:['position'], additionalProperties:false,
        }}},
      });
      if (active !== binding || busy) return;
      if (!Number.isFinite(result?.position) || Object.keys(result).length !== 1)
        throw Error('Invalid position from model.');
      await move(binding, reading.revision, result.position);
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
      status.textContent = result.status === 'cancelled'
        ? 'Run cancelled. Open a new workcell to restart.' : 'Session ended. The workcell retains its state.';
    });
  };
  window.addEventListener('pagehide', () => { active = null; runtime?.dispose(); }, {once:true});
}
