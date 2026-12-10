"""Adversarial evidence checks using a real retained session, without model or physics."""
import argparse
import copy
import importlib.util
import json
from pathlib import Path


def load(name):
    spec = importlib.util.spec_from_file_location(name, Path(__file__).with_name(name + ".py"))
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


parser = argparse.ArgumentParser()
parser.add_argument("session", type=Path)
parser.add_argument("goal", type=Path)
args = parser.parse_args()
session = json.loads(args.session.read_text())
goal = json.loads(args.goal.read_text())
evaluator = load("evaluate-embodied-session")
replay = load("replay-embodied-session")
assert evaluator.evaluate(session, goal)["passed"], "Requires a genuinely successful trial"

missing = copy.deepcopy(session)
for entry in missing["trace"]["timeline"]:
    if isinstance(entry.get("result"), dict):
        entry["result"].pop("recorded_observations", None)
assert not evaluator.evaluate(missing, goal)["passed"], "Sparse endpoints cannot establish dwell"
faulted = copy.deepcopy(session)
faulted["trace"]["terminal"] = True
assert not evaluator.evaluate(faulted, goal)["passed"]
incomplete = copy.deepcopy(session)
incomplete["protocol_completed"] = False
assert not evaluator.evaluate(incomplete, goal)["passed"]
for left, right in [(10**12, 10**12 + 1), (True, 1), ([1], [1, 2]), (0.0, 0.001)]:
    try:
        replay.compare(left, right)
    except ValueError:
        pass
    else:
        raise AssertionError((left, right))
print(json.dumps({"passed": True, "checks": [
    "real baseline passes", "missing dense samples fails", "terminal fault fails",
    "incomplete protocol fails", "replay rejects integer/bool/length/position tampering"]}))
