import { testTravel } from './travel.js';
import { finishes, preview as finishPreview } from './finish.js';
import { curve, curveEditor } from './curve.js';
import { sheet, sheetEditor } from './surface.js';
import layout from './layout.html';
import style from './style.css';
import { viewport } from './view.js';
import { bearing, clevis, cover, fourBar, freeform, manifold, splinePair, threeAxis } from './example.js';

const label = (k) => k[0].toUpperCase() + k.slice(1);
const round = (x) => Math.round(x * 1000000) / 1000000;
const distance = (a, b) => Math.hypot(a[0] - b[0], a[1] - b[1]);
const fields = {
  preview_steps: 'Preview steps',
  profile: 'Sketch',
  top: 'Upper sketch',
  body: 'Extrusion',
  corner: 'Edge (0 = all)',
  end_radius: 'End radius',
  left: 'Target',
  right: 'Tool',
  offset: 'Radial offset',
  parent: 'Reference',
  closing: 'Closing arc °',
  sweep: 'Arc sweep °',
  angle: 'Heading °',
  length: 'Chord / length',
  bend: 'Midpoint bow X',
};
const captions = {
  curve: 'Spatial NURBS · Orange curves are probes. Select a sheet to find contacts. Export curves separately as STEP wireframes.',
  surface: 'NURBS sheet · Save design keeps the control net and loop IDs. STEP exports the mathematical surface and loops. Simulation requires solids.',
  nurbs:
    'Edit the height and weight of the interior controls. The exact STEP face uses the original rational net. Subdivisions affect display and physics.',
  assembly:
    'Center uses the initial bounding center. Datum uses the exact section origin. Start and End follow the outer rim at each cap. Bore and Shaft require a unique circular interface. Offsets use local mm and axes default to positive Z. Simulation supports rigid inspection.',

  detail: 'Straight crosses a rectangular top along Y. Annular wraps a cylinder. Spacing is center to center. Offset moves the pattern from the middle.',
  pocket: 'Blind cut from the upper face. X and Y are offsets from the stock center.',
  opening: 'Through cut. Depth follows the stock thickness.',
  path: 'Each length and angle drives the next point. Zero sweep draws a line. The final edge returns to the start.',
  rectangle: 'Dimensions drive every use of this centered rectangle.',
  circle: 'The center and radius drive all linked features.',
  extrude: 'Extrude the sketch along +Z.',
  revolve: 'Turn 360° around Z. Sketch X becomes radius plus offset. Sketch Y becomes Z.',
  loft: 'Skin two closed contours. The upper sketch is raised by height.',
  sweep: 'Fixed section along a quadratic path. DX and DY set endpoint displacement.',
  imported: 'STEP stock · Move, combine or round the solid. Original feature history is unavailable.',
  fillet:
    'Pick a highlighted edge or a complete rim. Select a rolling corner for three incident edges. On rims the radius varies from local +X to −X and back. Rolling corners use one radius.',
  chamfer: 'Bevel the vertical edges of an extrusion. Distance is measured along both adjoining edges.',
  boolean: 'Combines both inputs in assembly coordinates. Cut removes the tool from the target.',
};
function save(name, text) {
  const a = document.createElement('a');
  a.href = URL.createObjectURL(new Blob([text]));
  a.download = name;
  a.click();
  setTimeout(() => URL.revokeObjectURL(a.href), 5000);
}
function element(tag, parent, text = '', cls = '') {
  const el = document.createElement(tag);
  el.className = cls;
  el.textContent = text;
  parent.append(el);
  return el;
}
function button(parent, text, click, cls = '') {
  const b = element('button', parent, text, cls);
  b.onclick = click;
  return b;
}
export function mountWorkbench(doc, propose, simulate, initial = null, engine = null, draftKey = location.hash) {
  const root = element('div', document.body);
  root.id = 'wb';
  root.innerHTML = layout;
  element('style', root, style);
  const $ = (key) => root.querySelector('#wb-' + key);
  const inspector = document.getElementById('clearance');
  $('clearance').hidden = !inspector;
  $('clearance').onclick = () => inspector?.click();
  const ink = $('ink'),
    view = viewport($('view'), ink);
  let state,
    blendSource,
    importProperties,
    selected,
    plan = false,
    tool = '',
    anchors = [],
    segments = [],
    cursor,
    drag,
    proposal,
    operation,
    busy = false;
  const prefix = 'forma-workbench-v1';
  const key = prefix + (initial ? draftKey : '');
  // Never replace local data while opening a project or recovering a draft.
  let autosavePaused = true;
  function documentText() {
    return JSON.stringify({ version: 1, nodes: state.nodes, motion: $('motion').value });
  }
  function writeDraft() {
    if (initial && !state.nodes.length) localStorage.removeItem(key);
    else localStorage.setItem(key, documentText());
  }
  function autosave() {
    if (autosavePaused) return;
    try {
      writeDraft();
    } catch {
      note('Local storage unavailable. Use Save design.', true);
    }
  }
  $('motion').onchange = autosave;
  $('simulate').onclick = async () => {
    if (proposal || operation || busy) {
      note('Finish or cancel the pending edit before simulating.', true);
      return;
    }
    if ($('inspector').querySelector('[data-dirty]')) {
      note('Apply & rebuild your changes before simulating.', true);
      return;
    }
    $('simulate').disabled = true;
    try {
      note('Compiling the current solids and drive limits…');
      const files = JSON.parse(doc.machine($('motion').value));
      await simulate(files);
    } catch (e) {
      fail(e);
      $('simulate').disabled = false;
    }
  };
  const grid = () => parseFloat($('grid').value);
  const current = () => state.nodes.find((n) => n.id === selected);
  const isSketch = (id) => !!state.scene.profiles[id];
  function note(text, error = false) {
    $('status').textContent = text;
    $('status').className = error ? 'bad' : '';
  }
  function fail(e) {
    note(e.message || String(e), true);
  }
  function edit(cmd, preview = false, rev = state?.revision || 0) {
    const result = JSON.parse(doc.edit(rev, JSON.stringify(cmd), preview));
    // A report describes exactly the committed STEP import, never a later edit.
    if (!preview) {
      importProperties = null;
      $('properties').hidden = true;
    }
    // Only a rigid move of this terminal fillet guarantees that its entire
    // input history is unchanged. Discard the inspector data on other edits.
    if (!preview && result.patch?.rigid?.id !== blendSource?.fillet) blendSource = null;
    if (!result.patch) return result;
    // A rigid commit sets an absolute XY offset on the unshifted mesh.
    // Rust can supply that mesh once when reopening an already moved part.
    const { patch: { body, rigid, clashes }, ...next } = result;
    const bodies = state.scene.bodies.map(b => {
      if (rigid?.id === b.id) return { ...b, ...rigid };
      return body?.id === b.id ? body : b;
    });
    return { ...next, scene: { ...state.scene, bodies, clashes } };
  }
  function commit(cmd, id = selected, fit = false, rev = state?.revision || 0, motion = 'inspection') {
    if (drag?.node) cancelDrag();
    try {
      state = edit(cmd, false, rev);
      if (cmd.op === 'load') $('motion').value = motion;
      selected = state.nodes.some((n) => n.id === id) ? id : state.nodes.at(-1)?.id;
      operation = null;
      proposal = null;
      resetTool();
      if (cmd.op === 'move') tool = 'move';
      if (cmd.op === 'load' || cmd.op === 'add' || !state.nodes.length) {
        plan = !!selected && isSketch(selected);
        if (plan) view.top();
        else view.iso();
        fit = true;
      }
      if (fit) view.fit(state.scene, plan);
      update();
      const surfaces = state.scene.surfaces?.length || 0;
      const paths = state.scene.paths?.length || 0;
      note('Rebuilt · ' + state.scene.bodies.length + ' solids' + (surfaces ? ' · ' + surfaces + ' sheets' : '') + (paths ? ' · ' + paths + ' curves' : ''));
      autosave();
      return true;
    } catch (e) {
      fail(e);
      return false;
    }
  }
  function resetTool() {
    pending = null;
    anchors = [];
    segments = [];
    cursor = null;
    tool = '';
    clearDrag();
  }
  function select(id) {
    selected = id;
    operation = null;
    proposal = null;
    resetTool();
    update();
  }
  function changeView(sketch) {
    plan = sketch;
    resetTool();
    if (plan) view.top();
    else view.iso();
    view.fit(state.scene, plan);
    draw();
  }
  function nextId() {
    return Math.max(0, ...state.nodes.map((n) => n.id)) + 1;
  }
  function addFeature(kind) {
    const sketches = state.nodes.filter((n) => isSketch(n.id)).map((n) => n.id);
    const solids = state.scene.bodies.map((b) => b.id);
    const profile = sketches.includes(selected) ? selected : sketches.at(-1);
    const body = solids.includes(selected) ? selected : solids.at(-1);
    if (kind === 'assembly') {
      const existing = state.nodes.find((n) => n.feature.kind === 'assembly');
      if (existing) {
        select(existing.id);
        return;
      }
      if (solids.length < 2) {
        note('Add at least two bodies to constrain.', true);
        return;
      }
    }
    const defaults = {
      assembly: {
        grounded: [solids[0]],
        constraints: [{ kind: 'distance', a: solids[0], b: solids[1], value: 50 }],
      },
      nurbs: { patch: freeform() },
      curve: { curve: curve() },
      surface: { surface: sheet() },
      extrude: { profile, height: 15 },
      revolve: {
        profile,
        offset: Math.ceil(Math.max(0, ...(state.scene.profiles[profile] || []).map((p) => -p[0]))) + 5,
      },
      loft: { profile, top: sketches.filter((id) => id !== profile).at(-1), height: 30 },
      sweep: { profile, height: 65, dx: 0, dy: 0, bend: 15 },
      fillet: { body, radius: 2, corner: 0 },
      detail: {body, pattern: {
        profile: state.nodes.some(n=>n.id===state.nodes.find(s=>s.id===body)?.feature.profile && n.feature.kind==='circle')?'annular':'straight',
        direction:'cut', width_mm:2, depth_mm:1, spacing_mm:6, offset_mm:0, count:1,
      }},
      chamfer: { body, distance: 2, corner: 0 },
      boolean: { left: solids.at(-2), right: solids.at(-1), mode: 'cut', exact: true },
    }[kind];
    if (Object.values(defaults).includes(undefined)) {
      note(
        kind === 'loft'
          ? 'Draw two sketches first'
          : kind === 'boolean'
            ? 'Create two solid bodies first'
            : 'body' in defaults
              ? 'Select an extrusion first'
              : 'Draw a closed sketch first',
        true,
      );
      return;
    }
    operation = { id: nextId(), feature: { kind, ...defaults }, pose: {} };
    changeView(false);
    inspect();
    draw();
    note('Choose inputs and apply ' + kind);
  }
  function solveGraph(id, { grounded, constraints }) {
    return { op: 'solve', id, grounded, constraints };
  }
  function inspect() {
    const area = $('inspector');
    area.replaceChildren();
    const node = structuredClone(operation || current());
    const answer = $('answer');
    answer.replaceChildren();
    $('suggest').disabled = !node || !!operation || busy;
    if (!node) {
      element('div', area, 'Select a feature to edit its dimensions.', 'wb-pad');
      return;
    }
    const { id, feature: f, pose } = node;
    const earlier = state.nodes.slice(
      0,
      operation ? state.nodes.length : state.nodes.findIndex((n) => n.id === id),
    );
    const sketchIds = earlier.filter((n) => isSketch(n.id)).map((n) => n.id);
    const bodies = earlier
      .filter((n) => !isSketch(n.id) && !['assembly', 'surface', 'curve'].includes(n.feature.kind))
      .map((n) => n.id);
    const dimensions = {};
    let prismTurns = '', networkKey = '', forkKey = f.edge_ref || '', linkedRadii, refreshRadii;
    element('div', area, (operation ? 'Add ' : '#' + id + ' · ') + label(f.kind), 'wb-label');
    const pad = element('div', area, '', 'wb-pad');
    pad.oninput = () => {
      pad.dataset.dirty = '1';
      if (operation?.feature.kind === 'fillet') draw();
    };
    if (node.name) element('small', pad, node.name);
    const choices = {
      profile: sketchIds,
      top: sketchIds,
      body: bodies,
      left: bodies,
      right: bodies,
      parent: [0, ...bodies],
      mate: ['free', 'stack', 'coaxial', 'flush', 'fixed'],
      mode: ['cut', 'union', 'intersect'],
    };
    function field(container, obj, k, prefix, caption) {
      const row = element('label', container, caption || fields[k] || label(k));
      let input;
      if (choices[k]) {
        input = element('select', row);
        for (const value of choices[k]) {
          const text =
            typeof value === 'string'
              ? label(value)
              : value
                ? '#' + value + ' ' + label(state.nodes.find((n) => n.id === value).feature.kind)
                : 'None';
          element('option', input, text).value = value;
        }
        input.value = obj[k];
        input.onchange = () => {
          obj[k] = typeof obj[k] === 'number' ? Number(input.value) : input.value;
        };
      } else {
        input = element('input', row);
        input.type = 'number';
        input.step = k === 'corner' ? '1' : 'any';
        input.required = true;
        input.value = round(obj[k]);
        input.oninput = () => {
          obj[k] = input.valueAsNumber;
        };
        if (k !== 'corner')
          dimensions[prefix.slice(1).replaceAll('/', '_') + '_' + k] = {
            field: prefix + '/' + k,
            value: obj[k],
          };
      }
      input.dataset.field = prefix + '/' + k;
    }
    if (f.kind === 'assembly') {
      const live = state.scene.bodies.map((b) => b.id);
      const report = state.scene.solver;
      if (report && !operation) {
        const el = element(
          'small',
          pad,
          report.dof +
            ' DOF · ' +
            report.iterations +
            ' iterations · ' +
            report.max_mm.toExponential(2) +
            ' mm residual · ' + report.mates.filter(m => m.redundant).length + ' locally redundant',
        );
        el.id = 'wb-residual';
        el.dataset.report = JSON.stringify(report);
        const committed = () => {
          if (operation || proposal || pad.dataset.dirty || busy)
            throw Error('Apply or discard pending edits first.');
          return JSON.parse(doc.joint_model());
        };
        button(pad, 'Joint MJCF ↓', () => {
          try {
            save('Workbench.xml', committed().xml);
            note('Exported driven joints · zero gravity · SI units');
          } catch (e) { fail(e); }
        }).id = 'wb-joint-xml';
        if (engine) {
          const output = element('small', pad);
          output.id = 'wb-travel-result';
          const run = button(pad, 'Test joint travel', async () => {
            const rev = state.revision;
            try {
              const model = committed();
              run.disabled = true;
              output.textContent = 'Testing travel in MuJoCo…';
              delete output.dataset.report;
              const result = await testTravel(engine, model, (values) => {
                if (!pad.isConnected || rev !== state.revision || pad.dataset.dirty)
                  throw Error('Assembly changed during test');
                const graph = structuredClone(f);
                model.joints.forEach(({ index }, i) => { graph.constraints[index].drive = values[i]; });
                return edit(solveGraph(id, graph), true, rev).scene;
              });
              output.dataset.report = JSON.stringify(result);
              output.textContent = 'MuJoCo ' + result.engine + ' · ' + result.steps +
                ' steps · no contacts · peak centre error ' + result.mm.toExponential(2) + ' mm' +
                (result.closure_mm == null ? '' : ' · peak pin gap ' + result.closure_mm.toExponential(2) + ' mm');
              note('Passed lower and upper travel checks · design unchanged');
            } catch (e) {
              output.textContent = e.message || String(e);
              if (pad.isConnected) fail(e);
            } finally {
              run.disabled = false;
            }
          });
          run.id = 'wb-travel';
        }
      }
      const group = element('div', pad);
      function graph() {
        group.replaceChildren();
        for (const key of Object.keys(dimensions)) {
          if (key.startsWith('feature_constraints_')) delete dimensions[key];
        }
        const changed = () => {
          pad.dataset.dirty = '1';
          graph();
        };
        element('small', group, 'Grounded parts');
        for (const id of live) {
          const row = element('label', group, '#' + id);
          const ck = element('input', row);
          ck.type = 'checkbox';
          ck.checked = f.grounded.includes(id);
          ck.onchange = () => {
            f.grounded = ck.checked ? [...f.grounded, id] : f.grounded.filter((k) => k !== id);
          };
        }
        choices.a = choices.b = live;
        choices.ref_a = choices.ref_b = ['center', 'datum', 'start', 'end', 'bore', 'shaft'];
        choices.kind = [
          'coincident',
          'distance',
          'plane',
          'parallel',
          'perpendicular',
          'angle',
          'concentric',
          'revolute',
          'prismatic',
          'fixed',
        ];
        f.constraints.forEach((c, i) => {
          for (const k of ['p', 'q', 'u', 'v']) c[k] ??= ['p', 'q'].includes(k) ? [0, 0, 0] : [0, 0, 1];
          c.value ??= 0;
          const box = element('details', group);
          box.open = i === 0 || i === f.constraints.length - 1;
          element('summary', box, i + 1 + ' · ' + label(c.kind) + ' · #' + c.a + ' / #' + c.b);
          if (c.source) element('small', box, c.source);
          const mate = report?.mates[i];
          if (mate && !pad.dataset.dirty)
            element('small', box, 'Committed residual · ' + mate.max_mm.toExponential(2) +
              ' mm · ' + mate.max_angular_error.toExponential(2) + ' angular');
          const prefix = '/feature/constraints/' + i;
          for (const k of ['kind', 'a', 'b']) field(box, c, k, prefix);
          for (const side of ['a', 'b']) {
            const key = 'ref_' + side;
            c[key] ??= 'center';
            field(box, c, key, prefix, 'Reference ' + side.toUpperCase());
          }
          box.querySelector('select').addEventListener('change', () => {
            delete c.drive;
            delete c.limits;
            changed();
          });
          if (mate?.redundant && !pad.dataset.dirty)
            element('small', box, 'Locally redundant · adds no independent motion constraint');
          if (['revolute', 'prismatic'].includes(c.kind)) {
            const hinge = c.kind === 'revolute';
            const unit = hinge ? '°' : ' mm';
            if (mate && !pad.dataset.dirty)
              element('small', box, 'Solved position · ' + round(mate.coordinate) + unit);
            const toggle = (key, caption, initial) => {
              const input = element('input', element('label', box, caption));
              input.type = 'checkbox';
              input.checked = c[key] != null;
              input.onchange = () => {
                if (input.checked) c[key] = initial;
                else delete c[key];
                changed();
                group.querySelector('[data-mate="' + i + '"]').open = true;
              };
            };
            box.dataset.mate = i;
            toggle('limits', 'Limit travel', hinge ? [-90, 90] : [-50, 50]);
            if (c.limits) {
              field(box, c.limits, '0', prefix + '/limits', 'Minimum' + unit);
              field(box, c.limits, '1', prefix + '/limits', 'Maximum' + unit);
            }
            const position = mate?.coordinate ?? 0;
            toggle('drive', 'Drive joint', c.limits
              ? Math.min(c.limits[1], Math.max(c.limits[0], position)) : position);
            if (c.drive != null) field(box, c, 'drive', prefix, 'Target' + unit);
          }
          if (['angle', 'distance', 'plane'].includes(c.kind))
            field(box, c, 'value', prefix, c.kind === 'angle' ? 'Angle °' : 'Distance mm');
          for (const [k, name] of [
            ['p', 'Point A'],
            ['q', 'Point B'],
            ['u', 'Axis A'],
            ['v', 'Axis B'],
          ]) {
            if (['p', 'q'].includes(k) && ['parallel', 'angle', 'perpendicular'].includes(c.kind))
              continue;
            if (['u', 'v'].includes(k) && ['distance', 'coincident'].includes(c.kind)) continue;
            const vector = element('details', box);
            element('summary', vector, name);
            for (let j = 0; j < 3; j++) field(vector, c[k], String(j), prefix + '/' + k, 'XYZ'[j]);
          }
          button(box, 'Remove', () => {
            f.constraints.splice(i, 1);
            changed();
          });
        });
        button(group, 'Add constraint', () => {
          f.constraints.push({ kind: 'distance', a: live[0], b: live[1], value: 30 });
          changed();
        });
      }
      graph();
    }
    if (f.kind === 'boolean') {
      const exact = element('input', element('label', pad, 'Exact only'));
      exact.type = 'checkbox';
      exact.id = 'wb-exact';
      exact.checked = !!f.exact;
      exact.onchange = () => {
        f.exact = exact.checked;
      };
      element(
        'small',
        pad,
        'Clear to allow bounded intersection curves or a faceted fallback. Check the result below.',
      );
    }
    if (f.kind === 'fillet') {
      const toggle = element('input', element('label', pad, 'Variable radius'));
      toggle.type = 'checkbox';
      toggle.id = 'wb-variable';
      toggle.checked = f.end_radius != null || f.lower_rim_radius != null || !!f.network_radii;
      const extra = element('div', pad);
      const refresh = () => {
        extra.replaceChildren();
        for (const k of Object.keys(dimensions)) {
          if (k.startsWith('feature_network_radii_') || k.startsWith('feature_axial_radii_') || ['feature_end_radius', 'feature_lower_rim_radius'].includes(k))
            delete dimensions[k];
        }
        const prism = f.corner === 400001;
        const network = f.corner === 400000;
        const linked = f.corner === 600000 && forkKey.includes('free/linked/');
        const fork = linked || (f.corner === 600000 && forkKey.includes('free/fork/'));
        if (!network && !fork) delete f.network_radii;
        if (fork) {
          toggle.onchange = refresh;
          toggle.parentNode.firstChild.nodeValue = 'Variable radius';
          const base = pad.querySelector('[data-field="/feature/radius"]');
          if (base) base.parentNode.firstChild.nodeValue = f.network_radii ? 'Default radius' : 'Junction radius';
          if (!toggle.checked) {
            delete f.network_radii;
            delete f.end_radius;
            return;
          }
          const custom = element('input', element('label', extra, 'Individual arms'));
          custom.type = 'checkbox';
          custom.id = 'wb-fork-arms';
          custom.checked = !!f.network_radii;
          const [junctions, arms] = linked ? linkedRadii || [] : [1, 3];
          // A shared bridge has one radius. Use the solver counts even on cyclic layouts.
          custom.disabled = !junctions || !arms;
          custom.onchange = () => {
            if (custom.checked) {
              f.network_radii = {
                edges: Array(arms).fill(f.end_radius ?? f.radius),
                vertices: Array(junctions).fill(f.radius),
              };
              delete f.end_radius;
            } else {
              f.end_radius = f.network_radii.edges[0];
              delete f.network_radii;
            }
            refresh();
          };
          if (!custom.checked) {
            f.end_radius ??= f.radius;
            field(extra, f, 'end_radius', '/feature', linked ? 'All arm and bridge radii' : 'All wall radii');
          } else if (linked) {
            f.network_radii.edges.forEach((_, i) =>
              field(extra, f.network_radii.edges, String(i), '/feature/network_radii/edges', 'Arm or bridge ' + (i + 1)));
            f.network_radii.vertices.forEach((_, i) =>
              field(extra, f.network_radii.vertices, String(i), '/feature/network_radii/vertices', 'Junction ' + (i + 1)));
          } else {
            const ids = JSON.parse(forkKey.split('/').at(-1));
            let k = 0;
            ids.forEach((id, i) => {
              const next = ids[(i + 1) % ids.length];
              if (id !== next) field(extra, f.network_radii.edges, String(k++), '/feature/network_radii/edges',
                'Arm · roofs ' + id + ' and ' + next);
            });
            field(extra, f.network_radii.vertices, '0', '/feature/network_radii/vertices', 'Junction radius');
          }
          return;
        }
        if (network && networkKey.startsWith('fold/')) {
          const creases = JSON.parse(networkKey.split('/').at(-1)).filter((turn) => turn !== 0);
          toggle.parentNode.firstChild.nodeValue = 'Individual crease radii';
          toggle.checked = !!f.network_radii;
          toggle.onchange = () => {
            if (toggle.checked) f.network_radii = {edges: Array(creases.length).fill(f.radius), vertices: []};
            else delete f.network_radii;
            refresh();
          };
          delete f.end_radius;
          const base = pad.querySelector('[data-field="/feature/radius"]');
          if (base) base.parentNode.firstChild.nodeValue = toggle.checked ? 'Default radius' : 'Radius';
          if (toggle.checked) {
            f.network_radii.edges.forEach((_, i) =>
              field(extra, f.network_radii.edges, String(i), '/feature/network_radii/edges', 'Crease ' + (i + 1)));
          }
          return;
        }
        if (network && networkKey) {
          const [, count, , topology, kind, inside] = networkKey.split('/');
          const reflex = kind === 'reflex' ? JSON.parse(inside) : [];
          const reentrant = kind === 'inside' ? JSON.parse(inside) : [];
          const masks = topology.split('.').map((v) => parseInt(v, 16));
          const endpoints = [];
          for (let i = 0; i < Number(count); i++) {
            for (let j = 0; j < i; j++) {
              const pair = (1 << i) | (1 << j);
              const vs = masks.flatMap((m, k) => (m & pair) === pair ? [k + 1] : []);
              if (vs.length === 2) {
                const upright = (reflex.includes(vs[0] - 1) && vs[1] - vs[0] === masks.length / 2) ||
                  reentrant.some(([a, b]) => vs[0] === a + 1 && vs[1] === b + 1);
                endpoints.push(vs.join('–') + (upright ? ' · inside' : ''));
              }
            }
          }
          toggle.parentNode.firstChild.nodeValue = 'Individual edges and junctions';
          toggle.checked = !!f.network_radii;
          toggle.onchange = () => {
            if (toggle.checked) f.network_radii = {
              edges: Array(endpoints.length).fill(f.radius),
              vertices: Array(masks.length).fill(f.radius),
            };
            else delete f.network_radii;
            refresh();
          };
          delete f.end_radius;
          const base = pad.querySelector('[data-field="/feature/radius"]');
          if (base) base.parentNode.firstChild.nodeValue = toggle.checked ? 'Default radius' : 'Radius';
          if (toggle.checked) {
            element('small', extra, new Set(reentrant.flat()).size < reentrant.length * 2
              ? 'At mixed corners, the two edges of the same kind meet at the junction radius. The third keeps its edge radius. Values are in mm.'
              : reflex.length || reentrant.length
              ? 'Inside edges keep a constant radius. Junction values at their ends control the rolling rims. Values are in mm.'
              : 'Edges keep their radius over the middle third and ease into the junction balls. Values are in mm.');
            for (const key of ['edges', 'vertices']) {
              f.network_radii[key].forEach((_, i) => {
                const name = key === 'edges' ? 'Edge ' + (i + 1) + ' · V' + endpoints[i] : 'Junction ' + (i + 1);
                field(extra, f.network_radii[key], String(i), '/feature/network_radii/' + key, name);
                const input = extra.lastElementChild.querySelector('input');
                input.onfocus = () => draw();
                input.onblur = () => draw();
              });
            }
          }
          return;
        }
        toggle.onchange = refresh;
        toggle.parentNode.firstChild.nodeValue = prism ? 'Separate rim radius' : 'Variable radius';
        const radius = pad.querySelector('[data-field="/feature/radius"]');
        if (!prism) {
          delete f.lower_rim_radius;
          delete f.axial_radii;
        }
        if (radius) radius.parentNode.firstChild.nodeValue = prism
          ? (f.axial_radii ? 'Default radius' : 'Upright radius') : 'Radius';
        if (toggle.checked) {
          f.end_radius ??= f.radius;
          field(extra, f, 'end_radius', '/feature',
            prism ? (f.lower_rim_radius != null ? 'Upper rim (mm)' : 'Both rims (mm)') : 'End radius');
          if (prism) {
            const split = element('input', element('label', extra, 'Different lower rim'));
            split.type = 'checkbox';
            split.id = 'wb-split-rims';
            split.checked = f.lower_rim_radius != null;
            split.onchange = () => {
              if (split.checked) f.lower_rim_radius = f.end_radius;
              else delete f.lower_rim_radius;
              refresh();
            };
            if (split.checked) field(extra, f, 'lower_rim_radius', '/feature', 'Lower rim (mm)');
          }
        } else {
          delete f.end_radius;
          delete f.lower_rim_radius;
        }
        if (prism && prismTurns) {
          const custom = element('input', element('label', extra, 'Individual uprights'));
          custom.type = 'checkbox';
          custom.id = 'wb-custom-uprights';
          custom.checked = !!f.axial_radii;
          custom.onchange = () => {
            if (custom.checked) f.axial_radii = Array(prismTurns.length).fill(f.radius);
            else delete f.axial_radii;
            refresh();
          };
          if (custom.checked) {
            element('small', extra, 'Counterclockwise from the first profile vertex. Values replace the default upright radius.');
            f.axial_radii.forEach((_, i) => field(extra, f.axial_radii, String(i), '/feature/axial_radii',
              'Vertex ' + (i + 1) + (prismTurns[i] === '-' ? ' · inside' : '') + ' (mm)'));
          }
        }
      };
      refreshRadii = refresh;
      toggle.onchange = refresh;
      refresh();
    }
    if (f.kind === 'curve') {
      curveEditor({ pad, node, create: !!operation, element, button, field, commit, note,
        query: (v) => JSON.parse(doc.surface_query(id, JSON.stringify(v))) });
    }
    if (f.kind === 'surface') {
      sheetEditor({ pad, feature: f, paths: state.scene.paths || [], display: state.scene.surfaces?.find((s) => s.id === id),
        create: !!operation, field, element, button, dimensions, query: (v) => JSON.parse(doc.surface_query(id, JSON.stringify(v))) });
    }
    if (f.kind === 'nurbs') {
      field(pad, f.patch, 'steps', '/feature/patch', 'Subdivisions');
      if (!operation && f.patch.net[0][0][0] !== f.patch.net.at(-1)[0][0]) {
        const refine = element('details', pad);
        refine.id = 'wb-refine';
        const rows = f.patch.net.length;
        const columns = f.patch.net[0].length;
        element('summary', refine, 'Refine control net · ' + rows + ' × ' + columns);
        element('small', refine, 'Insert a knot between 0 and 1 to add controls without changing the surface.');
        for (const axis of ['u', 'v']) {
          const spline = f.patch[axis];
          const interior = spline.knots.slice(spline.degree + 1, -spline.degree - 1);
          const suffix = interior.length ? ' · knots ' + interior.join(', ') : ' · no interior knots';
          element('small', refine, axis.toUpperCase() + ' degree ' + spline.degree + suffix);
        }
        const t = element('input', element('label', refine, 'Knot parameter'));
        t.id = 'wb-knot';
        t.type = 'number';
        t.step = 'any';
        t.value = '0.5';
        t.oninput = (e) => e.stopPropagation();
        const buttons = element('div', refine, '', 'actions');
        for (const axis of ['u', 'v']) {
          button(buttons, 'Insert ' + axis.toUpperCase(), () => {
            if (pad.dataset.dirty) return note('Apply your pending changes before inserting a knot.', true);
            if (!Number.isFinite(t.valueAsNumber)) return note('Enter a knot parameter.', true);
            if (commit({ op: 'insert_knot', id, axis, value: t.valueAsNumber })) {
              $('refine').open = true;
              note('Knot inserted · surface preserved');
            }
          }).id = 'wb-insert-' + axis;
        }
      }
      f.patch.net.forEach((row, i) =>
        row.forEach((pt, j) => {
          if (!i || !j || i + 1 === f.patch.net.length || j + 1 === row.length) return;
          const box = element('details', pad);
          box.open = i === 1 && j === 1;
          element('summary', box, 'Control ' + i + ' × ' + j);
          const prefix = '/feature/patch/net/' + i + '/' + j;
          field(box, pt, '2', prefix, 'Height mm');
          field(box, pt, '3', prefix, 'Weight');
        }),
      );
    }
    for (const k of Object.keys(f)) {
      if (['grounded', 'constraints', 'patch', 'surface', 'curve', 'end_radius', 'lower_rim_radius', 'axial_radii', 'network_radii', 'edge_ref', 'exact'].includes(k)) continue;
      if (k === 'kind' || k === 'layers') continue;
      if (k === 'pattern') {
        for (const [key, options] of [['profile',['straight','annular']],['direction',['cut','raise']]]) {
          const select=element('select',element('label',pad,label(key)));
          for(const value of options) element('option',select,label(value)).value=value;
          select.value=f.pattern[key];
          select.dataset.field='/feature/pattern/'+key;
          select.onchange=()=>{f.pattern[key]=select.value;};
        }
        for(const key of ['width_mm','depth_mm','spacing_mm','offset_mm','count'])
          field(pad,f.pattern,key,'/feature/pattern',label(key.replace('_mm',' (mm)')));
        continue;
      }
      if (k === 'segments') {
        f.segments.forEach((s, i) => {
          const box = element('details', pad);
          element('summary', box, 'Edge ' + (i + 1) + (s.sweep ? ' · arc' : ' · line'));
          for (const key in s) field(box, s, key, '/feature/segments/' + i);
        });
      } else field(pad, f, k, '/feature');
    }
    if (f.kind === 'fillet') {
      const input = pad.querySelector('[data-field="/feature/corner"]');
      const source = pad.querySelector('[data-field="/feature/body"]');
      const pick = element('select', element('label', pad, 'Blend target'));
      pick.id = 'wb-blend-pick';
      const refresh = () => {
        const id = Number(source.value);
        let solid = state.scene.bodies.find((b) => b.id === id);
        if (!solid && !operation) {
          try {
            if (blendSource?.fillet === node.id && blendSource.id === id) {
              solid = blendSource;
            } else {
              solid = edit({ op: 'load', nodes: earlier }, true).scene.bodies.find((b) => b.id === id);
              // Keep only selector metadata, never the consumed parent's mesh.
              if (solid) blendSource = { fillet: node.id, id,
                blend_refs: solid.blend_refs, linked_radii: solid.linked_radii };
            }
          } catch (e) { fail(e); }
        }
        linkedRadii = solid?.linked_radii;
        networkKey = solid?.blend_refs?.[400000] || '';
        forkKey = solid?.blend_refs?.[600000] || f.edge_ref || '';
        prismTurns = solid?.blend_refs?.[400001]?.split('/').at(-1) || '';
        pick.replaceChildren();
        const hasEdges = Object.values(solid?.blend_refs || {}).some((s) => s.startsWith('edge/'));
        element('option', pick, hasEdges ? 'All sharp axial edges' : 'Select a rim or rail').value = 0;
        for (const [index, key] of Object.entries(solid?.blend_refs || {})) {
          const [kind, axis, side] = key.split('/');
          let name = 'Edge ' + index;
          if (kind === 'corners') name = 'Independent corners · ' + axis + ' edges';
          if (kind === 'independent') name = 'Independent edge ' + (Number(axis) + 1);
          if (kind === 'graph') name = 'Branch ' + ['U', 'V'][axis] + side + ' · span ' + (Number(key.split('/')[3]) + 1);
          if (kind === 'fold' && Number(index) >= 700000) name = ['Folded left rim', 'Folded right rim', 'Folded intersection'][Number(axis) - 700000];
          if (kind === 'fork' || kind === 'tangent') {
            name = (kind === 'fork' ? 'Branch ' : 'Tangent trim ') + ['−X', '+X', '−Y', '+Y'][axis];
          }
          if (kind === 'member') {
            const label = Number(index) < 420000 ? 'Network edge' : ['Upright', 'Lower rim', 'Upper rim'][axis];
            name = label + ' ' + (Number(side) + 1);
          }
          if (kind === 'network') name = axis === 'prism' ? 'Uprights and rims · ' + side + ' edges' : 'Round all ' + side + ' connected edges';
          if (kind === 'fold' && Number(index) === 400000) name = 'Return fold · all creases';
          if (kind === 'branch') name = key.includes('/bore/') ? 'Pipe junction · outer and bore' : 'Branch junction';
          if (kind === 'free') {
            const trim = axis.startsWith('loop-') ? 'Closed trim' : 'Surface intersection';
            const part = axis.startsWith('span-') || axis.startsWith('loop-')
              ? ' ' + (Number(index) - 600000 + 1)
              : axis.includes('-') ? ' ' + (1 + Number(axis.split('-').at(-1))) : '';
            name = trim + part + ' · faces ' + key.split('/').slice(2).join(' / ');
          }
          if (kind === 'free' && axis === 'fork') name = 'Three-arm junction';
          if (kind === 'free' && axis === 'linked') name = 'Linked junctions';
          if (kind === 'seam') name = 'Trim intersection · faces ' + key.split('/').slice(2).join(' / ');
          if (kind === 'ball' && axis === 'prism') {
            name = 'Rolling corner · vertex ' + (Number(index) % 4 + 1) + (side === '1' ? ' top' : ' bottom');
          } else if (kind === 'ball') {
            const faces = [...axis].reverse().map((n, i) => (n === '1' ? '+' : '−') + 'XYZ'[i]);
            name = 'Rolling corner ' + faces.join(' ');
          }
          if (kind === 'rim') {
            const incoming = axis[(Number(side) + axis.length - 1) % axis.length];
            const outgoing = axis[Number(side)];
            const wall = [incoming, outgoing].includes('u') ? 'Outer' : 'Bore';
            const elevation = [incoming, outgoing].includes('<') ? 'upper' : 'lower';
            name = wall + ' ' + elevation + ' rim · ' + (Number(index) - 100000 + 1);
          }
          if (kind === 'rail') name = 'Spline rail ' + (side === '1' ? '+' : '−') + (axis === '0' ? 'Y' : 'X');
          element('option', pick, name).value = index;
        }
        pick.value = input.value;
      };
      pick.onchange = () => {
        input.value = pick.value;
        input.dispatchEvent(new Event('input', { bubbles: true }));
      };
      input.addEventListener('input', () => {
        delete f.edge_ref;
        pick.value = input.value;
        refreshRadii();
      });
      source.addEventListener('change', () => {
        input.value = '0';
        input.dispatchEvent(new Event('input', { bubbles: true }));
        refresh();
      });
      refresh();
      refreshRadii();
      if (f.edge_ref) element('small', pad, 'Bound to body #' + f.body + ' · ' + pick.selectedOptions[0]?.textContent);
    }
    if (!['path', 'circle', 'rectangle', 'assembly', 'surface', 'curve'].includes(f.kind)) {
      const m = element('select', element('label', pad, 'Material'));
      m.dataset.field = '/material';
      for (const [v, t] of [
        ['', 'Inherit'],
        ['aluminum', 'Aluminum'],
        ['steel', 'Steel'],
        ['brass', 'Brass'],
        ['nylon', 'Nylon'],
      ]) {
        element('option', m, t).value = v;
      }
      if (node.material && ![...m.options].some((o) => o.value === node.material))
        element('option', m, node.material).value = node.material;
      m.value = node.material || '';
      m.onchange = () => (node.material = m.value);
      if (!node.material)
        element('small', pad, 'Inherit uses the input solid or aluminum for new stock.');
    }
    if (!operation && (f.kind === 'surface' || state.scene.bodies.some((body) => body.id === id))) {
      const finish = element('details', pad);
      finish.id = 'wb-finish';
      const assign = (cmd) => {
        if (pendingChanges) {
          note('Apply your edits before changing the recipe.', true);
          return;
        }
        commit(cmd);
      };
      let pendingChanges = false;
      pad.addEventListener('input', (e) => {
        if (e.target.dataset.field) pendingChanges = true;
      });
      element('summary', finish, node.finish ? 'Surface recipe · ' + node.finish.layers.length : 'Surface recipe');
      element('small', finish, 'Appearance data only. The viewport and STEP show bare geometry.');
      if (node.finish) {
        finishPreview(finish, doc, id, node.finish.layers, element, button);
        node.finish.layers.forEach((layer, i) => {
          element('small', finish, layer.id + ' · ' + layer.target + (layer.mask ? ' · mask ' + layer.mask : ''));
          const path = '/finish/layers/' + i;
          if(layer.coating){
            field(finish,layer.coating,'wear_mm',path+'/coating','Edge wear (mm)');
            field(finish,layer.coating,'variation',path+'/coating','Wear variation (0–1)');
          }
          const appearance = element('select', element('label', finish, 'Finish'));
          for (const [effect,[title]] of Object.entries(finishes))
            element('option',appearance,title).value=effect;
          appearance.value=layer.effect;
          appearance.dataset.field=path+'/effect';
          appearance.onchange=()=>{
            layer.effect=appearance.value;
            const [,pitch,roughness]=finishes[layer.effect];
            for(const [key,value] of [['pitch_mm',pitch],['roughness',roughness]]) {
              layer[key]=value;
              finish.querySelector('[data-field="'+path+'/'+key+'"]').value=value;
            }
          };
          field(finish, layer, 'pitch_mm', path, 'Pitch (mm)');
          field(finish, layer, 'angle_deg', path, 'Direction (°)');
          field(finish, layer, 'roughness', path, 'Roughness');
          if (layer.target === 'part') {
            element('small', finish, 'Select a specific face for metric coordinates.');
            return;
          }
          const origin = layer.origin_uv || [0.5, 0.5];
          for (const [index, axis] of ['U', 'V'].entries()) {
            const input = element('input', element('label', finish, 'Origin ' + axis));
            Object.assign(input, { type: 'number', min: '0', max: '1', step: 'any', required: true, value: origin[index] });
            input.dataset.field = path + '/origin_uv/' + index;
            input.oninput = () => {
              origin[index] = input.valueAsNumber;
              layer.origin_uv = origin;
            };
          }
          const probe = element('details', finish);
          element('summary', probe, 'Probe committed surface');
          const sliders = ['U', 'V'].map((axis, index) => {
            const slider = element('input', element('label', probe, axis));
            Object.assign(slider, { type: 'range', min: '0', max: '1', step: '0.001', value: origin[index] });
            slider.oninput = (e) => {
              e.stopPropagation();
              measure();
            };
            return slider;
          });
          const result = element('small', probe);
          function measure() {
            const uv = sliders.map((slider) => slider.valueAsNumber);
            try {
              const sample = JSON.parse(doc.finish_sample(id, layer.id, ...uv));
              const {channels} = JSON.parse(doc.finish_channels(id, layer.id, ...uv, 0));
              result.textContent = 'UV ' + uv.join(', ') + ' · ' + sample.distance_mm.toFixed(3)
                + ' mm · ' + sample.turns.toFixed(3) + ' cycles · ' + (channels.height_mm*1000).toFixed(2) + ' µm · roughness ' + channels.roughness.toFixed(3);
            } catch (error) {
              result.textContent = String(error);
            }
          }
          probe.ontoggle = () => { if (probe.open) measure(); };
        });
        button(finish, 'Remove recipe', () => assign({ op: 'clear_finish', id }));
      } else {
        const target = element('select', element('label', finish, 'Apply to'));
        const targets = f.kind === 'surface' ? ['sheet'] : f.kind === 'extrude' ? ['part', 'start_cap', 'end_cap'] : ['part'];
        if (f.kind === 'extrude' && earlier.some((n) => n.id === f.profile && n.feature.kind === 'circle'))
          targets.push('cylinder');
        for (const name of targets) element('option', target, name.replace('_', ' ')).value = name;
        const effect = element('select',element('label',finish,'Finish'));
        for(const [key,[title]] of Object.entries(finishes)) element('option',effect,title).value=key;
        effect.value='brush';
        button(finish, 'Assign finish', () => assign({
          op: 'finish', id, recipe: { version: 1, seed: 73, layers: [
            { id: 'grain', target: target.value, effect: effect.value, pitch_mm: finishes[effect.value][1], angle_deg: 30, roughness: finishes[effect.value][2] },
          ] },
        }));
      }
    }
    element('small', pad, captions[f.kind]);
    if (!['path', 'circle', 'rectangle', 'assembly'].includes(f.kind)) {
      const placement = element('details', pad);
      placement.id = 'wb-placement';
      element('summary', placement, ['surface', 'curve'].includes(f.kind) ? 'Placement' : 'Placement & mates');
      Object.assign(pose, {
        x: 0,
        y: 0,
        z: 0,
        roll: 0,
        pitch: 0,
        yaw: 0,
        mate: 'free',
        parent: 0,
        ...pose,
      });
      const keys = ['x', 'y', 'z', 'roll', 'pitch', 'yaw'];
      if (!['surface', 'curve'].includes(f.kind)) keys.unshift('mate', 'parent');
      for (const k of keys) field(placement, pose, k, '/pose');
      if (!['surface', 'curve'].includes(f.kind)) element(
        'small',
        placement,
        'Stack seats above the reference. Flush matches bottom planes. Coaxial centers the two Z axes. Fixed follows the reference frame. For coaxial use only Z offset and yaw.',
      );
    }
    const actions = element('div', pad, '', 'actions');
    button(
      actions,
      operation ? 'Create ' + f.kind : 'Apply & rebuild',
      () => {
        if (![...pad.querySelectorAll('input')].every((e) => e.reportValidity())) return;
        const cmd = f.kind === 'assembly'
          ? solveGraph(id, f)
          : { op: operation ? 'add' : 'replace', node };
        commit(cmd, id, !!operation);
      },
      'accent',
    ).id = 'wb-apply';
    if (!operation && isSketch(id)) {
      const previewModel = button(pad, 'View rebuilt solids', () => changeView(false));
      previewModel.style.marginTop = '8px';
    }
    if (operation) button(actions, 'Cancel', () => select(selected));
    else button(actions, 'Delete', () => commit({ op: 'delete', id }));
    if (operation) {
      button(pad, 'Preview shape', () => {
        try {
          const test = edit(f.kind === 'assembly' ? solveGraph(id, f) : { op: 'add', node }, true);
          view.fit(test.scene);
          draw(test.scene);
          note('Preview only · ' + test.scene.clashes.length + ' overlapping pairs');
        } catch (e) {
          fail(e);
        }
      }).style.marginTop = '8px';
    }
    const b = state.scene.bodies.find((b) => b.id === id);
    if (b?.boolean_result) {
      const info = b.boolean_result;
      const report = element(
        'small',
        pad,
        [
          info.quality === 'fitted'
            ? 'Fitted NURBS · ' + info.trim_loops + ' trim loop(s) · target 0.000001 mm'
            : info.quality === 'bounded'
            ? 'Bounded trims ≤ ' + info.trim_tolerance_mm + ' mm'
            : label(info.quality),
          info.status,
          info.solid_count ? info.solid_count + (info.solid_count === 1 ? ' solid' : ' solids') : null,
        ]
          .filter(Boolean)
          .join(' · '),
      );
      report.id = 'wb-boolean';
      report.dataset.result = JSON.stringify(info);
    }
    if (b)
      element(
        'small',
        pad,
        (b.boolean_result?.volume_mm3 ?? b.analytic_volume ?? b.volume).toFixed(3) +
          ' mm³ · ' +
          (b.analytic_volume != null
            ? 'analytic'
            : ['bounded', 'fitted'].includes(b.boolean_result?.quality)
              ? 'integrated volume'
              : b.spline_step
                ? 'mesh volume · NURBS STEP'
                : 'mesh') +
          ' · ' +
          b.mesh.length +
          ' display faces',
      );
    $('suggest').onclick = () => suggest(node, dimensions);
  }
  async function suggest(node, dimensions) {
    const file = $('gguf').files[0],
      prompt = $('ask').value.trim();
    if (!file || !prompt) {
      note('Choose a local GGUF and describe a dimension change.', true);
      return;
    }
    const rev = state.revision;
    const extruding = $('intent').value === 'extrude';
    if (extruding && !isSketch(node.id)) {
      note('Select a sketch for the new extrusion.', true);
      return;
    }
    if (extruding) dimensions = { height: { field: '/feature/height', value: 0 } };
    const schema = {
      type: 'object',
      properties: {
        field: { type: 'string', enum: Object.keys(dimensions) },
        value: { type: 'number' },
      },
      required: ['field', 'value'],
      additionalProperties: false,
    };
    const units = node.feature.kind === 'surface'
      ? 'Use normalized UV for trim points (0=U, 1=V). Net entries 0–2 are XYZ in mm and 3 is weight. Chord tolerance is in mm.'
      : node.feature.kind === 'curve'
        ? 'Curve control coordinates 0–2 are XYZ in mm. Coordinate 3 is a positive weight.'
        : 'Use mm or degrees.';
    const request = {
      model: file.name,
      temperature: 0,
      seed: 42,
      max_tokens: 80,
      stream: false,
      messages: [
        {
          role: 'system',
          content:
            'Change one dimension of the selected CAD feature. Return JSON with field and absolute numeric value. ' + units + ' Use the exact field key. Current values ' +
            JSON.stringify(Object.fromEntries(Object.entries(dimensions).map(([k, d]) => [k, d.value]))),
        },
        { role: 'user', content: prompt },
      ],
      response_format: { type: 'json_schema', json_schema: { name: 'edit', strict: true, schema } },
    };
    busy = true;
    $('suggest').disabled = true;
    $('answer').textContent = 'Running locally…';
    note('Local inference · waiting for a proposed edit');
    try {
      const response = await propose(file, request);
      if (!root.isConnected) return;
      if (state.revision !== rev || selected !== node.id || operation)
        throw Error('Design changed. Request a fresh proposal.');
      const dim = Object.hasOwn(dimensions, response.field) ? dimensions[response.field] : null;
      if (!dim || !Number.isFinite(response.value)) throw Error('Invalid model output');
      let cmd = extruding
        ? {
            op: 'add',
            node: {
              id: nextId(),
              feature: { kind: 'extrude', profile: node.id, height: response.value },
            },
          }
        : { op: 'set', field: dim.field, value: response.value, id: node.id };
      if (node.feature.kind === 'assembly') {
        // Only apply the whitelisted dimension to the committed graph.
        // Pending inspector changes must never ride along with a proposal.
        if ($('inspector').querySelector('[data-dirty]'))
          throw Error('Apply or discard pending assembly changes first.');
        const feature = structuredClone(current().feature);
        const path = dim.field.split('/').slice(2);
        const key = path.pop();
        const target = path.reduce((obj, part) => obj[part], feature);
        if (typeof target[key] !== 'number') throw Error('Unknown mate dimension');
        target[key] = response.value;
        cmd = solveGraph(node.id, feature);
      }
      const candidate = edit(cmd, true, rev);
      proposal = cmd;
      $('answer').textContent =
        dim.field.split('/').slice(2).join(' ') +
        '  ' +
        dim.value +
        ' → ' +
        response.value +
        ' · ' +
        candidate.scene.clashes.length +
        ' clashes ';
      button(
        $('answer'),
        'Accept edit',
        () => {
          if (proposal === cmd) commit(cmd, extruding ? cmd.node.id : node.id, true, rev);
        },
        'accent',
      ).id = 'wb-accept';
      button($('answer'), 'Discard', () => {
        proposal = null;
        update();
        note('Proposal discarded');
      });
      if (extruding) {
        plan = false;
        view.iso();
        view.fit(candidate.scene, false);
      }
      draw(candidate.scene);
      note('Preview only · accept or discard');
    } catch (e) {
      $('answer').replaceChildren();
      fail(e);
    } finally {
      busy = false;
      $('suggest').disabled = !current() || !!operation;
    }
  }
  function update() {
    $('undo').disabled = !state.undo;
    $('redo').disabled = !state.redo;
    $('rev').textContent = 'Rev ' + state.revision;
    $('count').textContent = state.nodes.length;
    const hasSheets = !!state.scene.surfaces?.length;
    const hasPaths = !!state.scene.paths?.length;
    $('step').disabled = [hasSheets, hasPaths, !!state.scene.bodies.length].filter(Boolean).length !== 1;
    $('simulate').disabled = !state.scene.bodies.length || hasSheets || hasPaths;
    const tree = $('tree');
    tree.replaceChildren();
    for (const n of state.nodes) {
      const active = state.scene.bodies.find((b) => b.id === n.id);
      const b = button(
        tree,
        '',
        () => {
          select(n.id);
          if (isSketch(n.id) !== plan) changeView(!plan);
        },
        selected === n.id ? 'on' : '',
      );
      b.dataset.id = n.id;
      element('small', b, String(n.id).padStart(2, '0'));
      const title = n.name
        ? (n.feature.kind === 'rectangle' ? 'Sketch · ' : '') +
          n.name.replace(/ sketch$/, '').replaceAll('_', ' ')
        : label(n.feature.mode || n.feature.kind);
      b.title = title + ' · ' + n.feature.kind;
      const name = element('div', b, title);
      name.style.cssText = 'overflow:hidden;text-overflow:ellipsis;white-space:nowrap';
      element('span', b, isSketch(n.id) ? '◇' : n.feature.kind === 'curve' ? '∿' : n.feature.kind === 'surface' ? '▱' : active ? (n.pose.mate === 'free' ? '◆' : '⊙') : '');
    }
    const row = tree.querySelector('.on');
    if (row) row.scrollIntoView({ block: 'nearest' });
    inspect();
    draw();
  }
  function draw(scene = state.scene) {
    $('start').hidden = !!state.nodes.length || !!tool;
    $('drawing').hidden = !tool || tool === 'move';
    $('close').hidden = !['line', 'arc'].includes(tool);
    $('guide').textContent =
      tool === 'circle'
        ? 'Pick center and rim'
        : tool === 'rectangle'
          ? 'Pick opposite corners'
          : tool === 'arc'
            ? 'Pick start, endpoint and a point on the arc'
            : 'Pick vertices. Click the start to close.';
    $('hint').textContent =
      tool === 'move'
        ? 'Drag a body on XY · Z in Placement'
        : plan
          ? 'XY plane · Shift-drag to pan · Scroll to zoom'
          : 'Drag to orbit · Shift-drag to pan · Scroll to zoom';
    $('model').classList.toggle('on', !plan);
    $('plan').classList.toggle('on', plan);
    for (const btn of root.querySelectorAll('[data-tool]'))
      btn.classList.toggle('on', btn.dataset.tool === tool);
    const rep = $('report');
    rep.classList.toggle('bad', !!scene.clashes.length);
    rep.textContent = scene.bodies.length > 1 ? 'No overlapping volume' : 'Add a second body';
    if (scene.surfaces?.length) rep.textContent = scene.bodies.length
      ? 'Mixed design · Export solids and sheets separately.'
      : 'Surface sheets · STEP or editable JSON. No solid mass for simulation.';
    if (scene.paths?.length) rep.textContent = scene.bodies.length || scene.surfaces?.length
      ? 'Mixed design · Save JSON to keep probes and surfaces together.'
      : 'Spatial curves · STEP wireframe or editable JSON.';
    if (scene.clashes.length) {
      rep.replaceChildren();
      for (const [a, b, v] of scene.clashes)
        element('div', rep, '#' + a + ' × #' + b + ' · ' + v.toFixed(3) + ' mm³');
    }
    view.draw(scene, selected, plan, draft(), grid(), current()?.feature);
    const edge = blendTarget(scene);
    const focused = document.activeElement?.dataset?.field?.match(/^\/feature\/network_radii\/edges\/(\d+)$/);
    for (const [i, [id, a, b]] of (edge?.edges || []).entries())
      view.line(
        [a, b],
        focused && +focused[1] === i ? '#ff705c' : id === edge.input.valueAsNumber ? '#ffdf72' : '#55e6cc',
        id === edge.input.valueAsNumber ? 5 : 2,
      );
  }
  function blendTarget(scene = state.scene) {
    if (plan || operation?.feature.kind !== 'fillet') return;
    const input = root.querySelector('[data-field="/feature/corner"]');
    const body = root.querySelector('[data-field="/feature/body"]');
    if (input && body) {
      const solid = scene.bodies.find((b) => b.id === Number(body.value));
      const ball = (id) => !!solid?.blend_refs?.[id]?.startsWith('ball/');
      // Group handles overlap individual edges. Only pick a group when
      // the user has explicitly selected it in the blend menu.
      const network = (id) => /^(network|corners)\//.test(solid?.blend_refs?.[id] || '');
      if (network(input.valueAsNumber)) return { input, edges: solid.blend_edges.filter(([id]) => id === input.valueAsNumber) };
      const rolling = ball(input.valueAsNumber);
      return { input, edges: (solid?.blend_edges || []).filter(([id]) => !network(id) && ball(id) === rolling) };
    }
  }
  function pickBlend(x, y) {
    const target = blendTarget();
    if (!target) return false;
    let best = 11,
      selectedEdge;
    let selectedIndex;
    for (const [index, [id, a, b]] of target.edges.entries()) {
      const [u, v] = view.project(a),
        [s, t] = view.project(b);
      const dx = s - u,
        dy = t - v;
      const k = Math.max(0, Math.min(1, ((x - u) * dx + (y - v) * dy) / (dx * dx + dy * dy || 1)));
      const dist = Math.hypot(x - u - dx * k, y - v - dy * k);
      if (dist < best) {
        best = dist;
        selectedIndex = index;
        selectedEdge = id;
      }
    }
    if (selectedEdge) {
      const section = root.querySelector('[data-field="/feature/network_radii/edges/' + selectedIndex + '"]');
      if (section) {
        section.focus();
        section.select();
        return true;
      }
      target.input.value = selectedEdge;
      target.input.dispatchEvent(new Event('input', { bubbles: true }));
      note('Edge ' + selectedEdge + ' selected · Set radius and apply');
    } else note('Click a highlighted edge or orbit for a clearer view.');
    return true;
  }
  let pending = null;
  function snap(x, y) {
    const p = view.point(x, y);
    if (!$('snap').checked) return p;
    let best = 10 / view.scale,
      result;
    for (const v of [
      [0, 0],
      ...anchors,
      ...Object.values(state.scene.profiles).flat(),
      ...state.nodes.filter((n) => n.feature.kind === 'circle').map((n) => [n.feature.x, n.feature.y]),
    ]) {
      const d = distance(v, p);
      if (d < best) {
        best = d;
        result = v.slice(0, 2);
      }
    }
    return result || p.map((a) => Math.round(a / grid()) * grid());
  }
  function arcAngle(a, b, p) {
    const det = (a[0] - p[0]) * (b[1] - p[1]) - (a[1] - p[1]) * (b[0] - p[0]);
    const dot = (a[0] - p[0]) * (b[0] - p[0]) + (a[1] - p[1]) * (b[1] - p[1]);
    return -Math.sign(det) * (360 - (2 * Math.atan2(Math.abs(det), dot) * 180) / Math.PI);
  }
  function draft() {
    if (!plan || !anchors.length) return { points: [], anchors: [], cursor };
    const [x, y] = anchors[0],
      end = cursor || anchors[0];
    let points = [];
    if (tool === 'circle') {
      const r = distance(end, [x, y]);
      for (let i = 0; i <= 48; i++)
        points.push([x + r * Math.cos((i * Math.PI) / 24), y + r * Math.sin((i * Math.PI) / 24)]);
    } else if (tool === 'rectangle') {
      points = [[x, y], [x, end[1]], end, [end[0], y], [x, y]];
    } else {
      points.push([x, y]);
      for (let i = 0; i < anchors.length; i++) {
        const a = anchors[i],
          b = anchors[i + 1] || pending || end;
        const sweep = segments[i]?.sweep ?? (pending ? arcAngle(a, b, end) : 0);
        if (sweep && Math.abs(sweep) <= 330) {
          const dx = b[0] - a[0],
            dy = b[1] - a[1],
            t = (sweep * Math.PI) / 180;
          const u = a[0] + dx / 2 - dy / (2 * Math.tan(t / 2)),
            v = a[1] + dy / 2 + dx / (2 * Math.tan(t / 2));
          for (let j = 1; j < 40; j++) {
            const s = Math.sin((t * j) / 40),
              c = Math.cos((t * j) / 40);
            points.push([u + c * (a[0] - u) - s * (a[1] - v), v + s * (a[0] - u) + c * (a[1] - v)]);
          }
        }
        points.push(b);
      }
    }
    return { points, anchors, cursor };
  }
  function sketch(feature) {
    const id = nextId();
    if (commit({ op: 'add', node: { id, feature } }, id, true)) pending = null;
  }
  function close(closing = 0) {
    if (!segments.length || pending) {
      note('Complete at least one segment first.', true);
      return;
    }
    sketch({ kind: 'path', x: anchors[0][0], y: anchors[0][1], segments, closing });
  }
  function clickSketch(p) {
    const a = anchors.at(-1);
    if (!a) {
      anchors.push(p);
      draw();
      return;
    }
    const [x, y] = a;
    if (tool === 'circle') {
      sketch({ kind: 'circle', x, y, radius: distance(a, p) });
      return;
    }
    if (tool === 'rectangle') {
      sketch({
        kind: 'rectangle',
        x: (x + p[0]) / 2,
        y: (y + p[1]) / 2,
        width: Math.abs(x - p[0]),
        height: Math.abs(y - p[1]),
      });
      return;
    }
    if (tool === 'arc' && !pending) {
      if (distance(p, a) > 1e-6) pending = p;
      draw();
      return;
    }
    const b = pending || p,
      sweep = pending ? arcAngle(a, b, p) : 0;
    if (pending && (!sweep || Math.abs(sweep) > 330)) {
      note('Pick a point off the chord, with sweep below 330°.', true);
      return;
    }
    pending = null;
    if (distance(b, anchors[0]) < 1e-5) {
      close(sweep);
      return;
    }
    if (distance(a, b) < 1e-5) return;
    segments.push({
      length: distance(a, b),
      angle: (Math.atan2(b[1] - y, b[0] - x) * 180) / Math.PI,
      sweep,
    });
    anchors.push(b);
    draw();
  }
  function start(k) {
    operation = null;
    proposal = null;
    inspect();
    if (!plan || !['line', 'arc'].includes(k) || !['line', 'arc'].includes(tool)) changeView(true);
    pending = null;
    tool = k;
    cursor = null;
    draw();
    note('Sketch on XY · dimensions are editable after closing');
  }
  for (const k of ['line', 'arc', 'circle', 'rectangle'])
    button($('sketch'), label(k), () => start(k)).dataset.tool = k;
  for (const k of [
    'extrude',
    'revolve',
    'sweep',
    'loft',
    'nurbs',
    'surface',
    'curve',
    'fillet',
    'chamfer',
    'detail',
    'boolean',
    'assembly',
  ])
    button($('features'), k === 'nurbs' ? 'NURBS' : label(k), () => addFeature(k));
  $('move').dataset.tool = 'move';
  $('move').onclick = () => {
    const moving = tool === 'move';
    changeView(false);
    if (!moving) tool = 'move';
    draw();
  };
  $('mate').onclick = () => {
    if (!state.scene.bodies.length) {
      note('Create the solids first', true);
      return;
    }
    if (state.scene.solver) {
      select(state.nodes.at(-1).id);
      return;
    }
    select(isSketch(selected) || ['surface', 'curve'].includes(current()?.feature.kind) ? state.scene.bodies.at(-1).id : selected);
    $('placement').open = true;
    $('placement').scrollIntoView({ block: 'nearest' });
    note('Select an earlier reference and mate type. Apply to solve.');
  };
  $('close').onclick = () => close();
  $('cancel').onclick = () => {
    resetTool();
    pending = null;
    draw();
  };
  $('model').onclick = () => changeView(false);
  $('plan').onclick = () => changeView(true);
  $('fit').onclick = () => {
    view.fit(state.scene, plan);
    draw();
  };
  $('top').onclick = () => {
    view.top();
    draw();
  };
  $('grid').onchange = () => draw();
  ink.onwheel = (e) => {
    e.preventDefault();
    view.zoom(Math.exp(-Math.sign(e.deltaY) * 0.13));
    draw();
  };
  function clearDrag() {
    if (drag?.frame != null) cancelAnimationFrame(drag.frame);
    drag = null;
  }
  function cancelDrag() {
    clearDrag();
    draw();
  }
  // Resolve only against the committed scene, never the preceding preview.
  // Reuse each mesh array so the viewport keeps its existing GPU buffers.
  function translatedScene({ id, delta, bounds, clashes }, cmd) {
    const shift = p => p.map((x, i) => x + delta[i]);
    const bodies = state.scene.bodies.map(body => body.id !== id ? body : {
      // Ordinary previews are relative to the committed mesh. Once a rigid
      // patch has installed a base mesh, preview from that same origin.
      ...body, bounds, delta: body.delta ? [cmd.x, cmd.y, 0] : delta,
      blend_edges: body.blend_edges.map(([key, a, b]) => [key, shift(a), shift(b)]),
    });
    return { ...state.scene, bodies, clashes };
  }
  // A drag owns one immutable node at one revision. Only its XY offsets
  // change, so comparing the snapped pose also deduplicates rejected edits.
  function previewMove(move, x, y) {
    if (drag !== move || state.revision !== move.revision) return;
    const [dx, dy] = view.delta(x - move.x, y - move.y);
    const quant = (a) => ($('snap').checked ? Math.round(a / grid()) * grid() : round(a));
    const base = move.node.pose;
    const px = base.x + quant(dx), py = base.y + quant(dy);
    if (px === move.px && py === move.py) return;
    move.px = px;
    move.py = py;
    move.cmd = null;
    if (px === base.x && py === base.y) {
      draw();
      note('Position unchanged');
      return;
    }
    const cmd = { op: 'move', id: move.node.id, x: px, y: py };
    try {
      const candidate = edit(cmd, true, move.revision);
      draw(candidate.translation ? translatedScene(candidate.translation, cmd) : candidate.scene);
      move.cmd = cmd;
      note('Offset X ' + round(px) + ' · Y ' + round(py));
    } catch (error) {
      draw();
      fail(error);
    }
  }
  ink.onpointerdown = (e) => {
    if (drag) return;
    const pointerId = e.pointerId;
    ink.setPointerCapture(pointerId);
    const x = e.offsetX,
      y = e.offsetY;
    if (e.shiftKey || e.button === 1) {
      drag = { pointerId, x, y, pan: true };
      return;
    }
    if (plan && tool) {
      clickSketch(snap(x, y));
      return;
    }
    const id = view.pick(x, y);
    if (tool === 'move' && id) {
      const node = state.nodes.find((n) => n.id === id);
      if (view.flat || ['fixed', 'coaxial'].includes(node.pose.mate)) {
        note('Use an oblique view and a mate with free XY offsets.', true);
        return;
      }
      drag = { pointerId, x, y, node, revision: state.revision, px: node.pose.x, py: node.pose.y };
      return;
    }
    drag = { pointerId, x, y, id, pan: plan, travel: 0 };
  };
  ink.onpointermove = (e) => {
    const x = e.offsetX,
      y = e.offsetY;
    if (drag) {
      if (drag.pointerId !== e.pointerId) return;
      if (drag.node) {
        const move = drag;
        move.latestX = x;
        move.latestY = y;
        if (move.frame == null) {
          move.frame = requestAnimationFrame(() => {
            move.frame = null;
            previewMove(move, move.latestX, move.latestY);
          });
        }
      } else {
        const dx = x - drag.x, dy = y - drag.y;
        if (drag.pan) view.pan(dx, dy);
        else view.orbit(dx, dy);
        drag.travel += Math.hypot(dx, dy);
        drag.x = x;
        drag.y = y;
        draw();
      }
    } else if (plan) {
      cursor = snap(x, y);
      $('coords').textContent = cursor.map(round).join(' , ');
      if (tool) draw();
    }
  };
  ink.onpointerup = (e) => {
    if (drag?.pointerId !== e.pointerId) return;
    const prev = drag;
    // Release may arrive before the next frame or beyond the last move.
    if (prev.node) previewMove(prev, e.offsetX, e.offsetY);
    clearDrag();
    if (prev.node) {
      if (prev.cmd && prev.revision === state.revision) {
        // A successful commit already draws via update(). Restore the scene on failure.
        if (!commit({ ...prev.cmd, incremental: true, rigid: true }, prev.node.id, false, prev.revision)) draw();
      }
    } else if (prev.travel < 4 && !pickBlend(prev.x, prev.y) && prev.id) select(prev.id);
  };
  ink.onpointercancel = ink.onlostpointercapture = (e) => {
    if (drag?.pointerId === e.pointerId) cancelDrag();
  };
  $('undo').onclick = () => commit({ op: 'undo' }, selected, true);
  $('redo').onclick = () => commit({ op: 'redo' }, selected, true);
  $('new').onclick = () => {
    commit({ op: 'load', nodes: [] });
  };
  $('sample').onclick = $('demo').onclick = () => {
    commit({ op: 'load', nodes: bearing() }, 0, true);
  };
  $('spline-pair').onclick = () => {
    if (commit({ op: 'load', nodes: splinePair() }, 0, true)) {
      note('Spline pair · switch Union to Cut to see just the material above the second surface.');
    }
  };
  $('clevis').onclick = () => {
    if (commit({ op: 'load', nodes: clevis() }, 0, true)) {
      note('Clevis · set Pin holes to intersection to see the material removed from each arm.');
    }
  };
  $('junction').onclick = () => {
    if (commit({ op: 'load', nodes: threeAxis() }, 0, true)) {
      note('3-axis block · edit Y bore radius to change the intersection of the three passages.');
    }
  };
  $('manifold').onclick = () => {
    if (commit({ op: 'load', nodes: manifold() }, 0, true)) {
      note('37° port · change the cutter radius or preview steps, then export STEP.');
    }
  };
  $('linkage').onclick = () => {
    if (commit({ op: 'load', nodes: fourBar() }, 0, true)) {
      note('Four-bar · set the crank target or test joint travel to measure loop closure.');
    }
  };
  $('cover').onclick = () => commit({ op: 'load', nodes: cover() }, 0, true);
  $('step').onclick = () => {
    try {
      save('Workbench.step', doc.step());
      if (state.scene.paths?.length) return note('Exported NURBS curves in mm');
      if (state.scene.surfaces?.length) return note('Exported spline sheets and trim curves in mm');
      note(
        state.scene.bodies.some((b) => b.boolean_result?.quality === 'fitted')
          ? 'Exported STEP in mm · includes fitted NURBS trims'
          : state.scene.bodies.every((b) => b.analytic_volume != null || b.spline_step)
          ? 'Exported exact surfaces in mm'
          : state.scene.bodies.every(
                (b) =>
                  b.analytic_volume != null || b.spline_step || b.boolean_result?.quality === 'bounded',
              )
            ? 'Exported STEP in mm · includes tolerance-bounded trims'
            : 'Exported STEP in mm · includes faceted geometry',
      );
    } catch (e) {
      fail(e);
    }
  };
  $('properties').onclick = () => {
    if (importProperties) save('STEP-properties.json', JSON.stringify(importProperties, null, 2));
  };
  $('save').onclick = () => save('Workbench.forma.json', documentText());
  $('open').onclick = () => $('file').click();
  $('heal').onclick = () => $('heal-file').click();
  $('file').onchange = () => openFile($('file'), false);
  $('heal-file').onchange = () => openFile($('heal-file'), true);
  function loadDesign({ nodes, motion = 'inspection' }) {
    if (![...$('motion').options].some(option => option.value === motion)) {
      throw Error('Unknown simulation fixture');
    }
    return commit({ op: 'load', nodes }, 0, true, undefined, motion);
  }
  async function openFile(input, heal) {
    if (drag?.node) cancelDrag();
    try {
      const file = input.files[0];
      if (!file) return;
      const step = /\.ste?p$/i.test(file.name);
      if (heal && !step) throw Error('Choose a STEP solid to heal');
      // Bound file reads, allowing whitespace in older indented JSON. Rust
      // checks the actual reload budget on normalized nodes for both formats.
      if (file.size > 8_000_000) throw Error('File exceeds 8 MB. Split the model before opening.');
      const text = await file.text();
      const data = JSON.parse(
        heal ? doc.read_step_with_healing(text, 0.001) : step ? doc.read_step(text) : text,
      );
      if (data.version !== 1) throw Error('Unknown design format');
      if (loadDesign(data) && step && data.step_properties) {
        importProperties = data.step_properties;
        $('properties').hidden = false;
        if (heal) {
          const count = importProperties.healing.repairs.length;
          note(count ? `Applied ${count} STEP repairs · See STEP properties ↓` : 'No STEP repairs needed');
        }
      }
    } catch (e) {
      fail(e);
    } finally {
      input.value = '';
    }
  }
  const resize = new ResizeObserver(() => draw());
  $('back').onclick = () => {
    clearDrag();
    resize.disconnect();
    view.destroy();
    doc.free();
    root.remove();
  };
  // Keep the original string, including malformed JSON, independently of
  // status messages and subsequent edits. Only an explicit replacement can
  // resume autosave after a failed restore.
  function protectDraft(raw, message, previous) {
    const warning = $('draft-warning');
    warning.hidden = false;
    const reason = element('span', warning, message);
    element('span', warning, 'Autosave paused. Use Save design for new edits.');
    if (previous) {
      button(warning, 'Restore draft', () => {
        try {
          if (!loadDesign(previous)) throw Error($('status').textContent);
          autosavePaused = false;
          warning.hidden = true;
        } catch (e) {
          reason.textContent = 'Draft could not be opened. ' + e.message;
        }
      });
    }
    if (raw !== null) {
      button(warning, 'Download draft', () => save('Workbench-draft.forma.json', raw));
      button(warning, 'Replace draft', () => {
        if (!confirm('Replace the saved draft with the current design and resume autosave?')) return;
        try {
          if (localStorage.getItem(key) !== raw) throw Error('Draft changed. Reopen before replacing it.');
          writeDraft();
          autosavePaused = false;
          warning.hidden = true;
        } catch (e) {
          fail(e);
        }
      });
    }
  }
  if (initial) {
    try {
      if (loadDesign(initial)) {
        note('Edit the feature tree, apply changes, then simulate a new revision. The original project stays saved.');
      }
    } catch (e) {
      fail(e);
    }
  }
  let raw = null;
  try {
    // Older builds shadowed the machine key with the sketch draft() function.
    // Its source text identifies no particular machine. Offer the bytes for
    // recovery without loading them into a different project or deleting them.
    const legacy = Object.keys(localStorage).filter(k => k.startsWith(prefix + 'function '));
    legacy.forEach((k, i) => {
      button($('clearance').parentElement, 'Download older draft ' + (i + 1), () => {
        const text = localStorage.getItem(k);
        if (text !== null) save('Workbench-older-' + (i + 1) + '.forma.json', text);
      });
    });
    raw = localStorage.getItem(key);
    if (raw !== null) {
      const parsed = JSON.parse(raw);
      const saved = Array.isArray(parsed) ? { nodes: parsed } : parsed;
      if (!Array.isArray(saved?.nodes) || (saved.version !== undefined && saved.version !== 1)) {
        throw Error('Unknown design format');
      }
      if (initial) {
        if (!state || JSON.stringify(saved) !== documentText()) {
          protectDraft(raw, 'A separate machine draft is available.', saved);
        }
      } else if (!loadDesign(saved)) {
        throw Error($('status').textContent);
      }
    }
    autosavePaused = !$('draft-warning').hidden;
  } catch (e) {
    protectDraft(raw, 'Draft could not be opened. ' + e.message);
  }
  if (!state) {
    state = edit({ op: 'load', nodes: [] }, true);
    view.fit(state.scene);
    update();
    if (!initial) note('Choose a sketch tool or load a design');
  }
  resize.observe(ink);
}
