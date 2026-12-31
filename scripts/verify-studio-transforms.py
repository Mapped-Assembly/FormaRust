"""Check Studio's WebGL uploads and silhouettes against MuJoCo 4.1 forward kinematics."""
import argparse
import base64
from itertools import product
from pathlib import Path

import mujoco as mj
import numpy as np
from playwright.sync_api import Page, sync_playwright

ROOT = Path(__file__).resolve().parents[1]
SIGNS = np.array(list(product((-1, 1), repeat=3)))
ATOL = 1e-4  # renderer units, including Float32 instance quantization


def fixture(body: str, assets: str = "") -> tuple[dict, list[np.ndarray]]:
    """Supply flat ABI arrays to physicsScene, keeping world geom poses private."""
    xml = f"""<mujoco>{assets}<worldbody>
        <geom type="plane" size="10 10 .01" pos="0 0 -.025"/>
        {body}</worldbody></mujoco>"""
    model = mj.MjModel.from_xml_string(xml)
    data = mj.MjData(model)
    mj.mj_forward(model, data)
    fields = """body_parentid geom_group geom_type geom_dataid geom_bodyid geom_pos
        geom_quat geom_size geom_matid geom_rgba mesh_vert mesh_vertadr mesh_vertnum
        mesh_face mesh_faceadr mesh_facenum"""
    abi = {k: getattr(model, k).flatten().tolist() for k in fields.split()}
    abi.update(nbody=model.nbody, ngeom=model.ngeom)
    pose = dict(time=data.time, xpos=data.xpos.flatten().tolist(), xmat=data.xmat.flatten().tolist())
    points = []
    for i in range(1, model.ngeom):
        if model.geom_type[i] == mj.mjtGeom.mjGEOM_BOX:
            local = SIGNS * model.geom_size[i]
        elif model.geom_type[i] == mj.mjtGeom.mjGEOM_CYLINDER:
            r, h, _ = model.geom_size[i]
            ring = [(r*np.cos(a), r*np.sin(a)) for a in np.arange(48)*np.pi/24]
            local = np.array([(x, y, z) for x, y in [*ring, (0, 0)] for z in (-h, h)])
        else:
            mesh = model.geom_dataid[i]
            start = model.mesh_vertadr[mesh]
            local = model.mesh_vert[start:start + model.mesh_vertnum[mesh]]
        points.append(1000 * (data.geom_xpos[i] + local @ data.geom_xmat[i].reshape(3, 3).T))
    return dict(model=abi, pose=pose), points


def setup(page: Page) -> None:
    """Exercise the real adapter and viewer without booting the Rust runtime."""
    page.set_content('<canvas width="800" height="600"></canvas>')
    adapter = (ROOT / "bindings/browser/index.js").read_text()
    viewer = (ROOT / "bindings/studio/viewer.js").read_text()
    software = (ROOT / "bindings/studio/workbench/software.js").read_bytes()
    viewer = viewer.replace("./workbench/software.js", "data:text/javascript;base64," + base64.b64encode(software).decode())
    page.evaluate("""async ([adapter, viewer]) => {
      const load = source => import(URL.createObjectURL(new Blob([source], {type:'text/javascript'})));
      const {physicsScene} = await load(adapter);
      const {makeViewer} = await load(viewer);
      const canvas = document.querySelector('canvas');
      const display = makeViewer(canvas, null), gl = canvas.getContext('webgl2');
      let instances, matrix, vertices;
      function observe(method, capture) {
        const original = gl[method].bind(gl);
        gl[method] = (...args) => { capture(...args); return original(...args); };
      }
      observe('bufferSubData', (_, offset, data) => instances = Array.from(data));
      observe('bufferData', (_, data) => { if (data instanceof Float32Array) vertices = data; });
      observe('uniformMatrix4fv', (location, transpose, data) => {
        if (!gl.getParameter(gl.FRAMEBUFFER_BINDING) &&
            location === viewLocation) matrix = Array.from(data);
      });
      let viewLocation;
      const lookup = gl.getUniformLocation.bind(gl);
      gl.getUniformLocation = (program, name) => {
        const location = lookup(program, name);
        if (name === 'view') viewLocation = location;
        return location;
      };
      window.render = ({model, pose}) => {
        const scene = physicsScene(model, pose, [], [], 'test', true);
        const home = scene.frame(), before = JSON.stringify([scene.model, home]);
        display.build(scene.model, home);
        const results = ['top','iso'].map(view => {
          display.view(view);
          display.draw(800, 600);
          display.check();
          const scan = new Uint8Array(800 * 4);
          gl.readPixels(0, 300, 800, 1, gl.RGBA, gl.UNSIGNED_BYTE, scan);
          const width = scan.filter((v, i) => i % 4 === 0 && v > 80).length;
          return {instances, matrix, width, vertices:Array.from(vertices), png:canvas.toDataURL().split(',')[1]};
        });
        if (before !== JSON.stringify([scene.model, home])) throw Error('Scene mutated');
        return results;
      };
    }""", ["\n".join(line for line in adapter.splitlines() if not line.startswith("import ")), viewer])


def verify(page: Page, output: Path, name: str, body: str, assets: str = "") -> list[str]:
    """Reconstruct uploaded corners in shader order and verify camera containment."""
    payload, points = fixture(body, assets)
    world = np.vstack(points)
    radius = max(1, np.linalg.norm(world[:, :2], axis=1).max())
    scale = 960 / max(2 * radius, np.ptp(world[:, 2]))
    images = []
    for view, result in zip(("top", "iso"), page.evaluate("render", payload), strict=True):
        rows = np.reshape(result["instances"], (-1, 19))
        assert len(rows) == len(points) + 1
        camera = np.reshape(result["matrix"], (4, 4)).T
        actual = []
        for i, (row, reference) in enumerate(zip(rows[1:], points, strict=True)):
            local = SIGNS
            if name == "cylinder":
                local = np.reshape(result["vertices"], (-1, 6))[36:, :3]
                assert len(local) == 48 * 4 * 3
            if assets and i == len(points) - 1:
                # The tetrahedron has four faces after the shared box primitive.
                local = np.reshape(result["vertices"], (-1, 6))[-12:, :3]
            rendered = row[:3] + (local * row[3:6]) @ row[10:].reshape(3, 3)
            actual.append(rendered)
            expected = reference * scale
            if local is SIGNS:
                np.testing.assert_allclose(rendered, expected, atol=ATOL, rtol=0, err_msg=name)
            else:
                distances = np.linalg.norm(rendered[:, None] - expected, axis=2)
                assert max(distances.min(0).max(), distances.min(1).max()) < ATOL
            clip = rendered @ camera[:, :3].T + camera[:, 3]
            assert np.abs(clip[:, :3]).max() <= 1, (name, view)
        if name in ("body", "geom") and view == "top":
            expected_width = 400 * np.ptp(clip[:, 0])
            assert abs(result["width"] - expected_width) <= 2, result["width"]
            print(name, "top width", result["width"])
        if name.startswith("touch") or name == "overlap":
            gap = actual[1][:, 0].min() - actual[0][:, 0].max()
            print(name, view, "signed gap", gap)
            expected_gap = -10 * scale if name == "overlap" else 0
            assert abs(gap - expected_gap) < ATOL, gap
        assert abs(rows[0, 2] + rows[0, 5] + 25 * scale) < ATOL
        images.append(result["png"])
        (output / f"{name}-{view}.png").write_bytes(base64.b64decode(images[-1]))
    print(name, "passed")
    return images


def main() -> None:
    """Run the scale, equivalent rotation and compound placement controls."""
    parser = argparse.ArgumentParser()
    parser.add_argument("--browser")
    parser.add_argument("--output", type=Path, default=ROOT / "target/studio-transforms")
    args = parser.parse_args()
    args.output.mkdir(parents=True, exist_ok=True)
    with sync_playwright() as playwright:
        browser = playwright.chromium.launch(executable_path=args.browser, args=["--enable-unsafe-swiftshader"])
        page = browser.new_page(device_scale_factor=1)
        setup(page)
        for side in (10, 100, 1000):
            h = side / 2000
            pair = "".join(f'<geom type="box" pos="{x} 0 {h}" size="{h} {h} {h}"/>' for x in (-h, h))
            verify(page, args.output, f"touch-{side}", pair)
        verify(page, args.output, "overlap", """
            <geom type="box" pos="-.045 0 .05" size=".05 .05 .05"/>
            <geom type="box" pos=".045 0 .05" size=".05 .05 .05"/>""")
        verify(page, args.output, "tall", '<geom type="box" pos="0 0 .2" size=".05 .2 .2" euler="0 0 27"/>')
        block = '<body {}><geom type="box" size=".2 .05 .05" pos="0 0 .05" {}/></body>'
        turn = 'euler="0 0 90"'
        body = verify(page, args.output, "body", block.format(turn, ""))
        geom = verify(page, args.output, "geom", block.format("", turn))
        assert body == geom, "Body and geom rotations must give identical top and iso images"
        verify(page, args.output, "cylinder", """
            <body pos=".04 -.03 .28" euler="17 32 -41">
              <geom type="cylinder" size=".034 .016" pos=".03 .04 .01" euler="53 -11 19"/>
            </body>""")
        verify(page, args.output, "mixed", """
            <body pos=".04 -.03 .28" euler="17 32 -41">
              <geom type="box" size=".04 .17 .08" pos=".03 .04 .01" euler="53 -11 19"/>
              <geom type="mesh" mesh="tet" pos=".16 .02 .03" euler="-25 12 63"/>
            </body>""", '<asset><mesh name="tet" vertex="0 0 0 .1 0 0 0 .1 0 0 0 .1"/></asset>')
        browser.close()


if __name__ == "__main__":
    main()
