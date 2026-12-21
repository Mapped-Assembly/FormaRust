import json
from pathlib import Path
root=Path("/tmp/forma65-evidence")
attempts={name:json.loads((root/f"native-{name}-tuning/summary.json").read_text()) for name in ["policy-a","policy-b"]}
score=lambda name:(sum(r["closure_status"]=="faulted" for r in attempts[name]),
                   -sum(r["closure_status"]=="completed" for r in attempts[name]),name)
chosen=min(attempts,key=score)
selection={"selected":chosen,"scores":{name:score(name) for name in attempts},
    "reason":"Predeclared fewer terminal faults, then more completed closures; no lift optimization.",
    "warning":"Tuning failures remain tuning, even when rerun with the selected policy. Closure is not lift."}
(root/"selection.json").write_text(json.dumps(selection,indent=2))
cases=json.loads((root/f"{chosen}-all.json").read_text())
(root/"selected-cases.json").write_text(json.dumps(cases,indent=2))
(root/"matched-cases.json").write_text(json.dumps([dict(c,id="matched-"+c["id"],matched=True) for c in cases],indent=2))
print(json.dumps(selection))
