// Run a disposable, zero-gravity servo sweep. Only controls are written.
// The Rust graph is evaluated in preview mode at measured joint positions.
import loadMujoco from '../../browser/node_modules/@mujoco/mujoco/mujoco.js';

let runtime;

export async function testTravel(bytes, spec, preview) {
  runtime ??= loadMujoco({ wasmBinary: bytes, locateFile: path => path });
  const mj = await runtime;
  const path = '/workbench-joints.xml';
  mj.FS.writeFile(path, spec.xml);
  let model, data;
  try {
    model = mj.MjModel.from_xml_path(path);
    data = new mj.MjData(model);
    const result = { engine: mj.mj_versionString(), steps: 0, samples: [], mm: 0, rotation: 0 };
    const joints = spec.joints.map(j => ({
      ...j,
      address: model.jnt_qposadr[mj.mj_name2id(model, 3, 'joint_' + j.body)],
    }));
    const bodies = Object.keys(spec.frames).map(id => [id, mj.mj_name2id(model, 1, 'part_' + id)]);
    const pins = spec.closure?.map(name => mj.mj_name2id(model, 6, name));
    if (pins) {
      if (pins.some(id => id < 0) || model.neq !== 1 || model.nu !== 1)
        throw Error('Missing four-bar closure or drive');
      result.closure_mm = 0;
    }
    const checkClosure = () => {
      if (!pins) return;
      const x = data.site_xpos;
      const gap = Math.hypot(...[0, 1, 2].map(i => x[3 * pins[0] + i] - x[3 * pins[1] + i])) * 1000;
      if (!(gap <= 0.001)) throw Error('Pin gap exceeded tolerance at step ' + result.steps);
      result.closure_mm = Math.max(result.closure_mm, gap);
    };
    const sample = (step, end) => {
      mj.mj_forward(model, data);
      checkClosure();
      if (data.ncon) throw Error('Contact at step ' + result.steps);
      const values = joints.map(({address, range, scale}) => {
        const q = data.qpos[address];
        if (step === 1200 && Math.abs(q - range[end]) / scale > 1e-5)
          throw Error('Drive did not reach its stop');
        // Suppress only the roundoff allowed by the per-step travel check.
        return Math.max(range[0] / scale, Math.min(range[1] / scale, q / scale));
      });
      const scene = preview(values);
      if (scene.clashes.length) throw Error('CAD interference at step ' + result.steps);
      for (const [id, index] of bodies) {
        const {p, r} = scene.solver.frames[id];
        const delta = p.map((x, i) => x - data.xpos[3 * index + i] * 1000);
        result.mm = Math.max(result.mm, Math.hypot(...delta));
        for (let i = 0; i < 3; i++) {
          for (let j = 0; j < 3; j++) {
            const error = Math.abs(r[i][j] - data.xmat[9 * index + 3 * j + i]);
            result.rotation = Math.max(result.rotation, error);
          }
        }
      }
      if (!(result.mm <= 1e-4 && result.rotation <= 1e-6))
        throw Error('MuJoCo and CAD poses differ at step ' + result.steps);
      result.samples.push({ step: result.steps, values });
    };
    sample(0, 0);
    for (const end of [0, 1]) {
      joints.forEach((joint, i) => { data.ctrl[i] = joint.range[end]; });
      for (let step = 1; step <= 1200; step++) {
        mj.mj_step(model, data);
        result.steps++;
        if (pins) mj.mj_forward(model, data);
        checkClosure();
        if (data.ncon) throw Error('Contact at step ' + result.steps);
        for (const {address, range: [lo, hi], scale} of joints) {
          const q = data.qpos[address];
          if (!(q >= lo - scale * 1e-6 && q <= hi + scale * 1e-6))
            throw Error('Travel limit exceeded at step ' + result.steps);
        }
        if ([10, 50, 100, 200, 1200].includes(step)) sample(step, end);
      }
    }
    return result;
  } finally {
    data?.delete();
    model?.delete();
    mj.FS.unlink(path);
  }
}
