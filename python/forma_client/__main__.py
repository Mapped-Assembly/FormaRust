"""Run a real OI import/move/read demonstration against a running service."""
from __future__ import annotations

import argparse
import json
from pathlib import Path
from . import Client, new_command_id


def main() -> None:
    """Load a fixture under a unique scene ID and verify a move through two clients."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--endpoint", required=True)
    parser.add_argument("--fixture", type=Path, required=True)
    args = parser.parse_args()
    first, second = Client(args.endpoint), Client(args.endpoint)
    scene_id = "demo-" + new_command_id()
    scene = first.load_oi(scene_id, json.loads(args.fixture.read_text()))
    item = scene["instances"][0]
    pose = item["transform"]
    position = tuple(float(v) for v in pose["translation_m"])
    result = first.move(
        scene_id, item["id"], scene["revision"],
        (position[0] + 1.0, position[1], position[2]),
        tuple(pose["rotation_xyz_deg"]), command_id=new_command_id(),
    )
    observed = second.snapshot(scene_id)
    assert observed["revision"] == result["scene_revision"]
    print(json.dumps({"scene_id": scene_id, "result": result, "observed_pose": observed["instances"][0]["transform"]}, indent=2))


if __name__ == "__main__":
    main()
