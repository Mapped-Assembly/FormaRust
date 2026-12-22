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
