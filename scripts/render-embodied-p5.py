"""Render each available P5 trace through the recorded-state renderer, without inference."""
import argparse
import json
from pathlib import Path
import subprocess
import sys

parser=argparse.ArgumentParser()
parser.add_argument("suite",type=Path)
args=parser.parse_args()
rows=[]
for folder in sorted(args.suite.iterdir()):
    if not folder.is_dir() or not (folder/"fixture").exists():
        continue
    try:
        session=json.loads((folder/"session.stdout").read_text())
        initial=session["initial"]["observation"]
        results=[entry["result"] for entry in session["trace"]["timeline"] if isinstance(entry.get("result"),dict)]
        source="session"
    except (ValueError,KeyError,OSError):
        results=[]
        if (folder/"journal.jsonl").exists():
            for line in (folder/"journal.jsonl").read_text().splitlines():
                try:event=json.loads(line)
                except ValueError:continue
                if event.get("event")=="native_response" and isinstance(event["reply"].get("result"),dict):
                    results.append(event["reply"]["result"])
        initial=next((r["observation"] for r in results if r.get("observation")),None)
        source="partial journal; not complete execution evidence"
    if initial is None:
        rows.append({"seed":int(folder.name),"rendered":False,"reason":"no recorded observations"})
        continue
    render={"initial":initial,"trace":[{"reply":{"result":result}} for result in results]}
    (folder/"render-input.json").write_text(json.dumps(render))
    run=subprocess.run([sys.executable,str(Path(__file__).with_name("render-manipulation-evidence.py")),
                        str(folder/"fixture"),str(folder/"render-input.json"),str(folder/"execution.gif")],
                       capture_output=True,text=True,timeout=300)
    (folder/"render.log").write_text(run.stdout+run.stderr)
    rows.append({"seed":int(folder.name),"rendered":run.returncode==0,"source":source,"exit_code":run.returncode})
    print(json.dumps(rows[-1]),flush=True)
(args.suite/"render-summary.json").write_text(json.dumps(rows,indent=2)+"\n")
