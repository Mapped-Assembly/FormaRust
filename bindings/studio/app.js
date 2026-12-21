import { openWorkerRuntime } from '/runtime/index.js';
import { host } from './host.js';
import { makeViewer } from './viewer.js';

const $ = (id) => document.getElementById(id);
const example =
  'Design a mechanical linear positioning stage. Start with a solid steel base 260 mm wide, 110 mm high and 16 mm thick. Mount an aluminum carriage 100 mm wide, 80 mm high and 22 mm thick on the top face of the base with a shallow rectangular pocket. Centre the carriage on the base.';
const inspection = 'Build a mechanical XYC inspection stage with X and Y slides and a rotary C table. Stack these parts in order from bottom to top. Start with a rounded steel bed 560 mm wide, 420 mm high and 24 mm thick with a 4 by 2 grid of obround through slots. Mount a rounded aluminum X slide 300 mm wide, 400 mm high and 28 mm thick with a 2 by 4 grid of round through holes on the bed. Mount a solid rounded steel Y slide 268 mm wide, 228 mm high and 22 mm thick on the X slide. Mount a circular brass turntable 216 mm wide, 216 mm high and 24 mm thick with a ring of 16 round through holes on the Y slide. Fit a circular nylon inspection tray 182 mm wide, 182 mm high and 16 mm thick with a ring of 12 circular pockets on the turntable. Align every pocket to the inspection point over the bed center.';
let id = location.hash.slice(1);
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
  axes,
  actionIds,
  previous,
  ready = false;
function progress(n) {
  document
    .querySelectorAll('li')
    .forEach((el, i) => (el.className = i < n ? 'ok' : i === n ? 'current' : ''));
}
function fail(err) {
  $('note').textContent = err.message || String(err);
  $('note').className = 'error';
  $('title').textContent = 'Build needs attention';
  $('hint').textContent = host.embedded
    ? 'Select your local GGUF and resume, or edit the brief as a new design.'
    : 'Check the build log and the local model. You can revise your brief as a new project.';
  $('revise').hidden = false;
}
function open(key) {
  location.hash = key;
  location.reload();
}
$('new').onclick = () => open('');
$('projects').onchange = (e) => open(e.target.value);
$('example').onclick = () => {
  $('brief').value = ['', 'xyc'].includes($('motion').value) ? inspection : example;
  $('brief').focus();
};
$('revise').onclick = () => {
  sessionStorage.setItem('draft', $('brief').value);
  open('');
};
$('design').onsubmit = async (e) => {
  e.preventDefault();
  $('build').disabled = true;
  $('saved').hidden = true;
  try {
    const project = await host.start($('brief').value.trim(), $('motion').value);
    if (!host.embedded) return open(project.id);
    $('note').className = '';
    $('revise').hidden = true;
    id = project.id;
    location.hash = id;
    $('projects').add(new Option($('brief').value.slice(0, 65), id));
    await show();
  } catch (e) {
    fail(e);
    $('build').disabled = false;
  }
};
$('resume').onclick = async () => {
  $('resume').disabled = true;
  try {
    await host.resume(id);
    if (!host.embedded) return location.reload();
    $('resume').hidden = $('revise').hidden = true;
    $('note').className = '';
    await poll();
  } catch (e) {
    fail(e);
    $('resume').disabled = false;
  }
};
function link(name, label) {
  const a = document.createElement('a');
  a.href = host.href(id, name);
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
      (p.profile?.diameter_mm ? 'Ø' + p.profile.diameter_mm + ' · ' :
        p.profile?.corner_radius_mm ? 'R' + p.profile.corner_radius_mm + ' · ' : '') +
      (p.features.length > 2 && p.features.every((f) => f.kind === p.features[0].kind)
        ? p.features.length + (p.features[0].kind === 'pocket' ? ' pockets' :
          p.features[0].shape === 'circle' ? ' bores' :
          p.features[0].shape === 'obround' ? ' slots' : ' through cuts')
        : p.features.map((f) => f.kind).join(', ') || 'solid');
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
  const j = await host.get(id);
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
    j.parts?.map((p) => p.id).join('   /   ') ||
    (host.embedded
      ? 'Saved in this browser · Keep the tab open to continue.'
      : 'The build continues if this tab closes.');
  const finding =
    j.cad_findings?.filter((v) => !v.endsWith(': Interrupted')).at(-1) || j.findings?.at(-1);
  $('note').textContent = finding ? 'Retrying · ' + finding : 'Validating each response in Rust…';
  if (j.info) $('hint').textContent = j.info;
  if (j.done) {
    await load();
    return;
  }
  if (!j.busy) {
    $('resume').disabled = false;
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
  files = new Map(await Promise.all(names.map(async (name) => [name, await host.bytes(id, name)])));
  const decode = (name) => JSON.parse(new TextDecoder().decode(files.get(name)));
  const report = decode('cad.json');
  axes = decode('configuration.json').definition.axes;
  $('track').replaceChildren(...axes.map(() => document.createElement('i')));
  actionIds = decode('task.json').actions.map((a) => a.action_id);
  $('downloads').hidden = false;
  for (const [name, label] of [
    ['assembly.step', 'STEP'],
    ['model.xml', 'MJCF'],
    ['machine-package.json', 'Actions'],
    ['configuration.json', 'Drives'],
    ['task.json', 'Task'],
    ['cad.json', 'CAD audit'],
    ['source.json', 'Plan'],
    ['frame.json', 'Features'],
  ])
    link(name, label);
  for (const name of host.partFiles?.() || []) link(name, name.slice(4));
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
  viewer = makeViewer($('view'), actionIds[0].startsWith('align_') ? $('datum') : null);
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
  runtime = await openWorkerRuntime(files, 'machine-package.json', 'task.json', host.embedded);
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
      const end = snap.status === 'completed';
      $('time').textContent = f.time_s.toFixed(3) + ' s';
      $('reading').textContent = axes.map((axis, i) => {
        const v = f.positions[axis.axis_id];
        const fraction = Math.max(0, Math.min(1, (v - axis.minimum) / (axis.maximum - axis.minimum)));
        $('track').children[i].style.left = (100 * (i + fraction) / axes.length) + '%';
        return axis.label + ' ' + v.toFixed(2) + (axis.unit === 'mm' ? ' mm' : '°');
      }).join('  ·  ');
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
async function show() {
  if (!/^[0-9a-f-]{36}$/.test(id)) throw Error('Invalid project id');
  $('projects').value = id;
  $('brief').readOnly = true;
  $('motion').disabled = true;
  $('example').hidden = $('build').hidden = true;
  await poll();
}
async function init() {
  const config = await host.list();
  $('engine').textContent = config.model + ' · local';
  for (const p of config.projects) $('projects').add(new Option(p.brief.slice(0, 65), p.id));
  if (id) {
    await show();
  } else {
    if (host.importSaved && $('saved-machine')) {
      $('saved').hidden = false;
      $('saved').onclick = async () => {
        $('saved').disabled = true;
        try {
          open(await host.importSaved());
        } catch (e) {
          fail(e);
          $('saved').disabled = false;
        }
      };
    }
    $('brief').value = sessionStorage.getItem('draft') || '';
    sessionStorage.removeItem('draft');
  }
}
init().catch(fail);
