"""Verify CAD solids, a torque response and a file-only native/WASM round trip."""
from __future__ import annotations

import argparse
import hashlib
import json
import math
import shutil
import signal
import subprocess
import tempfile
from pathlib import Path

import mujoco as mj
from playwright.sync_api import Playwright, sync_playwright

from build import save_paused
from verify_joint_motion import verify_joint_motion
from verify_roundtrip import BIN, ROOT, Json, browser, decode, native, stage_build


def guided(*args: str | Path, reject: str = "") -> Json:
    """Run an isolated CAD operation against the Rust CLI."""
    proc = subprocess.run([BIN, "guided", *args], capture_output=True, text=True, timeout=600)
    if reject:
        assert proc.returncode and reject in proc.stderr, proc.stderr
        return {}
    assert not proc.returncode, proc.stderr
    return json.loads(proc.stdout)


def check_step(path: Path, cad: Json) -> float:
    """Independently integrate the exported STEP bodies around the test spindle."""
    from OCP.BRepGProp import BRepGProp
    from OCP.GProp import GProp_GProps
    from OCP.gp import gp_Ax1, gp_Dir, gp_Pnt
    from OCP.IFSelect import IFSelect_RetDone
    from OCP.STEPControl import STEPControl_Reader
    from OCP.TopAbs import TopAbs_SOLID
    from OCP.TopExp import TopExp_Explorer

    reader = STEPControl_Reader()
    assert reader.ReadFile(str(path)) == IFSelect_RetDone and reader.TransferRoots() == 1
    solids = TopExp_Explorer(reader.OneShape(), TopAbs_SOLID)
    axis = gp_Ax1(gp_Pnt(*cad["pivot_mm"]), gp_Dir(0, 0, 1))
    inertia = 0.
    for p in cad["parts"]:
        props = GProp_GProps()
        assert solids.More()
        BRepGProp.VolumeProperties_s(solids.Current(), props)
        assert math.isclose(props.Mass(), p["volume_mm3"], rel_tol=1e-9)
        inertia += props.MomentOfInertia(axis) * p["density_kg_m3"] * 1e-15
        solids.Next()
    assert not solids.More() and math.isclose(inertia, cad["inertia_z_kg_m2"], rel_tol=1e-9)
    return inertia


def check_engine(machine: Path, cad: Json) -> float:
    """Compare the compiled MuJoCo mass matrix to the cut solids at zero yaw."""
    model = mj.MjModel.from_xml_path(str(machine / "model.xml"))
    data = mj.MjData(model)
    mj.mj_forward(model, data)
    assert model.nv == 1 and model.nbody == len(cad["parts"]) + 1
    assert model.ngeom == sum(p["cells"] for p in cad["parts"])
    for i, part in enumerate(cad["parts"], start=1):
        assert math.isclose(model.body_mass[i], part["mass_kg"], rel_tol=1e-10)
    for i, v in enumerate(cad["center_of_mass_mm"]):
        assert abs(data.subtree_com[1, i] * 1000 + cad["pivot_mm"][i] - v) < 1e-8
    assert math.isclose(data.M[0], cad["inertia_z_kg_m2"], rel_tol=1e-9)
    return float(data.M[0])


def probe(pw: Playwright, chromium: str | None, path: Path, machine: Path, out: Path) -> float:
    """Download the embedded STEP and measure the loaded and unloaded yaw difference."""
    with tempfile.TemporaryDirectory() as temp:
        copy = Path(temp) / path.name
        shutil.copyfile(path, copy)
        host = pw.chromium.launch(executable_path=chromium)
        try:
            page = host.new_page(offline=True, service_workers="block", viewport={"width": 900, "height": 1050})
            page.goto(copy.as_uri())
            page.wait_for_function("!!window.report")
            assert page.is_visible("#cadPanel") and page.locator("#parts div").count() == 4
            page.screenshot(path=str(out / "Rotary-inspection.png"), clip={"x": 25, "y": 0, "width": 850, "height": 919})
            with page.expect_download() as dl:
                page.click("#stepFile")
            assert dl.value.path().read_bytes() == (machine / "assembly.step").read_bytes()
            page.click("#step")
            unloaded = page.evaluate("report.feedback.positions.yaw")
            page.click("#reset")
            page.wait_for_function("!document.querySelector('#run').disabled && report.steps_since_restore===0")
            page.eval_on_selector("#force", "e=>{e.value='0.1';e.dispatchEvent(new Event('input'))}")
            page.click("#step")
            delta = page.evaluate("report.feedback.positions.yaw") - unloaded
            assert delta > 0.01
            page.click("#run")
            page.wait_for_function("report.status==='faulted'", timeout=20000)
            assert page.evaluate("report.receipts.map(r=>r.action_id)") == ["index_left"]
            return delta
        finally:
            host.close()


def verify(out: Path, source: Path, parts: Path, chromium: str | None, step: bool) -> None:
    """Compare the transported job to an uninterrupted run of this exact machine."""
    out.mkdir(parents=True, exist_ok=True)
    turn = json.loads(source.read_bytes())
    first, a, b = (out / f"Rotary-r{i}.html" for i in range(3))
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        stage_build(root)
        machine = root / "machine"
        cad = guided("physics", source, parts, machine)
        assert cad["source_sha256"] == turn["continuation"]["sha256"]
        assert (machine / "assembly.step").read_bytes() == (parts / "assembly.step").read_bytes()
        assert hashlib.sha256((parts / "assembly.step").read_bytes()).hexdigest() == cad["assembly_sha256"]
        assert [p["cells"] for p in cad["parts"]] == [1, 5, 4, 5]
        for part, design in zip(cad["parts"], cad["features_and_mates"], strict=True):
            assert math.isclose(design["volume_mm3"], part["volume_mm3"])
        inertia = check_engine(machine, cad)
        step_inertia = check_step(machine / "assembly.step", cad) if step else None
        damaged = shutil.copytree(parts, root / "damaged")
        panel = next(damaged.glob("003-*.step"))
        panel.write_bytes(b"invalid")
        guided("physics", source, damaged, root / "bad", reject="STEP mismatch")
        assert not (root / "bad").exists()
        ref = json.loads(subprocess.check_output([BIN, "execute", machine / "machine-package.json",
                                                  machine / "task.json"], timeout=30))
        assert ref["status"] == "completed"
        assert [r["action_id"] for r in ref["receipts"]] == ["index_left", "inspect", "index_right", "return"]
        other = ROOT / "evidence/guided-assembly/restored.json"
        try:
            with save_paused(root, machine, root / "wrong.html", 2, other):
                raise AssertionError("Attached a different design to the CAD machine")
        except ValueError as error:
            assert "Native save failed" in str(error)
        with save_paused(root, machine, first, 2, source) as owner:
            owner.kill()
            killed = owner.wait(timeout=5)
            assert killed == -signal.SIGKILL
        with sync_playwright() as pw:
            delta = probe(pw, chromium, first, machine, out)
    assert not machine.exists()
    with sync_playwright() as pw:
        version = browser(pw, chromium, first, a, steps=3)
        browser(pw, chromium, a, b, steps=20)
        browser(pw, chromium, b)
    jobs = [decode(p) for p in (first, a, b)]
    assert all(j["guided"] == turn for j in jobs)
    ticks = [j["simulation"]["tick"] for j in jobs]
    assert ticks == [ticks[0], ticks[0] + 30, ticks[0] + 230]
    assert jobs[1]["simulation"]["action_id"] == "inspect"
    assert jobs[2]["simulation"]["action_id"] == "index_right"
    with tempfile.TemporaryDirectory() as tmp:
        dest = Path(tmp) / "returned.json"
        # The native receiver needs only the final HTML.
        opened = native("import", b, dest)
        assert opened["job"] == jobs[2] and opened["restored_tick"] == ticks[-1]
        assert native("run", dest, "1", "missing")["calls"] == []
        result = native("simulate", dest)
        assert result["restored_tick"] == ticks[-1] and result["job"]["guided"] == turn
        assert native("show", dest)["job"] == result["job"]
        assert result["report"]["status"] == "completed"
        assert result["report"]["receipts"] == ref["receipts"]
        assert result["report"]["feedback"] == ref["feedback"]
        shutil.copyfile(dest, out / "Rotary-complete.json")
    proof = dict(job_id=jobs[0]["job_id"], cad=cad, mujoco=ref["engine_version"], chromium=version,
                 offline=True, killed=killed, saved_ticks=ticks, restored_tick=opened["restored_tick"],
                 final_tick=result["job"]["simulation"]["tick"], exact_receipts_and_feedback=True,
                 new_model_calls=0, native_reference=ref, engine_inertia_kg_m2=inertia,
                 step_inertia_kg_m2=step_inertia, added_torque_nm=0.1, yaw_difference_deg_at_20ms=delta,
                 loaded_status="faulted", loaded_receipts=["index_left"])
    (out / "cad-roundtrip.json").write_text(json.dumps(proof, indent=2) + "\n")
    print(ticks, proof["final_tick"], "kg", cad["mass_kg"], "kg m²", inertia, "load delta", delta)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    parser.add_argument("--source", type=Path, default=ROOT / "evidence/guided-constraints/source.json")
    parser.add_argument("--parts", type=Path, default=ROOT / "evidence/guided-constraints")
    parser.add_argument("--chromium")
    parser.add_argument("--step", action="store_true", help="Check STEP independently using OCP")
    args = parser.parse_args()
    verify(args.output, args.source, args.parts, args.chromium, args.step)
    verify_joint_motion(args.output / "assembly180")
