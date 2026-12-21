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
from recorded_pose import apply_pose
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
        apply_pose(model, data, config, request, observation)
        renderer.update_scene(data,camera=camera)
        image=Image.fromarray(renderer.render())
        ImageDraw.Draw(image).text((6,6),f"Recorded MuJoCo  t={last:.2f}s",fill="white")
        frames.append(image.convert("P",palette=Image.Palette.ADAPTIVE,colors=128))
if not frames:
    raise SystemExit("No recorded states")
args.output.parent.mkdir(parents=True,exist_ok=True)
frames[0].save(args.output,save_all=True,append_images=frames[1:],duration=100,loop=0,optimize=False)
print(json.dumps({"output":str(args.output),"frames":len(frames),"source":"recorded MuJoCo states","interpolated":False}))
