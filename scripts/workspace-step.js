// One classic worker per import. Use the same placed Workbench faces as Studio.
self.onmessage = async ({ data }) => {
  let doc;
  try {
    self.postMessage({ status: 'Reading STEP with FormaRust…' });
    const { default: init, CadDocument } = await import('./step-kernel.js');
    await init({ module_or_path: new URL('./STEP_KERNEL_PATH', self.location.href) });
    doc = new CadDocument();
    const design = JSON.parse(doc.read_step(new TextDecoder().decode(data.bytes)));
    const { nodes, scene } = JSON.parse(doc.edit(0, JSON.stringify({ op: 'load', nodes: design.nodes }), false));
    const meshes = scene.bodies.map(body => {
      const vertices = [], indices = [];
      for (const face of body.mesh) {
        const first = vertices.length / 3;
        for (const point of face) vertices.push(...point);
        for (let i = 2; i < face.length; i++) indices.push(first, first + i - 1, first + i);
      }
      if (!indices.length) throw Error('STEP body has no renderable faces');
      return { name: nodes.find(n => n.id === body.id)?.name,
        attributes: { position: { array: vertices } }, index: { array: indices } };
    });
    if (!meshes.length) throw Error('Expected STEP solid geometry');
    const root = { name: 'STEP', meshes: [], children: meshes.map((m, i) =>
      ({ name: m.name || 'Part ' + (i + 1), meshes: [i], children: [] })) };
    self.postMessage({ result: { success: true, root, meshes } });
  } catch (error) {
    self.postMessage({ error: error.message || 'Unsupported STEP input' });
  } finally {
    doc?.free();
  }
};
