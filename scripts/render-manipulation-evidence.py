"""Render actual recorded states in a separate model; never step or modify the live simulator.

Only recorded scalar joints and measured free-body poses are replayed. There is
no interpolation, trajectory synthesis, physics stepping or success evaluation.
"""
import argparse
import json
import os
from pathlib import Path
os.environ.setdefault("MUJOCO_GL", "egl")
import mujoco
import numpy as np
from PIL import Image, ImageDraw

parser = argparse.ArgumentParser()
parser.add_argument("fixture", type=Path)
parser.add_argument("evidence", type=Path)
parser.add_argument("output", type=Path)
args = parser.parse_args()
result = json.loads(args.evidence.read_text())
config = json.loads((args.fixture/"configuration.json").read_text())
request = json.loads((args.fixture/"observation.json").read_text())
observations = []
if result.get("initial"):
    observations.append(result["initial"])
for item in result["trace"]:
    value = item.get("reply", {}).get("result", {})
    observations.extend(value.get("recorded_observations", []))
    if value.get("observation"):
        observations.append(value["observation"])
observations = sorted({o["time_s"]: o for o in observations}.values(), key=lambda o:o["time_s"])
model = mujoco.MjModel.from_xml_path(str(args.fixture/"model.xml"))
model.vis.headlight.ambient[:] = [.4, .4, .4]
model.vis.headlight.diffuse[:] = [.8, .8, .8]
data = mujoco.MjData(model)
rotation = np.asarray(request["frame"]["rotation"])
translation = np.asarray(request["frame"]["translation_m"])
camera = mujoco.MjvCamera()
camera.lookat[:] = [.17, -.015, .08]
camera.distance = .65
camera.azimuth = 135
camera.elevation = -25
frames = []
last = -1.0
with mujoco.Renderer(model, height=240, width=320) as renderer:
    for observation in observations:
        if observation["time_s"] - last < .099:
            continue
        last = observation["time_s"]
        for axis, state in observation["axes"].items():
            joint = model.joint(config["bindings"][axis]["joint"]).id
            data.qpos[model.jnt_qposadr[joint]] = state["position"] * (np.pi/180 if state["unit"]=="degree" else .001)
        for instance, body in request["scope"]["bodies"].items():
            body_id=model.body(body).id
            if model.body_jntnum[body_id] != 1:
                continue
            joint=model.body_jntadr[body_id]
            if model.jnt_type[joint] != 0:
                continue
            state=observation["objects"][instance]
            q=model.jnt_qposadr[joint]
            data.qpos[q:q+3]=rotation.T@(np.asarray(state["body_origin_scene_m"])-translation)
            x,y,z,w=state["rotation_scene_xyzw"]
            matrix=np.empty(9)
            mujoco.mju_quat2Mat(matrix,np.array([w,x,y,z]))
            quat=np.empty(4)
            mujoco.mju_mat2Quat(quat,(rotation.T@matrix.reshape(3,3)).reshape(9))
            data.qpos[q+3:q+7]=quat
        mujoco.mj_forward(model,data)
        renderer.update_scene(data,camera=camera)
        image=Image.fromarray(renderer.render())
        ImageDraw.Draw(image).text((6,6),f"Recorded MuJoCo  t={last:.2f}s",fill="white")
        frames.append(image.convert("P",palette=Image.Palette.ADAPTIVE,colors=128))
if not frames:
    raise SystemExit("No recorded states")
args.output.parent.mkdir(parents=True,exist_ok=True)
frames[0].save(args.output,save_all=True,append_images=frames[1:],duration=100,loop=0,optimize=False)
print(json.dumps({"output":str(args.output),"frames":len(frames),"source":"recorded MuJoCo states","interpolated":False}))
