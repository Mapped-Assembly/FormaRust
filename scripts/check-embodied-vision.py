"""Check scoped native images and replay the Goose camera session without inference."""

import base64
import hashlib
import json
import os
from pathlib import Path
import runpy
import subprocess
import tempfile
from typing import Any


def check_scope(binary: Path, fixture: Path, original: str) -> None:
    """Verify a narrower trusted geometry list changes the pixels even on the same scene."""
    request = json.loads((fixture / "observation.json").read_text())
    request["scope"]["geoms"] = ["bin_floor"]
    with tempfile.TemporaryDirectory() as tmp:
        path = Path(tmp) / "narrow.json"
        path.write_text(json.dumps(request))
        cmd = dict(op="capture_image", view="top", expected_revision=0,
                   epoch=request["identity"]["epoch"], geoms=["*"])
        run = subprocess.run([str(binary), "interactive", str(fixture / "machine-package.json"),
                              str(path), "--scoped-vision"], input=json.dumps(cmd) + "\n",
                             text=True, capture_output=True, check=True, timeout=30)
        result = json.loads(run.stdout.splitlines()[1])["result"]
        assert result["rendered_geoms"] == 1 and result["sha256"] != original


def check_motion(binary: Path) -> None:
    """Show that a real gantry move changes the pixels and invalidates the old revision."""
    fixture = Path(__file__).resolve().parents[1] / "fixtures/grasp-gantry"
    launch = [str(binary), "interactive", str(fixture / "machine-package.json"),
              str(fixture / "observation.json"), "--scoped-vision"]
    with subprocess.Popen(launch, stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True) as child:
        def call(op: str, **args: Any) -> dict[str, Any]:
            """Read one matching response from the persistent engine."""
            assert child.stdin and child.stdout
            print(json.dumps(dict(op=op, **args)), file=child.stdin, flush=True)
            return json.loads(child.stdout.readline())

        try:
            assert child.stdout and json.loads(child.stdout.readline())["ready"]
            camera = dict(epoch="gantry", expected_revision=0, view="top")
            initial = call("observe")
            before = call("capture_image", **camera)["result"]
            assert initial == call("observe")
            move = call("dispatch", action=dict(request_id="camera-move", epoch="gantry",
                        expected_revision=0, action_id="arm_joints", parameters=dict(u=300, v=0, w=120)))
            assert move["result"]["receipt"]["status"] == "completed"
            final = call("observe")
            assert not call("capture_image", **camera)["ok"]
            camera["expected_revision"] = final["result"]["observation"]["identity"]["runtime_revision"]
            after = call("capture_image", **camera)["result"]
            assert before["sha256"] != after["sha256"] and final == call("observe")
        finally:
            child.kill()


def main() -> None:
    """Verify image identity, record actual byte counts and elapsed times, and export PNGs."""
    binary = Path(os.environ["FORMA_TEST_BINARY"]).resolve()
    fixture = Path(os.environ["FORMA_CAMERA_FIXTURE"])
    record = Path(os.environ["FORMA_CAMERA_RECORD"])
    session: dict[str, Any] = json.loads(record.read_text())
    assert session["initial"] == session["final_state"] and session["provider_calls"] == 0
    frames = []
    for entry in session["trace"]["timeline"]:
        if entry["tool"] != "capture_image":
            continue
        frame = entry["result"]
        data = base64.b64decode(frame["png_base64"], validate=True)
        assert data.startswith(b"\x89PNG\r\n\x1a\n")
        assert len(data) == frame["bytes"] and hashlib.sha256(data).hexdigest() == frame["sha256"]
        assert frame["view"] in ("top", "oblique")
        (record.parent / (frame["view"] + ".png")).write_bytes(data)
        frames.append(dict(view=frame["view"], bytes=len(data), capture_us=entry["capture_us"],
                           sha256=frame["sha256"]))
    assert len(frames) == 4 and frames[0]["view"] == "top"
    check_scope(binary, fixture, frames[0]["sha256"])
    check_motion(binary)
    replay = runpy.run_path(str(Path(__file__).with_name("replay-embodied-session.py")))["replay"]
    result = replay(binary, fixture, session)
    # Initial and final verification surround the explicit observation and four stills.
    assert result["passed"] and result["commands_replayed"] == 7, result
    metrics = json.dumps(dict(frames=frames, replay=result), indent=2)
    (record.parent / "metrics.json").write_text(metrics + "\n")
    print(metrics)


if __name__ == "__main__":
    main()
