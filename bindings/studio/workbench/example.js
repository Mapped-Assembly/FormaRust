// Editable bearing pedestal. Every operation is an ordinary document node.
export function bearing() {
  const nodes = [];
  function add(feature, pose = {}) {
    const id = nodes.length + 1;
    nodes.push({ id, feature, pose });
    return id;
  }
  function turn(ri, ro, h, parent) {
    const profile = add({ kind: 'rectangle', x: 0, y: 0, width: ro - ri, height: h });
    return add({ kind: 'revolve', profile, offset: (ri + ro) / 2 }, { mate: 'stack', parent });
  }
  const blank = add({ kind: 'rectangle', x: 0, y: 0, width: 106, height: 70 });
  const stock = add({ kind: 'extrude', profile: blank, height: 10 });
  let base = add({ kind: 'fillet', body: stock, radius: 10, corner: 0 });
  const hole = add({ kind: 'circle', x: 0, y: 0, radius: 4 });
  const bore = add({ kind: 'circle', x: 0, y: 0, radius: 13 });
  for (const [x, y] of [
    [0, 0],
    [-40, -22],
    [40, -22],
    [40, 22],
    [-40, 22],
  ]) {
    const tool = add({ kind: 'extrude', profile: x ? hole : bore, height: 26 }, { x, y, z: -5 });
    base = add({ kind: 'boolean', left: base, right: tool, mode: 'cut' });
  }
  const flange = turn(13, 29, 5, base);
  const hub = turn(13, 22, 14, flange);
  turn(13, 18, 3, hub);
  return nodes;
}

// Editable flange with curved mounting ears, counterbores and a spigot.
export function cover() {
  const nodes = [];
  function add(feature, name, pose = {}) {
    const id = nodes.length + 1;
    nodes.push({ id, feature, name, pose });
    return id;
  }
  const disc = (radius) => add({ kind: 'circle', x: 0, y: 0, radius }, 'Ø' + 2 * radius);
  const stock = (profile, height, x = 0, y = 0, z = 0) =>
    add({ kind: 'extrude', profile, height }, 'Stock', { x, y, z });
  let body = stock(disc(43), 10);
  const combine = (mode, right, name) =>
    (body = add({ kind: 'boolean', mode, left: body, right }, name));
  const ears = [
    [36, 24],
    [-36, 24],
    [-36, -24],
    [36, -24],
  ];
  const ear = disc(12);
  for (const [x, y] of ears) combine('union', stock(ear, 10, x, y), 'Mounting ear');
  body = add({ kind: 'fillet', body, corner: 0, radius: 3.5 }, 'Root blends');
  const flats = add({ kind: 'rectangle', x: 0, y: 0, width: 106, height: 82 }, 'Mill flats');
  combine('intersect', stock(flats, 12, 0, 0, -1), 'Port flats');
  combine('union', stock(disc(26), 10, 0, 0, 10), 'Bearing boss');
  combine('cut', stock(disc(14), 24, 0, 0, -2), 'Shaft bore');
  combine('cut', stock(disc(20), 6, 0, 0, 15), 'Bearing seat');
  const bolt = disc(4),
    recess = disc(7);
  for (const [x, y] of ears) {
    combine('cut', stock(bolt, 12, x, y, -1), 'Bolt hole');
    combine('cut', stock(recess, 4, x, y, 7), 'Bolt seat');
  }
  const window = add({ kind: 'rectangle', x: 0, y: 0, width: 24, height: 8 }, 'Oil passage');
  for (const y of [-33, 33]) {
    const slot = stock(window, 12, 0, y, -1);
    combine(
      'cut',
      add({ kind: 'fillet', body: slot, radius: 3.5, corner: 0 }, 'Port radii'),
      'Oil passage',
    );
  }
  return nodes;
}
