"""Rendering-only pose projection shared by MuJoCo and OpenIndustries playback."""

from typing import Any

import mujoco
import numpy as np


def apply_pose(
    model: mujoco.MjModel,
    data: mujoco.MjData,
    config: dict[str, Any],
    request: dict[str, Any],
    observation: dict[str, Any],
) -> None:
    """Set recorded joints and free poses on a display model without stepping physics."""
    rotation = np.asarray(request["frame"]["rotation"])
    translation = np.asarray(request["frame"]["translation_m"])
    for axis, state in observation["axes"].items():
        joint = model.joint(config["bindings"][axis]["joint"]).id
        data.qpos[model.jnt_qposadr[joint]] = state["position"] * (
            np.pi / 180 if state["unit"] == "degree" else 0.001
        )
    for instance, body in request["scope"]["bodies"].items():
        body_id = model.body(body).id
        if model.body_jntnum[body_id] != 1:
            continue
        joint = model.body_jntadr[body_id]
        if model.jnt_type[joint] != 0:
            continue
        state = observation["objects"][instance]
        q = model.jnt_qposadr[joint]
        data.qpos[q : q + 3] = rotation.T @ (np.asarray(state["body_origin_scene_m"]) - translation)
        x, y, z, w = state["rotation_scene_xyzw"]
        matrix = np.empty(9)
        mujoco.mju_quat2Mat(matrix, np.array([w, x, y, z]))
        quat = np.empty(4)
        mujoco.mju_mat2Quat(quat, (rotation.T @ matrix.reshape(3, 3)).reshape(9))
        data.qpos[q + 3 : q + 7] = quat
    mujoco.mj_forward(model, data)
