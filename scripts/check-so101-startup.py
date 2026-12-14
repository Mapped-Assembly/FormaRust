"""Offline native regression for stationary initialization; no model calls."""
import argparse
import json
from pathlib import Path
import subprocess

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("binary", type=Path)
parser.add_argument("fixture", type=Path, help="Unmodified seed-5108 fixture directory")
args = parser.parse_args()
results = []
for settled in (False, True):
    with subprocess.Popen(
        [str(args.binary.resolve()), "interactive",
         str(args.fixture / "machine-package.json"), str(args.fixture / "observation.json")],
        stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True,
    ) as process:
        assert json.loads(process.stdout.readline())["ready"]

        def call(command):
            process.stdin.write(json.dumps(command) + "\n")
            process.stdin.flush()
            reply = json.loads(process.stdout.readline())
            assert reply["ok"], reply
            return reply["result"]

        observation = call({"op": "observe"})["observation"]
        if settled:
            result = call({"op": "settle", "epoch": observation["identity"]["epoch"],
                           "expected_revision": observation["identity"]["runtime_revision"],
                           "record_observations": True})
            assert result["status"] == "settled"
            observation = call({"op": "observe"})["observation"]
        # A same-position preview isolates startup support contact changes from
        # intentional manipulation. The target is measured, never hardcoded.
        result = call({"op": "check_trajectory_feasibility", "goal": {
            "epoch": observation["identity"]["epoch"],
            "expected_revision": observation["identity"]["runtime_revision"],
            "action_id": "arm_joints", "parameters": {},
            "position_scene_m": observation["tcp_scene_m"], "tool_z_scene": None}})
        assert result["executed"] is False
        assert result["contact_telemetry_complete"] is True
        assert result["contact_evidence_truncated"] is False
        expected = ("completed_without_observed_contact_changes" if settled
                    else "completed_with_contact_changes")
        assert result["status"] == expected, result
        results.append({"settled": settled, "time_s": observation["time_s"],
                        "preview_status": result["status"],
                        "contact_changes": result["contact_changes"]})
        process.stdin.close()
        process.wait(timeout=15)
print(json.dumps(results, indent=2))
