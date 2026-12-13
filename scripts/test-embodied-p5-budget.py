"""No-provider tests for pricing arithmetic and the external cancellation monitor."""
import importlib.util
import json
from pathlib import Path
import sys
import tempfile

spec=importlib.util.spec_from_file_location("runner",Path(__file__).with_name("run-embodied-p5.py"))
runner=importlib.util.module_from_spec(spec)
spec.loader.exec_module(runner)
with tempfile.TemporaryDirectory() as root:
    folder=Path(root)
    journal=folder/"journal.jsonl"
    def usage(inputs,cached,outputs):
        return dict(event="usage",value=dict(usage=dict(input_tokens=inputs,cache_read_input_tokens=cached,
                                                       output_tokens=outputs)))
    journal.write_text(json.dumps(usage(100000,80000,1000))+"\n"+"{incomplete")
    cost,records=runner.usage_cost(journal)
    assert len(records)==1 and abs(cost-.17)<1e-12
    journal.write_text(json.dumps(usage(300000,0,1000))+"\n")
    cost,_=runner.usage_cost(journal)
    assert abs(cost-3.045)<1e-12
    # Deliberately synthetic billed usage triggers cancellation before a fake
    # sleeping child can do work. Never presented as a physical/model trial.
    result=runner.run([sys.executable,"-c","import time; time.sleep(30)"],folder,"synthetic-child",
                      seconds=10,allocation=.1)
    assert result["interruption"]=="allocation"
    assert result["wall_s"]<5
    def unreadable(_):
        raise OSError(61, "No data available")
    runner.usage_cost = unreadable
    result=runner.run([sys.executable,"-c","import time; time.sleep(30)"],folder,"monitor-read-error",
                      seconds=10,allocation=1)
    assert result["interruption"]=="monitor_error"
    assert result["exit_code"] is not None  # Child was reaped; no orphaned provider loop.
    assert result["wall_s"]<5
print(json.dumps({"passed":True,"provider_calls":0,
                  "checks":["cached token arithmetic","long-context multiplier","incomplete journal line",
                            "allocation cancellation","monitor read error terminates and reaps child"]}))
