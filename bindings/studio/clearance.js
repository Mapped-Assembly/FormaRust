// The only source of decisions, witnesses and diagnostic poses is the Rust Scene.
import { layout } from './clearance-ui.js';
import { inspectionView } from './clearance-view.js';

const number = (n) => Number(n.toFixed(9)).toString();
const point = (p) => p.map((n) => n.toFixed(4)).join('   ');
const title = (s) => s[0].toUpperCase() + s.slice(1);
const text = (e) => e.message || String(e);
function download(data, name) {
  const url = URL.createObjectURL(data);
  const link = document.createElement('a');
  link.href = url;
  link.download = name;
  link.click();
  setTimeout(() => URL.revokeObjectURL(url), 30000);
}

// This is a separate static observation. A verified sweep has no limiting pair.
// Never reinterpret a sampled distance as a minimum over the full path.
function endpoint(create, scene, request, id) {
  const pose = create(JSON.parse(scene.sample_sweep(request, 1)), id);
  try {
    const fit = JSON.parse(pose.non_penetration_report());
    return fit.pairs
      .filter((p) => p.active && p.closest?.gap_mm != null)
      .sort((a, b) => a.closest.gap_mm - b.closest.gap_mm)[0];
  } finally {
    pose.free();
  }
}

function inspect(create, input) {
  const { scene, request } = input;
  if (!scene?.id || !scene.non_penetration || !request)
    throw Error('Open a protected sweep JSON containing scene and request.');
  const source = create(scene, scene.id);
  try {
    const command = JSON.stringify(request);
    const report = JSON.parse(source.verify_sweep(command));
    const sample = report.bracket?.[1] ?? (report.path_verified ? 1 : 0);
    const end = report.path_verified ? endpoint(create, source, command, scene.id) : null;
    const rule = end?.rule ?? scene.non_penetration.rules.find((r) => r.id === report.rule_id);
    const witness = end?.closest ?? report.witness;
    // The report's surface_ids are sorted. Its witnesses follow authored A/B.
    const ids = rule ? [rule.a.surface_id, rule.b.surface_id] : [];
    const meshes = (u) => JSON.parse(source.inspection_meshes(command, u));
    return { source, report, sample, rule, ids, witness, meshes, initial: meshes(sample) };
  } catch (error) {
    source.free();
    throw error;
  }
}

export function mountInspector(container, create, examples, { leave, exportHtml } = {}) {
  const root = container.attachShadow({ mode: 'open' });
  root.innerHTML = layout;
  const $ = (id) => root.getElementById(id);
  const cases = [...examples];
  const buttons = [$('surface-a'), $('surface-b')];
  let active,
    scheduled,
    loading = 0,
    imported = false;
  const view = inspectionView(root, (id) =>
    buttons.forEach((b, i) => {
      b.setAttribute('aria-pressed', String(!!id && active?.ids[i] === id));
    }),
  );
  const controls = [
    'start',
    'safe-pose',
    'sample',
    'focus',
    'scrub',
    'report-json',
    'export-html',
    'fit',
    'zoom-in',
    'zoom-out',
  ];
  function disable(value) {
    for (const id of controls) $(id).disabled = value;
    $('mesh').hidden = $('overlay').hidden = value;
    $('picked').textContent = '';
  }
  function invalidate(error) {
    active?.source.free();
    active = null;
    disable(true);
    $('error').hidden = false;
    $('error').textContent = text(error);
    $('shell').dataset.state = 'unresolved';
    $('decision').textContent = 'Unresolved';
    $('reason').textContent = 'No usable sweep evidence for this input.';
    $('reason').removeAttribute('data-reason');
    for (const id of [
      'gap',
      'required',
      'interval',
      'rule',
      'source',
      'safe',
      'progress',
      'pose',
      'queries',
      'rules',
      'pair-heading',
      'interval-heading',
      'scale-text',
    ]) {
      $(id).textContent = '—';
      $(id).removeAttribute('title');
      for (const key of ['mm', 'hi', 'lo']) delete $(id).dataset[key];
    }
    $('prefix').style.width = '0%';
    $('limit').hidden = $('legend-limit').hidden = true;
    $('legend-rest').hidden = false;
    $('scrub').value = 0;
    for (const b of buttons) {
      b.hidden = true;
      delete b.dataset.pointMm;
    }
  }
  function show(u, reset = false) {
    if (!active) return;
    const { ids, witness, sample, meshes, report, initial } = active;
    const atSample = u === sample;
    const verified = report.path_verified || (u <= report.safe_fraction && report.decision === 'blocked');
    $('pose').textContent =
      atSample && witness
        ? report.path_verified
          ? 'Verified endpoint'
          : 'Blocked witness'
        : verified
          ? 'Verified prefix'
          : u === 0
            ? 'Starting pose'
            : 'Unverified sample';
    $('progress').textContent = 'u = ' + u.toFixed(7);
    $('scrub').value = u;
    view.show(atSample ? initial : meshes(u), ids, witness, atSample, reset);
  }
  function jump(u, reset = false) {
    cancelAnimationFrame(scheduled);
    try {
      show(u, reset);
    } catch (error) {
      invalidate(error);
    }
  }
  function display(entry) {
    cancelAnimationFrame(scheduled);
    try {
      const next = inspect(create, entry.input);
      active?.source.free();
      active = next;
      disable(false);
      $('error').hidden = true;
      const { report, rule, witness, ids, sample } = active;
      const { decision, reason, bracket, safe_fraction: safe, stats } = report;
      const verified = report.path_verified;
      $('shell').dataset.state = decision;
      $('decision').textContent = title(decision);
      $('reason').dataset.reason = reason || '';
      $('reason').textContent = verified
        ? 'All active rules passed over the full interval.'
        : {
            insufficient_gap: 'The gap falls below the required clearance.',
            shell_overlap: 'The occupied shells overlap.',
            interior_overlap: 'Solid interiors overlap.',
            unapproved_touch: 'Contact is outside the allowed interfaces.',
          }[reason] || title((reason || 'No proof available').replaceAll('_', ' '));
      $('interval-heading').textContent = bracket
        ? 'First limit · normalized time'
        : title(decision) + ' interval';
      $('interval').textContent = bracket ? bracket.map((n) => n.toFixed(10)).join(' – ') : '0 – 1';
      for (const [i, key] of ['lo', 'hi'].entries()) {
        if (bracket) $('interval').dataset[key] = bracket[i];
        else delete $('interval').dataset[key];
      }
      $('pair-heading').textContent = verified
        ? 'Closest at endpoint'
        : witness
          ? 'Limiting surfaces'
          : 'Unresolved pair';
      $('rule').textContent = rule ? 'Rule · ' + rule.id : 'No pair established';
      for (const [id, value] of [
        ['gap', witness?.gap_mm],
        ['required', witness?.required_gap_mm ?? rule?.required_gap_mm],
      ]) {
        $(id).removeAttribute('title');
        $(id).textContent = value == null ? '—' : number(value);
        if (value == null) delete $(id).dataset.mm;
        else {
          $(id).dataset.mm = value;
          $(id).title = String(value) + ' mm';
        }
      }
      buttons.forEach((b, i) => {
        const side = 'ab'[i],
          id = ids[i],
          p = witness?.['point_' + side + '_mm'];
        b.hidden = !id;
        b.querySelector('strong').textContent = id || '';
        b.querySelector('span').textContent = witness
          ? witness[side + '_feature'] + ' · triangle ' + witness[side + '_triangle']
          : 'No witness';
        b.querySelector('code').textContent = p ? point(p) : '';
        if (p) b.dataset.pointMm = JSON.stringify(p);
        else delete b.dataset.pointMm;
        b.onclick = () => {
          jump(sample);
          if (active) view.select(id);
        };
      });
      $('source').textContent = witness
        ? (verified ? 'At u = 1 only. ' : 'At the blocked upper bound. ') +
          'Points are world XYZ in mm before shell thickness.'
        : 'No measured witness. The motion has no clearance proof.';
      $('focus').disabled = !witness;
      $('sample').textContent = verified ? 'Endpoint' : witness ? 'Witness' : 'End sample';
      $('safe-pose').hidden = !bracket;
      $('rules').textContent = stats.rules;
      $('queries').textContent = stats.queries.toLocaleString('en-US');
      $('prefix').style.width = safe * 100 + '%';
      $('limit').hidden = $('legend-limit').hidden = !bracket;
      $('limit').style.left = sample * 100 + '%';
      $('legend-rest').hidden = verified;
      $('safe').textContent =
        decision === 'unresolved' ? 'No verified advance' : 'Verified to ' + number(safe * 100) + '%';
      jump(sample, true);
    } catch (error) {
      invalidate(error);
    }
  }
  const addOption = (entry) => $('case').add(new Option(entry.name, String($('case').length)));
  cases.forEach(addOption);
  $('case').onchange = () => {
    ++loading;
    display(cases[$('case').selectedIndex]);
  };
  $('open').onclick = () => $('open-file').click();
  $('open-file').onchange = async (e) => {
    const file = e.target.files[0];
    if (!file) return;
    const token = ++loading;
    e.target.value = '';
    try {
      const raw = await file.text();
      if (token !== loading) return;
      const entry = { name: file.name, input: JSON.parse(raw) };
      if (imported) {
        cases.pop();
        $('case').remove($('case').length - 1);
      }
      imported = true;
      cases.push(entry);
      addOption(entry);
      $('case').selectedIndex = cases.length - 1;
      display(entry);
    } catch (error) {
      $('case').selectedIndex = -1;
      invalidate(error);
    }
  };
  $('scrub').oninput = () => {
    const u = $('scrub').valueAsNumber;
    cancelAnimationFrame(scheduled);
    scheduled = requestAnimationFrame(() => jump(u));
  };
  $('start').onclick = () => jump(0);
  $('safe-pose').onclick = () => jump(active.report.safe_fraction);
  $('sample').onclick = () => jump(active.witness ? active.sample : 1);
  $('focus').onclick = () => {
    jump(active.sample);
    if (active) view.focus();
  };
  $('report-json').onclick = () =>
    download(
      new Blob([JSON.stringify(active.report, null, 2)], { type: 'application/json' }),
      'sweep-report.json',
    );
  $('export-html').hidden = !exportHtml;
  $('export-html').onclick = async () => {
    try {
      download(await exportHtml(cases[$('case').selectedIndex]), 'FormaRust-Clearance.html');
    } catch (error) {
      $('error').hidden = false;
      $('error').textContent = text(error);
    }
  };
  $('leave').hidden = !leave;
  $('leave').onclick = leave;
  display(cases[0]);
  return () => {
    ++loading;
    cancelAnimationFrame(scheduled);
    active?.source.free();
    active = null;
    view.destroy();
  };
}
