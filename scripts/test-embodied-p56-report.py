"""Credential-free false-credit checks using a reference plus explicitly synthetic tool events."""
import copy
import importlib.util
import json
from pathlib import Path
import sys


def module(name, file):
    spec = importlib.util.spec_from_file_location(name, Path(__file__).with_name(file))
    result = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(result)
    return result


report = module("report", "report-embodied-p56.py")
evaluator = module("evaluator", "evaluate-embodied-session.py")
reference, goal_file, output = map(Path, sys.argv[1:])
original = json.loads((reference / "session.json").read_text())
evaluation = json.loads((reference / "independent-evaluation.json").read_text())
goal = json.loads(goal_file.read_text())
replay = json.loads((reference / "replay.json").read_text())
assert evaluation["passed"] and replay["passed"]
session = copy.deepcopy(original)
report.load = lambda path: {"session.stdout": session, "goal.json": goal,
                            "evaluation.json": evaluation, "replay.json": replay}[path.name]
row = {"exit_code": 0}
folder = Path("5101")
baseline = report.measure(folder, row, evaluator)
assert baseline["strict_success"] and baseline["physical_success"]
assert baseline["grasp_count"] == 1 and not baseline["faults"]
assert baseline["planning"]["calls"] == []
failed = {"tool": "plan_trajectory", "result": {"status": "no_plan_found"}}
found = {"tool": "plan_trajectory", "result": {"status": "plan_found"}}
session["trace"]["timeline"] += [failed, found]
assert not report.measure(folder, row, evaluator)["planning"]["replans"]
session["trace"]["timeline"].append({"tool": "execute_planned_step",
    "result": {"receipt": {"status": "completed"}}})
assert not report.measure(folder, row, evaluator)["planning"]["replans"][0]["successful_step"]
session["trace"]["timeline"].append({"tool": "observe", "result": session["final_state"]})
assert report.measure(folder, row, evaluator)["planning"]["replans"][0]["successful_step"]
evaluation = copy.deepcopy(evaluation)
evaluation["passed"] = False
evaluation["checks"]["protocol_completed"] = False
assert not report.measure(folder, row, evaluator)["strict_success"]
assert report.measure(folder, row, evaluator)["physical_success"]
assert not report.measure(folder, {"exit_code": 1}, evaluator)["strict_success"]
assert report.measured_peak([], "slip") is None
assert report.measured_peak([{"slip": None}, {"slip": float("nan")}], "slip") is None
assert report.measured_peak([{"slip": None}, {"slip": 0.0}], "slip") == 0.0
result = dict(passed=True, provider_calls=0, source="Synthetic reporting tests, not benchmark execution",
    checks=["reference closure and physical success", "plan_found alone earns no recovery",
            "completed step needs explicit observation", "observed revised step counted",
            "protocol failure remains strict failure", "nonzero exit remains strict failure",
            "unknown slip is not reported as zero"])
output.write_text(json.dumps(result, indent=2) + "\n")
print(json.dumps(result))
