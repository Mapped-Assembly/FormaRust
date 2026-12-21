import gzip
import hashlib
import json
from pathlib import Path
repo=Path("/mnt/c/Users/isaya/code_projects/mapped-assembly/runtime-integration/FormaRust")
raw=Path("/tmp/forma65-evidence")
out=repo/"evidence/embodied-p5.3"
blobs=out/"input-blobs";blobs.mkdir(parents=True,exist_ok=True)
index=dict(fixtures={},sessions={},manifests={})
fixtures={};sessions={}
def store(data):
    digest=hashlib.sha256(data).hexdigest()
    file=blobs/(digest+".gz")
    if not file.exists():file.write_bytes(gzip.compress(data,mtime=0))
    return digest
for manifest in ["legacy-cases.json","selected-cases.json","matched-cases.json","negative-cases.json",
                 "policy-a-tuning.json","policy-b-tuning.json"]:
    rows=json.loads((raw/manifest).read_text())
    resolved=[]
    for row in rows:
        folder=Path(row["fixture"])
        if str(folder) not in fixtures:
            key=f"fixture-{len(fixtures):02}"
            fixtures[str(folder)]=key
            index["fixtures"][key]={f.relative_to(folder).as_posix():store(f.read_bytes()) for f in folder.rglob("*") if f.is_file()}
        session=Path(row["session"])
        if str(session) not in sessions:
            key=f"session-{len(sessions):02}"
            sessions[str(session)]=key
            data=session.read_bytes()
            index["sessions"][key]=store(gzip.decompress(data) if session.suffix==".gz" else data)
        resolved.append(dict(row,fixture=fixtures[str(folder)],session=sessions[str(session)]))
    index["manifests"][manifest]=resolved
(out/"input-index.json").write_text(json.dumps(index,indent=2)+"\n")
print(json.dumps(dict(fixtures=len(fixtures),sessions=len(sessions),unique_blobs=len(list(blobs.iterdir())),bytes=sum(f.stat().st_size for f in blobs.iterdir()))))
