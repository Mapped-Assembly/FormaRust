"""Drive solved CAD joints in native MuJoCo and replay measured states in Rust."""
from __future__ import annotations

import argparse
import copy
import json
import math
from pathlib import Path
import subprocess
from typing import Any

import mujoco as mj

ROOT = Path(__file__).resolve().parents[2]
Document = dict[str, Any]


def solve(documents: list[Document]) -> list[Document]:
    """Build exact CAD frames and MJCF for each requested pose."""
    result = subprocess.run(
        ["cargo", "run", "--quiet", "--locked", "-p", "forma-core", "--example", "joint_motion"],
        cwd=ROOT, input="".join(json.dumps(d) + "\n" for d in documents),
        text=True, check=True, stdout=subprocess.PIPE, timeout=600,
    )
    return [json.loads(line) for line in result.stdout.splitlines()]


def verify_joint_motion(out: Path, browser: Path | None = None) -> None:
    """Require real travel, bounded coordinates, frame parity and contact detection."""
    if not __debug__:
        raise ValueError("Enable Python assertions")
    out.mkdir(parents=True, exist_ok=True)
    doc = json.loads((ROOT / "fixtures/assembly180/fork.forma.json").read_text())
    blocked = copy.deepcopy(doc)
    blocked["nodes"][-1]["feature"]["constraints"][0]["limits"][0] = 1
    spec, obstruction = solve([doc, blocked])
    (out / "fork.xml").write_text(spec["xml"])
    model = mj.MjModel.from_xml_string(spec["xml"])
    data = mj.MjData(model)
    assert model.nq == model.nu == 3 and model.ngeom == 4
    assert all(model.jnt_limited) and all(model.actuator_ctrllimited)
    assert all(model.jnt_range[0] == [0.004, 0.012])
    assert all(model.jnt_range[1] == [math.radians(-60), math.radians(30)])
    assert all(model.jnt_range[2] == [math.radians(-30), math.radians(60)])
    requests, measurements = [], []
    for end in (0, 1):
        # Demand travel beyond the command range. No writes to qpos or qvel.
        data.ctrl[:] = model.actuator_ctrlrange[:, end] + (2 * end - 1) * 0.1
        start = data.qpos.copy()
        for step in range(1, 1201):
            mj.mj_step(model, data)
            assert not data.ncon
            for q, (lo, hi), kind in zip(data.qpos, model.jnt_range, model.jnt_type, strict=True):
                tol = 1e-9 if kind == mj.mjtJoint.mjJNT_SLIDE else math.radians(1e-6)
                assert lo - tol <= q <= hi + tol
            if step not in (10, 50, 100, 200, 1200):
                continue
            mj.mj_forward(model, data)
            assert not data.ncon
            pose = copy.deepcopy(doc)
            for joint in spec["joints"]:
                c = pose["nodes"][-1]["feature"]["constraints"][joint["index"]]
                q = float(data.joint(f"joint_{joint['body']}").qpos[0])
                lo, hi = c["limits"]
                if step == 1200:
                    assert abs(q / joint["scale"] - c["limits"][end]) <= 1e-5
                c["drive"] = min(hi, max(lo, q / joint["scale"]))
            if step == 50:
                fraction = (data.qpos - start) / (model.jnt_range[:, end] - start)
                assert all(0.05 < x < 0.95 for x in fraction), fraction
            requests.append(pose)
            measurements.append((data.time, data.qpos.copy(), data.xpos.copy(), data.xmat.copy()))
    samples = []
    for solved, (time, q, xyz, matrix) in zip(solve(requests), measurements, strict=True):
        assert all(math.isfinite(x) for x in (*xyz.flat, *matrix.flat))
        mm = rotation = 0.
        for name, frame in solved["frames"].items():
            i = model.body("part_" + name).id
            mm = max(mm, math.dist(frame["p"], xyz[i] * 1000))
            rotation = max(rotation, float(abs(matrix[i].reshape(3, 3).T - frame["r"]).max()))
        assert mm <= 1e-4 and rotation <= 1e-6, (mm, rotation)
        samples.append(dict(seconds=time, qpos=q.tolist(), mm=mm, rotation=rotation))
    # At 1 mm the two 2 mm thick boxes overlap. Parent filtering must be off.
    model = mj.MjModel.from_xml_string(obstruction["xml"])
    data = mj.MjData(model)
    data.ctrl[:] = model.actuator_ctrlrange[:, 0]
    for tick in range(1, 1201):
        mj.mj_step(model, data)
        if data.ncon:
            break
    assert data.ncon and 0.001 < data.qpos[0] <= 0.002
    result = dict(engine=mj.mj_versionString(), steps=2400, samples=samples, blocked_step=tick)
    if browser:
        # Studio reports actuator order (left, right, lift) in degrees and mm.
        travel = json.loads(browser.read_text())["motion180"]
        assert travel["engine"] == result["engine"]
        assert travel["obstruction"] == f"Contact at step {tick}"
        errors = []
        for native, wasm in zip(samples, travel["samples"][1:], strict=True):
            assert round(native["seconds"] / model.opt.timestep) == wasm["step"]
            left, right, lift = wasm["values"]
            si = [lift / 1000, math.radians(left), math.radians(right)]
            errors.append([abs(a-b) for a, b in zip(native["qpos"], si, strict=True)])
        assert all(max(row) < 1e-9 for row in errors)
        result["browser_max_error_si"] = list(map(max, zip(*errors, strict=True)))
    (out / "joint-motion.json").write_text(json.dumps(result, indent=2) + "\n")
    print("Joint motion", result)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    parser.add_argument("--browser", type=Path, help="Compare offline Studio results.json")
    args = parser.parse_args()
    verify_joint_motion(args.output, args.browser)
