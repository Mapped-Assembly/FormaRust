// Test-only viewers. Both consume detached copies of measured scene snapshots.
// The fixtures use root poses, millimetre vertices and single-axis Z rotations.
async ({files, guard, view}) => {
  if (navigator.onLine) throw Error("Guarded replay requires a disconnected browser");
  const {openGuardedRuntime} = await import("/index.js");
  const bytes = new Map(Object.entries(files).map(([key, text]) => [key, new TextEncoder().encode(text)]));
  const run = await openGuardedRuntime(bytes, guard, {module_or_path: window.core}, {wasmBinary: window.engine});
  const svg = "http://www.w3.org/2000/svg";
  const canvas = document.createElement("canvas");
  const vector = document.createElementNS(svg, "svg");
  canvas.width = 320;
  canvas.height = 240;
  vector.setAttribute("viewBox", "0 0 320 240");
  document.body.append(view === "svg" ? vector : canvas);
  const ctx = canvas.getContext("2d");
  const stats = {renderer: view, frames: 0, triangles: 0, masked: 0};
  function draw(snapshot) {
    const {scene, accepted_tick: tick} = snapshot;
    // Vary camera, tessellation displayed, frame cadence and masking together.
    const coarse = view === "svg";
    const yaw = (coarse ? 1.1 : -0.5) + tick / 80;
    const project = (pose, [x,y,z]) => {
      const angle = pose.rotation_xyz_deg[2] * Math.PI / 180;
      const [tx,ty,tz] = pose.translation_m.map(v => v * 1000);
      const a = x * Math.cos(angle) - y * Math.sin(angle) + tx;
      const b = y * Math.cos(angle) + x * Math.sin(angle) + ty;
      return [160 + 0.2 * (a * Math.cos(yaw) - (z+tz) * Math.sin(yaw)), 120 - 0.2 * (b - centre)];
    };
    const centre = scene.non_penetration.surfaces[0].features[0].triangles[0][0][1];
    vector.replaceChildren();
    ctx.clearRect(0,0,320,240);
    for (const surface of scene.non_penetration.surfaces) {
      const item = scene.instances.find(i => i.id === surface.instance_id);
      if (!item.visible) { stats.masked++; continue; }
      const faces = surface.features.flatMap(f => f.triangles);
      for (let i = 0; i < faces.length; i += coarse ? 3 : 1) {
        const points = faces[i].map(p => project(item.transform,p));
        if (coarse) {
          const polygon = document.createElementNS(svg, "polygon");
          polygon.setAttribute("points", points.join(" "));
          vector.appendChild(polygon);
        } else {
          ctx.beginPath();
          ctx.moveTo(...points[0]);
          ctx.lineTo(...points[1]);
          ctx.lineTo(...points[2]);
          ctx.closePath();
          ctx.stroke();
        }
        stats.triangles++;
      }
    }
    stats.frames++;
  }
  window.guarded = async ({op, request, checkpoint}) => {
    switch (op) {
      case "snapshot": return run.snapshot();
      case "checkpoint": return {checkpoint: run.checkpoint()};
      case "restore": run.restore(checkpoint); return {restored: true};
      case "move_obstacle": return run.moveObstacle(request);
      case "close": run.dispose(); return stats;
      case "tick": {
        const result = run.tick();
        if (view !== "none" && result.resulting_tick % (view === "svg" ? 9 : 4) === 0)
          draw(run.snapshot());
        return result;
      }
      default: throw Error("Unexpected guarded command");
    }
  };
}
