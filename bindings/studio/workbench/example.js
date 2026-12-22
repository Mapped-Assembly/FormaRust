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

// The control net is independent of the preview subdivision count.
export function freeform() {
  const axis = { degree: 3, knots: [0, 0, 0, 0, 1, 1, 1, 1] };
  return {
    u: axis,
    v: structuredClone(axis),
    steps: 24,
    net: Array.from({ length: 4 }, (_, i) =>
      Array.from({ length: 4 }, (_, j) => [
        (i - 1.5) * 24,
        (j - 1.5) * 18,
        i * j * (3 - i) * (3 - j) ? (i === j ? 34 : 5) : 12,
        i === j && i === 1 ? 1.7 : 1,
      ]),
    ),
  };
}

export function fourBar() {
  const nodes = [];
  function add(feature, name, pose = {}) {
    const id = nodes.length + 1;
    nodes.push({ id, feature, name, pose });
    return id;
  }
  const hole = add({ kind: 'circle', x: 0, y: 0, radius: 2 }, 'Pin diameter');
  function link(name, length, x, y, z, yaw) {
    const profile = add(
      { kind: 'rectangle', width: length + 10, height: 10, x: 0, y: 0 },
      name + ' blank',
    );
    let body = add({ kind: 'extrude', profile, height: 6 }, 'Plate');
    body = add({ kind: 'fillet', body, radius: 4.75, corner: 0 }, 'End radii');
    for (const side of [-1, 1]) {
      const right = add({ kind: 'extrude', profile: hole, height: 8 }, 'Pin drill', {
        x: (side * length) / 2,
        z: -1,
      });
      body = add(
        { kind: 'boolean', left: body, right, mode: 'cut' },
        side === 1 ? name : 'First pin',
        side === 1 ? { x, y, z, yaw } : {},
      );
    }
    return body;
  }
  const a = link('Ground', 64, 0, 0, 0, 0),
    b = link('Crank', 36, -21, 14, 8, 48),
    c = link('Rocker', 36, 44, 15, 8, 56),
    d = link('Coupler', 64, 22, 29, 16, 2);
  const joint = (a, b, x, y) => ({ kind: 'revolute', a, b, p: [x, 0, 8], q: [y, 0, 0] });
  const drive = { kind: 'angle', a, b, u: [1, 0, 0], v: [1, 0, 0], value: 52 };
  add(
    {
      kind: 'assembly',
      grounded: [a],
      constraints: [
        drive,
        joint(a, b, -32, -18),
        joint(a, c, 32, -18),
        joint(b, d, 18, -32),
        joint(c, d, 18, 32),
      ],
    },
    'Four-bar constraints',
  );
  return nodes;
}

// A through port crosses both walls of a hollow cylinder at 37 degrees.
export function manifold() {
  const theta = (37 * Math.PI) / 180;
  const circle = (id, radius) => ({
    id,
    name: 'Ø' + 2 * radius,
    feature: { kind: 'circle', x: 0, y: 0, radius },
  });
  const stock = (id, name, height, pose) => ({
    id,
    name,
    pose,
    feature: { kind: 'extrude', profile: id - 1, height },
  });
  return [
    circle(1, 16),
    stock(2, 'Barrel', 80, { z: -40 }),
    circle(3, 10),
    stock(4, 'Main bore', 90, { z: -45 }),
    {
      id: 5,
      name: 'Hollow barrel',
      feature: { kind: 'boolean', mode: 'cut', left: 2, right: 4, exact: true },
    },
    circle(6, 6),
    stock(7, 'Oblique tool', 100, { x: -50 * Math.sin(theta), z: -50 * Math.cos(theta), pitch: 37 }),
    {
      id: 8,
      name: 'Cross-drilled port',
      feature: { kind: 'boolean', mode: 'cut', left: 5, right: 7, preview_steps: 24, exact: false },
      pose: { roll: 65, yaw: -30 },
    },
  ];
}

// Three communicating bores in a single rounded billet.
export function threeAxis() {
  const nodes = [
    { id: 1, name: 'Billet sketch', feature: { kind: 'rectangle', x: 0, y: 0, width: 60, height: 44 } },
    { id: 2, name: 'Stock', feature: { kind: 'extrude', profile: 1, height: 40 }, pose: { z: -20 } },
    { id: 3, name: 'Corner radii', feature: { kind: 'fillet', body: 2, radius: 6, corner: 0 } },
  ];
  for (const [axis, radius, pose] of [
    ['Z', 10, { z: -50 }],
    ['X', 8, { pitch: 90, x: -50 }],
    ['Y', 6, { pitch: 90, yaw: 90, y: -50 }],
  ]) {
    const id = nodes.length + 1;
    nodes.push(
      { id, name: axis + ' bore radius', feature: { kind: 'circle', radius, x: 0, y: 0 } },
      {
        id: id + 1,
        name: axis + ' drill',
        feature: { kind: 'extrude', profile: id, height: 100 },
        pose,
      },
      {
        id: id + 2,
        name: axis + ' through cut',
        feature: {
          kind: 'boolean',
          left: id - 1,
          right: id + 1,
          mode: 'cut',
          exact: axis === 'Z',
          ...(axis === 'Z' ? {} : { preview_steps: 24 }),
        },
      },
    );
  }
  return nodes;
}

// A pin drill crosses both arms of a fork with a semicircular slot end.
export function clevis() {
  const pitch = 82;
  const a = (pitch * Math.PI) / 180;
  const segments = [
    [60, 0], [44, 90], [20, 180], [24, -90], [20, 180, -180], [24, 90], [20, 180],
  ].map(([length, angle, sweep = 0]) => ({ length, angle, sweep }));
  return [
    { id: 1, name: 'Fork outline', feature: { kind: 'path', x: -30, y: -22, segments, closing: 0 } },
    { id: 2, name: 'Fork stock', feature: { kind: 'extrude', profile: 1, height: 24 }, pose: { z: -12 } },
    { id: 3, name: 'Pin radius', feature: { kind: 'circle', x: 0, y: 0, radius: 4 } },
    {
      id: 4,
      name: 'Pin drill',
      feature: { kind: 'extrude', profile: 3, height: 100 },
      pose: { pitch, x: -50 * Math.sin(a), y: 10, z: -50 * Math.cos(a) },
    },
    {
      id: 5,
      name: 'Pin holes',
      feature: { kind: 'boolean', mode: 'cut', left: 2, right: 4, exact: true, preview_steps: 24 },
    },
  ];
}

// Two rational surfaces with independent degrees and control weights.
export function splinePair() {
  const roof = (id, name, degree, rim, height, weight, tilt) => {
    const axis = { degree, knots: [...Array(degree + 1).fill(0), ...Array(degree + 1).fill(1)] };
    const points = Array.from({ length: degree + 1 }, (_, i) => i);
    const net = points.map((i) =>
      points.map((j) => {
        const edge = i === 0 || j === 0 || i === degree || j === degree;
        return [
          40 * (i / degree - 0.5),
          40 * (j / degree - 0.5),
          edge ? rim : height + tilt * i - 0.5 * tilt * j,
          edge ? 1 : weight,
        ];
      }),
    );
    return { id, name, feature: { kind: 'nurbs', patch: { u: axis, v: axis, net, steps: 16 } } };
  };
  return [
    roof(1, 'Quadratic crown', 2, 5, 22, 1.31, 0),
    roof(2, 'Cubic recess', 3, 10, 4, 0.88, 1.7),
    {
      id: 3,
      name: 'Shared spline trim',
      feature: { kind: 'boolean', left: 1, right: 2, mode: 'union', exact: false, preview_steps: 48 },
    },
  ];
}
