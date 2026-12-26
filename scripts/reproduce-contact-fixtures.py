"""Restore byte-exact P5.3 inputs from deduplicated evidence, into a NEW folder."""
import argparse
import gzip
import hashlib
import json
import re
import subprocess
from pathlib import Path

p=argparse.ArgumentParser()
p.add_argument("evidence",type=Path)
p.add_argument("output",type=Path)
p.add_argument("--manifest", help="Restore only the inputs referenced by this manifest")
p.add_argument("--case", action="append", help="Required case ID in the selected manifest")
p.add_argument("--sparse-checkout", action="store_true", help="Add selected P5.3 blobs to a sparse CI checkout")
a=p.parse_args()
a.output=a.output.resolve()
a.output.mkdir(parents=True,exist_ok=False)
index=json.loads((a.evidence/"input-index.json").read_text())
if a.case and not a.manifest:
    p.error("--case requires --manifest")
if a.manifest:
    if a.manifest not in index["manifests"]:
        p.error(f"Unknown manifest {a.manifest}")
    rows = index["manifests"][a.manifest]
    if a.case:
        rows = [row for row in rows if row["id"] in a.case]
        if sorted(row["id"] for row in rows) != sorted(a.case):
            p.error(f"Missing or duplicate case in {a.manifest}, expected {a.case}")
    index["manifests"] = {a.manifest: rows}
    index["fixtures"] = {r["fixture"]: index["fixtures"][r["fixture"]] for r in rows}
    index["sessions"] = {r["session"]: index["sessions"][r["session"]] for r in rows}

if a.sparse_checkout:
    # Only the CI job opts into Git access. Never interpret manifest text as a
    # sparse pattern. Batch all selected objects into one partial-clone fetch.
    repo = Path(__file__).resolve().parents[1]
    if a.evidence.resolve() != repo / "evidence/embodied-p5.3":
        p.error("--sparse-checkout requires the repository P5.3 evidence directory")
    sparse = subprocess.check_output(["git", "config", "--bool", "--default=false", "core.sparseCheckout"],
                                     cwd=repo, text=True).strip()
    if sparse != "true":
        p.error("--sparse-checkout requires an existing sparse checkout")
    digests = set(index["sessions"].values())
    for files in index["fixtures"].values():
        digests.update(files.values())
    if not digests or not all(re.fullmatch("[0-9a-f]{64}", digest) for digest in digests):
        p.error("Missing or invalid P5.3 input digests")
    patterns = "".join(f"/evidence/embodied-p5.3/input-blobs/{d}.gz\n" for d in sorted(digests))
    subprocess.run(["git", "sparse-checkout", "add", "--stdin"], cwd=repo,
                   input=patterns, text=True, check=True)


def blob(digest: str) -> bytes:
    """Restore a byte-exact input, verifying its content-addressed digest."""
    data=gzip.decompress((a.evidence/"input-blobs"/(digest+".gz")).read_bytes())
    if hashlib.sha256(data).hexdigest() != digest:
        raise ValueError(f"Input digest mismatch for {digest}")
    return data
for key,files in index["fixtures"].items():
    root=a.output/"fixtures"/key
    for relative,digest in files.items():
        path=root/relative
        assert path.resolve().is_relative_to(root.resolve())
        path.parent.mkdir(parents=True,exist_ok=True)
        path.write_bytes(blob(digest))
(a.output/"sessions").mkdir()
for key,digest in index["sessions"].items():
    (a.output/"sessions"/(key+".json")).write_bytes(blob(digest))
for name,rows in index["manifests"].items():
    resolved=[dict(r,fixture=str(a.output/"fixtures"/r["fixture"]),
        session=str(a.output/"sessions"/(r["session"]+".json"))) for r in rows]
    (a.output/name).write_text(json.dumps(resolved,indent=2)+"\n")
print(json.dumps({"restored_fixtures":len(index["fixtures"]),"sessions":len(index["sessions"]),
    "manifests":list(index["manifests"]),"output":str(a.output)}))
