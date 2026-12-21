import json
from pathlib import Path
root=Path("/tmp/forma65-evidence")
gantry=next(c for c in json.loads((root/"selected-cases.json").read_text()) if c["id"]=="gantry-reference")
cases=[dict(gantry,id="gantry-empty-space",split="negative-regression",preclosure_pose=[.1,.08,0.0]),
       dict(gantry,id="gantry-empty-space-matched",split="negative-regression",preclosure_pose=[.1,.08,0.0],matched=True)]
(root/"negative-cases.json").write_text(json.dumps(cases,indent=2))
