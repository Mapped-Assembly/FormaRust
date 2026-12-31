import { mountInspector } from './clearance.js';
import { openWorkerRuntime, sceneFactory } from '/runtime/index.js';
import { host } from './host.js';
import { mountAgents, invalidSnapshot } from './agents.js';
import { makeViewer } from './viewer.js';

const $ = (id) => document.getElementById(id);
const bearing = 'Build a brass flanged bushing 64 mm wide, 64 mm high and 60 mm thick with a 24 mm bore.';
const example =
  'Design a mechanical linear positioning stage. Start with a solid steel base 260 mm wide, 110 mm high and 16 mm thick. Mount an aluminum carriage 100 mm wide, 80 mm high and 22 mm thick on the top face of the base with a shallow rectangular pocket. Centre the carriage on the base.';
const carousel = 'Build a mechanical rotary tool carousel. Stack these parts in order from bottom to top. Start with a flared steel pedestal 230 mm wide, 230 mm high and 114 mm thick with a recessed bearing seat. Fit a brass bushing 96 mm wide, 96 mm high and 38 mm thick in the pedestal. Fit a stepped steel spindle 104 mm wide, 104 mm high and 136 mm thick through the bushing. Mount a dished aluminum carrier 308 mm wide, 308 mm high and 58 mm thick with a ring of 8 sockets on the spindle. Fit a tapered steel tool holder 46 mm wide, 46 mm high and 86 mm thick in each socket. Index every tool in turn.';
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
  $('brief').value = $('motion').value === 'part' ? bearing : ['', 'carousel'].includes($('motion').value) ? carousel : $('motion').value === 'xyc' ? inspection : example;
  $('brief').focus();
};
$('revise').onclick = () => {
  sessionStorage.setItem('draft', $('brief').value);
  open('');
};
$('design').onsubmit = async (e) => {
  e.preventDefault();
  $('agentPanel').hidden = true;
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
    if (p.profile?.radius_z_mm) {
      const copies = p.origins_mm.length;
      b.textContent = (copies > 1 ? copies + ' × ' : '') + p.role + ' · ' + p.component.material;
      d.textContent = 'Ø' + p.profile.diameter_mm + ' × ' + p.component.dimensions_mm[2] +
        ' mm · ' + p.profile.radius_z_mm.length + ' edges' +
        (p.features.length ? ' · ' + p.features.length + ' sockets' : '');
    }
    b.append(d);
    b.disabled = !ready;
    b.onclick = () => {
      const select = !b.classList.contains('selected');
      $('parts')
        .querySelectorAll('button')
        .forEach((q) => q.classList.remove('selected'));
      if (select) b.classList.add('selected');
      viewer.select(select ? Array.from({ length: p.origins_mm?.length || 1 },
        (_, k) => 'part_' + (i + k)) : []);
    };
    $('parts').append(b);
  }
}
async function poll() {
  const j = await host.get(id);
  $('brief').value = j.brief;
  $('motion').value = j.motion || '';
  $('calls').textContent = j.model === 'Workbench'?'Regenerated locally':j.model === 'catalog' ? 'Catalog · local' : j.attempts + ' journaled calls';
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
    await load(j);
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
async function load(project) {
  files = new Map(await Promise.all(names.map(async (name) => [name, await host.bytes(id, name)])));
  const decode = (name) => JSON.parse(new TextDecoder().decode(files.get(name)));
  const report = decode('cad.json');
  axes = decode('configuration.json').definition.axes;
  $('track').replaceChildren(...axes.map(() => document.createElement('i')));
  actionIds = decode('task.json').actions.map((a) => a.action_id);
  $('downloads').hidden = false;
  const edited=report.format==='forma.workbench-machine-v1';
  if(host.editMachine){
    const edit=$('workbench');
    edit.textContent='Edit machine';
    edit.className='accent';
    edit.onclick=()=>{
      try{
        host.editMachine();
        if(runtime?.snapshot().status==='running')runtime.pause();
      }catch(e){$('note').textContent=e.message||String(e)}
    };
    if(project.parent){
      const parent=document.createElement('button');
      parent.textContent='Previous revision';
      parent.id='previousRevision';
      parent.onclick=()=>open(project.parent);
      $('files').append(parent);
    }
  }
  for (const [name, label] of [
    ['assembly.step', 'STEP'],
    ['model.xml', 'MJCF'],
    ['machine-package.json', 'Actions'],
    ['configuration.json', 'Drives'],
    ['task.json', 'Task'],
    ['cad.json', 'CAD audit'],
    ...(edited ? [['design.forma.json','Editable design']] : [['source.json', 'Plan'],['frame.json', 'Features']]),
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
    'STEP exported · Review dimensions, materials and motion assumptions before use.';
  if(edited){
    const before=project.before;
    const mass=before?'Mass '+before.mass.toFixed(3)+' → '+report.mass_kg.toFixed(3)+' kg':'Rebuilt from edited solids';
    const stroke=before?.limit&&report.motion==='linear'?' · X limit ±'+before.limit+' → ±'+report.travel_limit+' mm':'';
    $('note').textContent=mass+stroke+' · ideal fixture, contacts off.';
  }
  if (report.manufacturing) {
    const screen = report.manufacturing, pin = report.pin_interface;
    $('note').textContent = 'Minimum spacing ' + screen.minimum_spacing_mm.toFixed(3) +
      ' mm · ' + screen.lower_bound_mm.toFixed(3) + ' mm after allowances. ' +
      (pin ? 'Eight holes · Ø' + (2 * pin.pitch_radius_mm).toFixed(2) +
        ' mm bolt circle. Orange pin is the loaded test fixture. Worst-case radial clearance ' +
        pin.worst_case_clearance_mm.toFixed(3) + ' mm.' :
        'Spindle inspection only. Mating fit and working loads are untested.');
  }
  $('view').hidden = false;
  const turned = report.motion === 'carousel';
  if (turned || (report.motion === 'part' && report.features_and_mates[0].profile.radius_z_mm)) sectionView(report);
  $('explode').hidden = !turned;
  $('datum').title = turned ? 'Fixed tool inspection point' : 'Inspection point over bed centre';
  const datum = turned || actionIds[0].startsWith('align_') ? $('datum') : null;
  viewer = makeViewer($('view'), datum, turned ? report.features_and_mates : null, report.motion === 'part');
  $('explode').onclick = () => {
    const split = viewer.explode();
    $('explode').textContent = split ? 'Assemble' : 'Explode';
    $('fixture').textContent = split ? 'Exploded view · Display only' : report.fixture;
  };
  await reset();
  $('tools').hidden = $('caption').hidden = false;
  $('welcome').hidden = true;
  components(report.features_and_mates);
  animation = requestAnimationFrame(paint);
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
let cell = false, animation;
window.addEventListener('pagehide', event => {
  if (event.persisted) return;
  cancelAnimationFrame(animation);
  viewer?.dispose();
  if (!cell) runtime?.dispose(); // mountAgents owns imported workcells.
});
function stageCell(owner, definitions) {
  const old = $('view'), canvas = old.cloneNode(false);
  const display = makeViewer(canvas, null);
  try {
    display.build(owner.model, owner.frame());
    display.draw(old.clientWidth || 640, old.clientHeight || 480);
    display.check();
  } catch (error) {
    display.dispose();
    throw error;
  }
  const ticks = definitions.map(() => document.createElement('i'));
  return {
    discard: () => display.dispose(),
    validate() {
      if (invalidSnapshot(owner.snapshot())) throw Error(owner.snapshot().error);
      display.check();
    },
    commit() {
      const retired = viewer;
      old.replaceWith(canvas);
      viewer = display;
      runtime = owner;
      axes = definitions;
      previous = null;
      if (!cell) animation = requestAnimationFrame(paint);
      cell = ready = true;
      $('track').replaceChildren(...ticks);
      for (const key of ['library','local','design','buildProgress','welcome','restart','run','explode','workbench','saved']) {
        if ($(key)) $(key).hidden = true;
      }
      for (const key of ['view','assembly','tools','caption']) $(key).hidden = false;
      $('componentTitle').textContent = 'Machines';
      $('fixture').textContent = 'Select a machine';
      $('engine').textContent = 'MuJoCo ' + owner.engineVersion;
      $('agentPanel').querySelector('details').open = true;
      retired?.dispose();
      return display;
    },
  };
}
function paint() {
  if (ready) {
    const snap = runtime.snapshot(),
      f = snap.feedback;
    if (cell && (!f || invalidSnapshot(snap))) {
      $('state').textContent = snap.error || snap.status;
      return;
    }
    if (previous !== snap.status + f.time_s + String(snap.frozen)) {
      previous = snap.status + f.time_s + String(snap.frozen);
      const end = snap.status === 'completed';
      $('time').textContent = f.time_s.toFixed(3) + ' s';
      $('reading').textContent = axes.map((axis, i) => {
        const v = f.positions[axis.axis_id];
        const fraction = Math.max(0, Math.min(1, (v - axis.minimum) / (axis.maximum - axis.minimum)));
        $('track').children[i].style.left = (100 * (i + fraction) / axes.length) + '%';
        return axis.label + ' ' + v.toFixed(2) + (axis.unit === 'mm' ? ' mm' : '°');
      }).join('  ·  ');
      const pinForce = f.observations?.['geom:load_pin:normal_force_n'];
      if (Number.isFinite(pinForce)) {
        const force = end ? Math.max(...snap.receipts.map(r => r.observations['geom:load_pin:normal_force_n'])) : pinForce;
        $('reading').textContent += (end ? ' · Max dwell pin force ' : ' · Pin ') + force.toFixed(2) + ' N';
      }
      if (!cell) $('receipt').textContent =
        snap.receipts.length + ' / ' + actionIds.length + ' actions verified';
      if (!cell) $('state').textContent = end
        ? 'Complete'
        : snap.status + ' · ' + (actionIds[snap.action_index] || '');
      if (cell) {
        $('receipt').textContent = snap.requests.filter(r => r.status === 'completed').length + ' verified';
        $('state').textContent = snap.frozen ? 'Paused' : snap.status === 'waiting_for_action' ? 'Ready' : snap.status;
      }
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
  animation = requestAnimationFrame(paint);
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
  $('library').hidden = true;
  $('projects').value = id;
  $('brief').readOnly = true;
  $('motion').disabled = true;
  $('example').hidden = $('build').hidden = true;
  await poll();
}
// A separate read-only scene keeps diagnostic poses out of the active project.
async function inspectClearance() {
  const launch = $('clearance');
  launch.disabled = true;
  const dialog = document.createElement('dialog');
  dialog.id = 'clearance-dialog';
  dialog.setAttribute('aria-label','Clearance inspector');
  const container = document.createElement('div');
  container.id = 'clearance-root';
  dialog.append(container);
  document.body.append(dialog);
  try {
    const [create, input] = await Promise.all([sceneFactory(),host.clearanceExample()]);
    dialog.showModal();
    const dispose = mountInspector(container,create,[{name:'Rotating plate',input}],{
      leave:()=>dialog.close(), exportHtml:host.exportClearance,
    });
    dialog.onclose = () => {
      dispose();
      dialog.remove();
      launch.disabled = false;
    };
  } catch (error) {
    dialog.remove();
    launch.disabled = false;
    fail(error);
  }
}
async function init() {
  const config = await host.list();
  $('clearance').onclick = inspectClearance;
  $('clearance').disabled = false;
  $('engine').textContent = config.model + ' · local';
  for (const p of config.projects) $('projects').add(new Option(p.brief.slice(0, 65), p.id));
  if (id) {
    await show();
  } else {
    $('agentPanel').hidden = false;
    mountAgents(data => openWorkerRuntime(data, 'machine-package.json', null, host.embedded), stageCell, host.propose, host.editCopy);
    if (host.recipes) setupLibrary();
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

// Exact axial section through socket one at the STEP home pose. Spacing
// checks ensure each holder either lies on this diameter or clears it.
function sectionView(report) {
  const rows = report.features_and_mates;
  const panel = $('sectionView');
  const button = $('section');
  button.hidden = false;
  const width = Math.max(...rows.map(p => p.profile.diameter_mm));
  const top = Math.max(...rows.map(p => p.origins_mm[0][2] + p.component.dimensions_mm[2]));
  const unit = Math.max(width, top) / 300;
  const svg = document.createElementNS('http://www.w3.org/2000/svg', 'svg');
  const add = (parent, tag, attrs) => {
    const node = document.createElementNS(svg.namespaceURI, tag);
    for (const [key, value] of Object.entries(attrs)) node.setAttribute(key, value);
    parent.append(node);
    return node;
  };
  svg.setAttribute('viewBox', [-width/2 - unit*12, -top - unit*42, width + unit*102, top + unit*84].join(' '));
  svg.setAttribute('width', '100%');
  svg.setAttribute('height', '100%');
  panel.replaceChildren(svg);
  const ink = ['#839ab7','#f8be58','#dae8f2','#4ed7cc','#b5cbdc'];
  const defs = add(svg, 'defs', {});
  for (const [i, p] of rows.entries()) {
    const pattern = add(defs, 'pattern', { id: 'hatch'+i, patternUnits:'userSpaceOnUse',
      width: 3*unit, height: 3*unit, patternTransform: 'rotate('+(i%2 ? 45 : -45)+')' });
    add(pattern, 'rect', {width:3*unit, height:3*unit, fill:ink[i], opacity:0.22});
    add(pattern, 'path', {d:'M0 0 V'+(3*unit), stroke:ink[i], 'stroke-width':unit*0.5});
    for (const [x, y, z] of p.origins_mm) {
      if (Math.abs(y) > 1e-6) continue;
      for (const sign of [-1, 1]) {
        const path = p.profile.radius_z_mm.map(([r,h]) => [x+sign*r, -z-h]);
        for (const cut of p.features) {
          const [u,v] = cut.offset_mm;
          if (Math.abs(v)>1e-6 || u*sign<0) continue;
          const w = sign * cut.diameter_mm / 2;
          const lip = -z-p.component.dimensions_mm[2], base = lip + cut.depth_mm;
          // Replace the mouth along the deck so the opening has no false edge.
          const i = path.findIndex(([a,b], j) => b === lip && path[j+1]?.[1] === lip &&
            a*sign > Math.abs(u) && path[j+1][0]*sign < Math.abs(u));
          if (i >= 0) path.splice(i+1, 0, [u+w,lip],[u+w,base],[u-w,base],[u-w,lip]);
        }
        const d = 'M'+path.map(pair => pair.join(' ')).join(' L')+' Z';
        add(svg, 'path', {d, 'fill-rule':'evenodd', fill:'url(#hatch'+i+')',
          stroke:ink[i], 'stroke-width':0.4*unit});
      }
    }
    const x = width/2 + 12*unit, y = -top/2 + ((rows.length-1)/2-i)*19*unit;
    add(svg, 'rect', { x, y:y-5*unit, width:6*unit, height:6*unit, fill:ink[i] });
    add(svg, 'text', { x:x+10*unit, y, fill:ink[i], 'font-size':7*unit }).textContent = p.role;
  }
  add(svg, 'path', { d:'M0 '+(6*unit)+' V'+(-top-6*unit), stroke:'#e19154',
    'stroke-width':0.5*unit, 'stroke-dasharray':[7*unit,2*unit,unit,2*unit].join(' ') });
  add(svg, 'text', { x:-width/2, y:-top-14*unit, fill:'#d5e7f1', 'font-size':7*unit })
    .textContent = 'AXIAL SECTION   /   HOME POSE     ·     Ø' + width + ' × ' + top.toFixed(2) + ' mm';
  button.onclick = () => {
    panel.hidden = !panel.hidden;
    button.textContent = panel.hidden ? 'Section' : 'Back to 3D';
    for (const id of ['iso','top','zoomin','zoomout','caption']) $(id).hidden = !panel.hidden;
    $('explode').hidden = !panel.hidden || report.motion !== 'carousel';
  };
}


// Operator-specified parts and on-device inference share the Studio journal.
function setupLibrary() {
  const recipes = host.recipes();
  $('library').hidden = false;
  $('recipeCount').textContent = recipes.length + ' designs';
  const field = $('recipe');
  for (const r of recipes) field.add(new Option(r.name, r.name));
  const get = () => recipes[field.selectedIndex];
  function update() {
    const r = get();
    const round = !!r.section || (r.corner === 50 && r.size[0] === r.size[1]);
    $('widthLabel').textContent = round ? 'Ø outer' : 'Width';
    $('heightField').hidden = round;
    $('depthLabel').textContent = r.section ? 'Length' : 'Thickness';
    $('boreField').hidden = !r.bore;
    $('partError').hidden = true;
    $('alloy').value = r.material;
    ['partWidth','partHeight','partDepth'].forEach((k,i) => $(k).value = r.size[i]);
    $('partBore').value = r.bore;
  }
  field.onchange = update;
  update();
  const number = (id) => Number($(id).value);
  function size() {
    const w = number('partWidth');
    return [w, $('heightField').hidden ? w : number('partHeight'), number('partDepth')];
  }
  $('asBrief').onclick = () => {
    const [w,h,t] = size();
    const suffix = get().bore ? ' with a ' + number('partBore') + ' mm bore' : '';
    $('motion').value = 'part';
    $('brief').value = ($('alloy').value === 'aluminum' ? 'Build an ' : 'Build a ') + $('alloy').value + ' ' + field.value + ' ' +
      w + ' mm wide, ' + h + ' mm high and ' + t + ' mm thick' + suffix + '.';
    $('brief').focus();
  };
  $('makePart').onclick = async () => {
    $('makePart').disabled = true;
    try {
      open(await host.makePart(field.value, $('alloy').value, size(), number('partBore')));
    } catch (error) {
      $('partError').textContent = error.message || String(error);
      $('partError').hidden = false;
      $('makePart').disabled = false;
    }
  };
}
