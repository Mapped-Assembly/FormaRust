"""Summarize a completed private runner trace without publishing its conversation."""
import argparse
from collections import Counter
import importlib.util
import json
from pathlib import Path

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("session", type=Path)
parser.add_argument("goal", type=Path, help="Host-only independent evaluator goal")
args = parser.parse_args()
session = json.loads(args.session.read_text())
trace = session["trace"]
spec = importlib.util.spec_from_file_location(
    "scorer", Path(__file__).with_name("evaluate-embodied-session.py"))
scorer = importlib.util.module_from_spec(spec)
spec.loader.exec_module(scorer)
revised = any(entry["tool"] == "objective_boundary" for entry in trace["timeline"])
evaluation = (None if revised else
              scorer.evaluate(session, json.loads(args.goal.read_text())))
counts = Counter(entry["tool"] for entry in trace["timeline"])
categories = Counter()
for tool, count in counts.items():
    category = ("observation" if tool in {"observe", "get_contacts", "get_capabilities", "inspect_object"}
                else "planning" if tool in {"check_reachability", "check_grasp_feasibility",
                                           "check_trajectory_feasibility", "plan_trajectory"}
                else "physical" if tool in {"wait", "move_end_effector", "set_gripper",
                                           "execute_planned_step", "execute_action"}
                else "host_or_other")
    categories[category] += count
budget = trace.get("inference_budget") or {}
samples = scorer.samples(session)
print(json.dumps({
    "inference_requests": trace["inference_requests"],
    "input_tokens": budget.get("input_tokens"),
    "cached_input_tokens": budget.get("cached_input_tokens"),
    "output_tokens": budget.get("output_tokens"),
    "estimated_cost_usd": budget.get("estimated_cost_usd"),
    "reported_tokens": trace["reported_tokens"],
    "total_tool_attempts": trace["tool_attempts"],
    "tools_by_name": counts,
    "tools_by_category": categories,
    "physical_mutation_attempts": trace["mutation_attempts"],
    "completed_physical_receipts": sum(
        (entry.get("result") or {}).get("receipt", {}).get("status") == "completed"
        for entry in trace["physical_calls"]),
    "simulation_time_s": samples[-1]["time_s"],
    "elapsed_s": session.get("elapsed_s"),
    "independent_evaluation": evaluation,
    "evaluation_withheld_for_revised_objective": revised,
    "notes": ["Completed receipt does not imply successful grasp or placement.",
              "Per-name categories cover timeline entries; total attempts also include controls and pre-dispatch failures.",
              "Evaluator metrics include maximum lift and measured retention.",
              "Estimated cost excludes any unreported interrupted-request usage."],
}, indent=2))
