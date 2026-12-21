import { openWorkerRuntime } from '/runtime/index.js';
import { makeViewer } from './viewer.js';

const $ = (id) => document.getElementById(id);
const example =
  'Design a mechanical linear positioning stage. Start with a solid steel base 260 mm wide, 110 mm high and 16 mm thick. Mount an aluminum carriage 100 mm wide, 80 mm high and 22 mm thick on the top face of the base with a shallow rectangular pocket. Centre the carriage on the base.';
const id = location.hash.slice(1);
const names = [
  'machine-package.json',
  'task.json',
  'configuration.json',
  'cad.json',
  'assembly.step',
  'model.xml',
];
let viewer,
  runtime,
  files,
  axis,
  actionIds,
  previous,
  ready = false;
const api = async (path, options) => {
  const r = await fetch(path, options);
  if (!r.ok) throw Error((await r.text()).slice(0, 400) || r.statusText);
  return r;
};
const json = async (path, options) => (await api(path, options)).json();
function progress(n) {
  document
    .querySelectorAll('li')
    .forEach((el, i) => (el.className = i < n ? 'ok' : i === n ? 'current' : ''));
}
function fail(err) {
  $('note').textContent = err.message || String(err);
  $('note').className = 'error';
  $('title').textContent = 'Build needs attention';
  $('hint').textContent =
    'Check the build log and the local model. You can revise your brief as a new project.';
  $('revise').hidden = false;
}
function open(key) {
  location.assign('/#' + key);
  location.reload();
}
$('new').onclick = () => open('');
$('projects').onchange = (e) => open(e.target.value);
$('example').onclick = () => {
  $('brief').value = example;
  $('brief').focus();
};
$('revise').onclick = () => {
  sessionStorage.setItem('draft', $('brief').value);
  open('');
};
$('design').onsubmit = async (e) => {
  e.preventDefault();
  $('build').disabled = true;
  try {
    const { id: key } = await json('/jobs', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ brief: $('brief').value, motion: $('motion').value || null }),
    });
    open(key);
  } catch (e) {
    fail(e);
    $('build').disabled = false;
  }
};
$('resume').onclick = async () => {
  $('resume').disabled = true;
  try {
    await json('/jobs/' + id + '/resume', { method: 'POST' });
    location.reload();
  } catch (e) {
    fail(e);
    $('resume').disabled = false;
  }
};
function link(name, label) {
  const a = document.createElement('a');
  a.href = '/jobs/' + id + '/' + name;
  a.download = name;
  a.textContent = label;
  $('files').append(a);
}
function components(parts) {
  $('assembly').hidden = !parts?.length;
  $('parts').replaceChildren();
  for (const [i, p] of (parts || []).entries()) {
    const b = document.createElement('button'),
      d = document.createElement('small');
    b.textContent = p.component.id + ' · ' + p.component.material;
    d.textContent =
      p.component.dimensions_mm.join(' × ') +
      ' mm · ' +
      (p.features.map((f) => f.kind).join(', ') || 'solid');
    b.append(d);
    b.disabled = !ready;
    b.onclick = () => {
      const select = !b.classList.contains('selected');
      $('parts')
        .querySelectorAll('button')
        .forEach((q) => q.classList.remove('selected'));
      if (select) b.classList.add('selected');
      viewer.select(select ? 'part_' + i : null);
    };
    $('parts').append(b);
  }
}
async function poll() {
  const j = await json('/jobs/' + id);
  $('brief').value = j.brief;
  $('motion').value = j.motion || '';
  $('calls').textContent = j.attempts + ' journaled calls';
  components(j.accepted);
  const step = j.done ? 4 : !j.motion ? 0 : j.task ? 1 : j.feature || !j.accepted?.length ? 2 : 3;
  progress(step);
  $('eyebrow').textContent = j.model + ' · ' + (j.motion || 'local inference');
  $('title').textContent = document.querySelectorAll('li')[step].textContent;
  $('hint').textContent = j.feature || j.task || 'Preparing the next step';
  $('tips').textContent =
    j.parts?.map((p) => p.id).join('   /   ') || 'The build continues if this tab closes.';
  const finding =
    j.cad_findings?.filter((v) => !v.endsWith(': Interrupted')).at(-1) || j.findings?.at(-1);
  $('note').textContent = finding ? 'Retrying · ' + finding : 'Validating each response in Rust…';
  if (j.done) {
    await load();
    return;
  }
  if (!j.busy) {
    $('resume').hidden = j.exhausted;
    throw Error(
      [j.error || 'Stopped before completion.', j.cad_findings?.at(-1) || j.findings?.at(-1)]
        .filter(Boolean)
        .join(' '),
    );
  }
  setTimeout(() => poll().catch(fail), 650);
}
async function load() {
  files = new Map(
    await Promise.all(
      names.map(async (name) => [
        name,
        new Uint8Array(await (await api('/jobs/' + id + '/' + name)).arrayBuffer()),
      ]),
    ),
  );
  const decode = (name) => JSON.parse(new TextDecoder().decode(files.get(name)));
  const report = decode('cad.json');
  axis = decode('configuration.json').definition.axes[0];
  actionIds = decode('task.json').actions.map((a) => a.action_id);
  $('downloads').hidden = false;
  for (const [name, label] of [
    ['assembly.step', 'STEP'],
    ['model.xml', 'MJCF'],
    ['cad.json', 'CAD audit'],
    ['source.json', 'Plan'],
    ['frame.json', 'Features'],
  ])
    link(name, label);
  const audit = document.createElement('button');
  audit.textContent = 'Run JSON';
  audit.id = 'audit';
  audit.onclick = () => {
    if (!ready) return;
    const url = URL.createObjectURL(
      new Blob(
        [
          JSON.stringify(
            {
              report: runtime.snapshot(),
              frame: runtime.frame(),
              model: runtime.model,
              engine: runtime.engineVersion,
            },
            null,
            2,
          ),
        ],
        { type: 'application/json' },
      ),
    );
    const a = document.createElement('a');
    a.download = 'simulation.json';
    a.href = url;
    a.click();
    setTimeout(() => URL.revokeObjectURL(url), 5000);
  };
  $('files').append(audit);
  $('mass').textContent = report.mass_kg.toFixed(3) + ' kg';
  $('fixture').textContent = report.fixture;
  $('note').textContent =
    'STEP verified · Review the model’s dimensions, materials and motion assumptions before use.';
  $('view').hidden = false;
  viewer = makeViewer($('view'));
  await reset();
  $('tools').hidden = $('caption').hidden = false;
  $('welcome').hidden = true;
  components(report.features_and_mates);
  requestAnimationFrame(paint);
  runtime.start();
}
async function reset() {
  ready = false;
  $('restart').disabled = $('run').disabled = true;
  runtime?.dispose();
  runtime = await openWorkerRuntime(files, 'machine-package.json', 'task.json');
  viewer.build(runtime.model, runtime.frame());
  previous = null;
  ready = true;
  $('restart').disabled = $('run').disabled = false;
  $('parts')
    .querySelectorAll('button')
    .forEach((b) => b.classList.remove('selected'));
}
function paint() {
  if (ready) {
    const snap = runtime.snapshot(),
      f = snap.feedback;
    if (previous !== snap.status + f.time_s) {
      previous = snap.status + f.time_s;
      const end = snap.status === 'completed',
        v = f.positions[axis.axis_id];
      $('time').textContent = f.time_s.toFixed(3) + ' s';
      $('reading').textContent =
        axis.label + '  ' + v.toFixed(2) + (axis.unit === 'mm' ? ' mm' : '°');
      $('track').firstElementChild.style.left =
        Math.max(0, Math.min(100, (100 * (v - axis.minimum)) / (axis.maximum - axis.minimum))) +
        '%';
      $('receipt').textContent =
        snap.receipts.length + ' / ' + actionIds.length + ' actions verified';
      $('state').textContent = end
        ? 'Complete'
        : snap.status + ' · ' + (actionIds[snap.action_index] || '');
      $('run').textContent = end ? 'Replay' : snap.status === 'running' ? 'Pause' : '▶︎ Run';
      if (snap.error) {
        $('note').textContent = snap.error;
        $('note').className = 'error';
        $('run').disabled = true;
      }
      progress(end ? 5 : 4);
      viewer.frame(runtime.frame());
    }
    viewer.draw();
  }
  requestAnimationFrame(paint);
}
$('run').onclick = async () => {
  try {
    const state = runtime.snapshot().status;
    if (state === 'completed') await reset();
    if (state === 'running') runtime.pause();
    else runtime.start();
  } catch (e) {
    fail(e);
  }
};
$('restart').onclick = () => reset().catch(fail);
$('iso').onclick = () => viewer.view('iso');
$('top').onclick = () => viewer.view('top');
$('zoomin').onclick = () => viewer.scale(1.2);
$('zoomout').onclick = () => viewer.scale(0.83);
async function init() {
  const config = await json('/jobs');
  $('engine').textContent = config.model + ' · local';
  for (const p of config.projects) $('projects').add(new Option(p.brief.slice(0, 65), p.id));
  if (id) {
    if (!/^[0-9a-f-]{36}$/.test(id)) throw Error('Invalid project id');
    $('projects').value = id;
    $('brief').readOnly = true;
    $('motion').disabled = true;
    $('example').hidden = $('build').hidden = true;
    await poll();
  } else {
    $('brief').value = sessionStorage.getItem('draft') || '';
    sessionStorage.removeItem('draft');
  }
}
init().catch(fail);
