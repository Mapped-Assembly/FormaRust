"""Preserve every attempt and verify runtime/build provenance for the V3 report."""
import argparse
from datetime import datetime,timezone
import gzip
import hashlib
import json
from pathlib import Path
import re
import shutil

p=argparse.ArgumentParser();p.add_argument("--sha",required=True);a=p.parse_args()
root=Path.home()/"forma-p53-v3"
repo=Path("/mnt/c/Users/isaya/code_projects/mapped-assembly/runtime-integration/FormaRust")
output=repo/"evidence/embodied-p5.3-v3"
output.mkdir(exist_ok=True)
runtime_files=["crates/forma-core/src/execution.rs","crates/forma-core/src/observation.rs",
    "crates/forma-service/src/physics.rs","crates/forma-wasm/src/lib.rs","bindings/browser/index.js"]
source={}
for name in runtime_files:
    assert (repo/name).read_text()==(root/"repo"/name).read_text(),name
    source[name]=hashlib.sha256((root/"repo"/name).read_bytes()).hexdigest()
def digest(path):return hashlib.sha256(path.read_bytes()).hexdigest()
provenance=dict(tested_sha=a.sha,normalized_sources_match_build=source,
    native_binary_sha256=digest(root/"repo/target/debug/forma-service"),
    wasm_sha256=digest(root/"repo/bindings/browser/pkg/forma_wasm_bg.wasm"),
    provider_calls=0,engine_versions={"native":"3.3.7","wasm":"4.1.0"},
    protocol_times={name:datetime.fromtimestamp((root/"experiments"/name).stat().st_mtime,timezone.utc).isoformat()
        for name in ["protocol.json","selection.json","v3.json"]})
(output/"provenance.json").write_text(json.dumps(provenance,indent=2)+"\n")
inputs=json.loads((repo/"evidence/embodied-p5.3/input-index.json").read_text())
for key,files in inputs["fixtures"].items():
    for relative,sha in files.items():
        assert digest(root/"inputs/fixtures"/key/relative)==sha
for key,sha in inputs["sessions"].items():
    assert digest(root/"inputs/sessions"/(key+".json"))==sha
print("Restored frozen inputs reverified",flush=True)
raw_hashes={}
for folder in ["experiments","logs","build-attempt-1","check-attempt-2"]:
    for file in (root/folder).rglob("*"):
        if not file.is_file():continue
        relative=file.relative_to(root)
        if folder=="experiments" and "fixtures" in relative.parts and file.name not in [
            "configuration.json","machine-package.json","observation.json","contact-control-experiment.json"]:continue
        dest=output/"raw"/relative
        dest.parent.mkdir(parents=True,exist_ok=True)
        data=file.read_bytes()
        raw_hashes[str(relative)]=hashlib.sha256(data).hexdigest()
        if file.suffix in [".json",".log"] and len(data)>100000:
            dest=dest.with_suffix(dest.suffix+".gz")
            data=gzip.compress(data,compresslevel=6,mtime=0)
        dest.write_bytes(data)
for file in repo.parent.glob("p65v3-*"):
    if file.suffix in [".py",".sh"]:
        dest=output/"orchestration"/file.name;dest.parent.mkdir(exist_ok=True)
        shutil.copyfile(file,dest)
(output/"raw-sha256.json").write_text(json.dumps(raw_hashes,indent=2)+"\n")
(output/".gitattributes").write_text("* -text\n")
logs=root/"logs"
assert "7 passed; 0 failed" in (logs/"persistent-tests-final.log").read_text()
assert "contact_tool_preserves_latched_hold_and_unknown_evidence ... ok" in (logs/"goose-tests.log").read_text()
assert "FAILED" not in (logs/"goose-tests.log").read_text()
assert "\nOK (skipped=9)\n" in (logs/"python-tests.log").read_text()
report=(output/"report.md").read_text()
headline="""
## Review finding

V3 improves retention over V2, but does **not** solve the original eight grasp failures:

| Host | V1 retained / 21 | V2 retained / 21 | V3 retained / 21 | V3 retained original failures / 8 |
|---|---:|---:|---:|---:|
| Native | 13 | 13 | 14 | 2 |
| WASM | 12 | 11 | 13 | 1 |

V3 restores native reference-5105 and WASM references 5105/5107 retention. All eleven references 5101–5111 retain on both hosts. The XYZ gantry also retains on both hosts.
Reference-5112 now ends with a **terminal controller release-deadline failure** on both hosts, rather than a completed weak closure that fails to lift; this is a closure regression and remains in the results.
WASM failure-5111 remains a recoverable closure timeout. None of the V3 benchmark cases hits a terminal physical guard fault, but that does not mean all grasps succeed.
The other failed lifts are physically unsuccessful even when the arm action completes. Keep the PR draft for review.

"""
report=report.replace("\n## Outcomes",headline+"\n## Outcomes",1)
report+="\n## Build verification and provenance\n\n"
report+="Workspace tests/clippy, native build/tests/clippy, WASM build, browser physical regressions, integration-state isolation and package checks passed. "
report+="All seven dedicated persistent-grasp tests passed, including a nonzero translation baseline under common rigid rotation and the +179°/−179° rotation-wrap case. "
report+="Goose tests/clippy passed. Python discovered 80 tests: 71 passed and 9 installed-authoring/workspace dependency tests were skipped locally; CI covers those environments. "
report+="The Goose live-runtime test is also explicitly ignored without its fixture environment; the dedicated tool projection regression ran. "
report+="Logs include the initial invalid test fixture, shell/toolchain setup failures and subsequent successful checks.\n\n"
report+="The normalized runtime sources match the build tree; binary/WASM hashes and protocol/selection timestamps are in `provenance.json`. "
report+="All 29 original restored fixture variants and 21 sessions were rechecked against the V2 content-addressed input index. "
report+="V3 only adds policy and updates pins; unchanged meshes/models are referenced through the existing V2 evidence rather than duplicated. "
report+="`raw/` retains both tuning policies, all 126 benchmark executions and both-host probes; compressed JSON retains every recorded diagnostic sample. "
report+="`passed` means the experiment assertions passed, not that the grasp succeeded.\n"
(output/"report.md").write_text(report)
hashes={f.relative_to(output).as_posix():digest(f) for f in output.rglob("*") if f.is_file() and f.name!="sha256.json"}
(output/"sha256.json").write_text(json.dumps(hashes,indent=2)+"\n")
print(json.dumps(dict(files=len(hashes),bytes=sum(f.stat().st_size for f in output.rglob("*") if f.is_file()),report_chars=len(report))))
