"""Create an offline OpenIndustries player and synchronized GIF for one recorded P5 trial."""

from __future__ import annotations

import argparse
import base64
import io
import json
import os
from pathlib import Path
import subprocess

import mujoco
import numpy as np

from embodied_playback import Json, report, trial
from recorded_pose import apply_pose

VIEW = Path(__file__).with_name("playback")
OI_PIN = "913e87c1904422943eefc66c38aff8325384f48b"


def packed(array: np.ndarray, dtype: str) -> str:
    """Encode geometry once, independent of sample count."""
    return base64.b64encode(array.astype(dtype).tobytes()).decode("ascii")


def geometry(model: mujoco.MjModel, request: Json) -> tuple[Json, list[int]]:
    """Extract scoped SO-101 visual geometry in native local coordinates."""
    meshes: Json = {}
    shapes = []
    indices = []
    for i in range(model.ngeom):
        geom = model.geom(i)
        if geom.name not in request["scope"]["geoms"] or model.geom_group[i] > 2:
            continue
        material = model.geom_matid[i]
        rgba = model.mat_rgba[material] if material >= 0 else model.geom_rgba[i]
        if rgba[3] <= 0 or model.geom_type[i] == mujoco.mjtGeom.mjGEOM_PLANE:
            continue
        shape = dict(id=geom.name, color=rgba[:3].tolist(), size=model.geom_size[i].tolist())
        if model.geom_type[i] == mujoco.mjtGeom.mjGEOM_MESH:
            key = int(model.geom_dataid[i])
            if key not in meshes:
                v, f = model.mesh_vertadr[key], model.mesh_faceadr[key]
                meshes[key] = dict(
                    vertices=packed(model.mesh_vert[v : v + model.mesh_vertnum[key]], "<f4"),
                    indices=packed(model.mesh_face[f : f + model.mesh_facenum[key]], "<u4"),
                )
            shape["mesh"] = key
        elif model.geom_type[i] == mujoco.mjtGeom.mjGEOM_CYLINDER:
            shape["cylinder"] = True
        elif model.geom_type[i] != mujoco.mjtGeom.mjGEOM_BOX:
            raise ValueError(f"Unsupported visual shape {geom.name}")
        shapes.append(shape)
        indices.append(i)
    if not indices:
        raise ValueError("No scoped shapes")
    return dict(meshes=meshes, shapes=shapes), indices


def project(fixture: Path, samples: list[Json], target: str) -> Json:
    """Use recorded joints and object poses for every sample, without integration."""
    config = report.load(fixture / "configuration.json")
    request = report.load(fixture / "observation.json")
    model = mujoco.MjModel.from_xml_path(str(fixture / "model.xml"))
    data = mujoco.MjData(model)
    world, indices = geometry(model, request)
    rotation = np.asarray(request["frame"]["rotation"])
    translation = np.asarray(request["frame"]["translation_m"])
    frames = []
    initial = samples[0]["objects"][target]["body_origin_scene_m"][1]
    for obs in samples:
        apply_pose(model, data, config, request, obs)
        xyz = data.geom_xpos[indices] @ rotation.T + translation
        basis = rotation @ data.geom_xmat[indices].reshape(-1, 3, 3)
        transforms = np.concatenate((basis, xyz[:, :, None]), axis=2)
        lift = obs["objects"][target]["body_origin_scene_m"][1] - initial
        frames.append(
            dict(
                time=obs["time_s"],
                revision=obs["identity"]["runtime_revision"],
                matrices=packed(transforms, "<f4"),
                lift_mm=lift * 1000,
                forces=(obs.get("gripper_contact_force_n") or {}).get(target),
            )
        )
    return dict(**world, frames=frames)


def bundle(oi: Path, info: Json, scene: Json, output: Path) -> None:
    """Embed only trusted viewer code and escaped JSON in a self-contained local page."""
    version = subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=oi, text=True).strip()
    if version != OI_PIN:
        raise ValueError(f"Use OpenIndustries at {OI_PIN}")
    js = subprocess.run(
        [
            str(oi / "node_modules/.bin/esbuild"),
            "--bundle",
            "--minify",
            "--legal-comments=inline",
            "--loader=js",
        ],
        cwd=oi,
        input=(VIEW / "viewer.js").read_text(),
        text=True,
        capture_output=True,
        check=True,
    )
    payload = json.dumps(dict(info=info, **scene), separators=(",", ":"), allow_nan=False)
    html = (
        (VIEW / "index.html")
        .read_text()
        .replace("/*VIEWER*/", js.stdout.replace("</script", "<\\/script"))
    )
    output.write_text(html.replace("/*DATA*/", payload.replace("<", "\\u003c")), encoding="utf-8")


def gif_indices(frames: list[Json], timeline: list[Json]) -> list[int]:
    """Downsample at measured timestamps, preserving both ends of every action."""
    edges = {e[key] for e in timeline for key in ("start", "end")}
    keep = [0]
    for i, frame in enumerate(frames[1:], 1):
        if frame["time"] in edges or frame["time"] - frames[keep[-1]]["time"] >= 0.099:
            keep.append(i)
    if keep[-1] != len(frames) - 1:
        keep.append(len(frames) - 1)
    return keep


def capture(output: Path, info: Json, frames: list[Json]) -> None:
    """Capture the same OI viewport and event cursor used by the interactive player."""
    from PIL import Image
    from playwright.sync_api import sync_playwright

    keep = gif_indices(frames, info["timeline"])
    images = []
    with sync_playwright() as api:
        browser = api.chromium.launch(
            executable_path=os.getenv("CHROMIUM_PATH"), args=["--enable-unsafe-swiftshader"]
        )
        page = browser.new_page(viewport={"width": 960, "height": 580}, offline=True)
        errors: list[str] = []
        page.on("pageerror", lambda error: errors.append(str(error)))
        page.goto((output / "index.html").as_uri())
        if errors:
            raise RuntimeError(errors)
        page.wait_for_function("window.showSample !== undefined", timeout=15000)
        page.locator("#history button").last.click()
        assert page.locator("#revision").inner_text() == str(frames[-1]["revision"])
        for i in keep:
            page.evaluate("i => window.showSample(i)", i)
            assert page.locator("#revision").inner_text() == str(frames[i]["revision"])
            image = Image.open(io.BytesIO(page.screenshot())).convert("RGB")
            images.append(image.convert("P", palette=Image.Palette.ADAPTIVE, colors=192))
        browser.close()
        if errors:
            raise RuntimeError(errors)
    ticks = [round(frames[i]["time"] * 100) for i in keep]
    durations = [max(10, (b - a) * 10) for a, b in zip(ticks, ticks[1:])] + [1000]
    images[0].save(
        output / "execution.gif",
        save_all=True,
        append_images=images[1:],
        duration=durations,
        loop=0,
        optimize=False,
    )
    with Image.open(output / "execution.gif") as image:
        assert image.n_frames == len(keep)
    (output / "gif-frames.json").write_text(
        json.dumps(
            [
                dict(
                    sample=i,
                    time_s=frames[i]["time"],
                    revision=frames[i]["revision"],
                    duration_ms=duration,
                )
                for i, duration in zip(keep, durations)
            ],
            indent=2,
        )
        + "\n"
    )


def main() -> None:
    """Publish evidence without a provider, credentials or changes to original trials."""
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("trial", "fixture", "oi", "output"):
        parser.add_argument(name, type=Path)
    parser.add_argument("--gif", action="store_true")
    args = parser.parse_args()
    info, samples = trial(args.trial, args.fixture)
    info.update(oi_revision=OI_PIN, render_mujoco=mujoco.__version__)
    scene = project(args.fixture, samples, report.load(args.trial / "goal.json")["object_id"])
    output = args.output.resolve()
    output.mkdir(parents=True, exist_ok=False)
    bundle(args.oi.resolve(), info, scene, output / "index.html")
    (output / "summary.json").write_text(json.dumps(info, indent=2, allow_nan=False) + "\n")
    (output / "NOTICE.txt").write_text(
        f"OpenIndustries {OI_PIN} (Mapped-Assembly)\n"
        "SO-101 visual geometry converted to triangle buffers from the recorded fixture.\n"
        + (args.fixture / "LICENSE").read_text()
        + "\nThree.js\n"
        + (args.oi / "node_modules/three/LICENSE").read_text(),
        encoding="utf-8",
    )
    if args.gif:
        capture(output, info, scene["frames"])
    print(
        json.dumps(
            dict(samples=len(samples), calls=len(info["timeline"]), passed=info["strict_success"])
        )
    )


if __name__ == "__main__":
    main()
