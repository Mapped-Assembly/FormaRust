"""Adapt one recorded reference or autonomous session to the existing state-only GIF renderer."""
import argparse
import gzip
import json
from pathlib import Path
import subprocess
import sys

p = argparse.ArgumentParser(description=__doc__)
p.add_argument("fixture", type=Path)
p.add_argument("session", type=Path)
p.add_argument("output", type=Path)
a = p.parse_args()
data = a.session.read_bytes()
if a.session.suffix == ".gz":
    data = gzip.decompress(data)
session = json.loads(data)
results = [entry["result"] for entry in session["trace"]["timeline"] if isinstance(entry.get("result"), dict)]
render = {"initial": session["initial"]["observation"],
          "trace": [{"reply": {"result": result}} for result in results]}
a.output.parent.mkdir(parents=True, exist_ok=True)
intermediate = a.output.parent / "render-input.json"
intermediate.write_text(json.dumps(render))
command = [sys.executable, str(Path(__file__).with_name("render-manipulation-evidence.py")),
           str(a.fixture), str(intermediate), str(a.output)]
result = subprocess.run(command, capture_output=True, text=True, timeout=300)
a.output.with_suffix(".render.log").write_text(result.stdout + result.stderr)
print(result.stdout or result.stderr)
raise SystemExit(result.returncode)
