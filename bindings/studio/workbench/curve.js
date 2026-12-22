// UI drafts only. Evaluation, placement, refinement and sampling live in Rust.
export function curve(name = 'Quarter circle') {
  const axis = { degree: 2, knots: [0, 0, 0, 1, 1, 1], periodic: false };
  const tolerance_mm = 0.05;
  if (name === 'Periodic ring') {
    const controls = Array.from({ length: 8 }, (_, i) => {
      const a = i * Math.PI / 4;
      return [20 * Math.cos(a), 20 * Math.sin(a), 3 * Math.sin(2 * a), 1];
    });
    return { axis: { periodic: true, degree: 3, knots: Array.from({ length: 15 }, (_, i) => i - 3) },
      controls, tolerance_mm };
  }
  if (name === 'Blade section') {
    axis.knots = [2, 2, 2, 4, 4, 4];
    return { axis, tolerance_mm, controls: [[0, 0, 2, 1], [40, 0, 10, 0.75], [80, 0, 18, 1]] };
  }
  return { axis, tolerance_mm, controls: [[10, 0, 0, 1], [10, 10, 0, Math.SQRT1_2], [0, 10, 0, 1]] };
}

export function curveEditor({ pad, node, create, element, button, field, query, commit, note }) {
  if (create) {
    const select = element('select', element('label', pad, 'Starting curve'));
    select.id = 'wb-curve-preset';
    for (const name of ['Quarter circle', 'Periodic ring', 'Blade section']) element('option', select, name);
    select.onchange = () => {
      node.feature.curve = curve(select.value);
      render();
    };
  }
  const panel = element('div', pad);
  function render() {
    panel.replaceChildren();
    const c = node.feature.curve;
    const { degree, knots, periodic } = c.axis;
    const lo = knots[degree], hi = knots.at(-degree - 1);
    element('small', panel, (periodic ? 'Periodic' : 'Clamped') + ' · degree ' + degree +
      ' · ' + c.controls.length + ' poles · domain [' + lo + ', ' + hi + ']');
    const knotText = element('small', panel, 'Knots ' + knots.join(', '));
    knotText.style.overflowWrap = 'anywhere';
    field(panel, c, 'tolerance_mm', '/feature/curve', 'Chord error mm');
    if (!create) {
      const t = element('input', element('label', panel, 'Parameter t'));
      t.type = 'number';
      t.id = 'wb-curve-t';
      t.step = 'any';
      t.value = periodic ? lo + (knots[degree + 1] - lo) / 2 : (lo + hi) / 2;
      t.oninput = (event) => { event.stopPropagation(); out.textContent = ''; delete out.dataset.result; };
      const actions = element('div', panel, '', 'actions');
      const out = element('small', panel);
      out.id = 'wb-curve-result';
      out.style.whiteSpace = 'pre-wrap';
      const format = (point) => point.map((x) => +x.toFixed(6)).join(', ');
      button(actions, 'Evaluate', () => {
        try {
          const sample = query({ op: 'evaluate', t: t.valueAsNumber });
          out.textContent = 'XYZ ' + format(sample.point) + '\nTangent ' + format(sample.tangent);
          out.dataset.result = JSON.stringify(sample);
        } catch (error) { out.textContent = String(error); }
      }).id = 'wb-curve-evaluate';
      button(actions, 'Insert knot', () => {
        if (pad.dataset.dirty) return note('Apply your pending changes first.', true);
        commit({ op: 'insert_knot', axis: 'u', id: node.id, value: t.valueAsNumber });
      }).id = 'wb-curve-insert';
    }
    c.controls.forEach((p, i) => {
      const box = element('details', panel);
      element('summary', box, 'Pole ' + (i + 1));
      box.open = i === 0;
      ['X mm', 'Y mm', 'Z mm', 'Weight'].forEach((label, k) =>
        field(box, p, String(k), '/feature/curve/controls/' + i, label));
    });
  }
  render();
}
