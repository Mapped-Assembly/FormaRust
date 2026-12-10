import argparse
from datetime import datetime, timezone
import gzip
import hashlib
import json
from pathlib import Path
import re

p=argparse.ArgumentParser()
p.add_argument("--sha",required=True)
args=p.parse_args()
repo=Path("/mnt/c/Users/isaya/code_projects/mapped-assembly/runtime-integration/FormaRust")
raw=Path("/tmp/forma65-evidence")
output=repo/"evidence/embodied-p5.3"
output.mkdir(parents=True,exist_ok=True)
orchestration=raw/"orchestration";orchestration.mkdir(exist_ok=True)
for file in repo.parent.glob("p65-*"):
    if file.suffix in [".py",".sh"]:
        (orchestration/file.name).write_bytes(file.read_bytes())
for file in raw.rglob("*"):
    if not file.is_file():continue
    relative=file.relative_to(raw)
    # Derived policy/pin files suffice; byte-identical meshes/models are referenced
    # by their immutable frozen source hashes instead of duplicated.
    if relative.parts[0]=="fixtures" and file.name not in [
        "configuration.json","machine-package.json","observation.json","contact-control-experiment.json"]:continue
    data=file.read_bytes()
    dest=output/"raw"/relative
    if len(data)>200000 and file.suffix in [".json",".log"]:
        dest=dest.with_suffix(dest.suffix+".gz")
        data=gzip.compress(data,mtime=0)
    dest.parent.mkdir(parents=True,exist_ok=True);dest.write_bytes(data)
source={}
for file in ["crates/forma-core/src/execution.rs","crates/forma-core/src/grasp.rs",
    "crates/forma-core/tests/contact-control.rs","crates/forma-core/tests/grasp-feasibility.rs",
    "crates/forma-service/src/grasp_state_tests.rs","crates/forma-service/src/physics.rs",
    "crates/forma-wasm/src/lib.rs","bindings/browser/index.js","bindings/browser/integration-state.js"]:
    assert (repo/file).read_text()==(Path("/tmp/forma65")/file).read_text(),file
    source[file]=hashlib.sha256((Path("/tmp/forma65")/file).read_bytes()).hexdigest()
provenance=dict(tested_sha=args.sha,source_matches_build=source,
    native_binary_sha256=hashlib.sha256(Path("/tmp/forma65-service-final").read_bytes()).hexdigest(),
    wasm_sha256=hashlib.sha256(Path("/tmp/forma65/bindings/browser/pkg/forma_wasm_bg.wasm").read_bytes()).hexdigest(),
    provider_calls=0,protocol_file_times={file:datetime.fromtimestamp((raw/file).stat().st_mtime,timezone.utc).isoformat()
        for file in ["protocol.json","selection.json","selected-cases.json"]})
for host in ["native","wasm"]:
    rows=json.loads((raw/f"final-{host}-matched/summary.json").read_text())
    assert len(rows)==21 and all(r["matched_measurements_exact"] and r["matched_prediction_verified"] for r in rows)
restored=json.loads((raw/"restored-input-smoke/summary.json").read_text())[0]
gantry=next(r for r in json.loads((raw/"final-native-selected/summary.json").read_text()) if r["id"]=="gantry-reference")
assert restored["measurements"]==gantry["measurements"] and restored["retention_success"]
(output/"provenance.json").write_text(json.dumps(provenance,indent=2)+"\n")
counts={}
for suite,file in [
    ("workspace","final-build/workspace-tests.log"),
    ("native","final-checks/native-tests-regulated.log"),
    ("goose","final-checks/goose-tests.log")]:
    text=(raw/file).read_text()
    assert "FAILED" not in text
    counts[suite]=sum(map(int,re.findall(r"test result: ok\. (\d+) passed",text)))
assert counts==dict(workspace=87,native=3,goose=8),counts
assert "Ran 79 tests" in (raw/"final-checks/python-tests.log").read_text()
assert "\nOK\n" in (raw/"final-checks/python-tests.log").read_text()
report=(output/"report.md").read_text()
report+="\n## Additional interpretation checks\n\n"
report+="All eight legacy failures on **both** hosts report `penetration_limit` with the selected payload geometry against `table`; this reproduces the original mechanism, not just an arbitrary fault status. "
report+="WASM reference-5112 already faults under legacy closure, consistent with the existing engine-version difference. "
report+="WASM failure-5111 times out under immediate regulated closure but completes under the preview's additional opening/reaching sequence; the matched forecast does not predict the different immediate-closure experiment.\n"
report+="\nThe 42 matched evaluation forecasts (21 per host) agree on closure status and exact per-step measurement/controller summaries. "
report+="The additional matched empty-space cases also agree on timeout and applied opening controls. "
report+="Actual post-closure physical faults remain: native reference-5105 during retention; WASM failure-5109 during lift, and references 5105/5107 during retention. "
report+="These are terminal guard faults and are not reported as controller timeouts or successful retention.\n"
report+="\nByte-exact inputs restore with `scripts/reproduce-contact-fixtures.py`; all 29 input fixture variants and 21 sessions were restored and hash-checked. "
report+="A restored-input gantry smoke run repeated the final closure measurements and completed lift/retention. See `input-index.json`, `input-blobs/`, and the reproduction commands in `docs/embodied-p5.3-contact-control.md`.\n"
report+="\n## Verification and provenance\n\n"
report+="**87 workspace tests, 3 native engine/isolation tests, 8 Goose tests and 79 Python tests passed.** "
report+="Workspace/native/Goose clippy passed; formatting, native and WASM builds, shared physical regressions, full-state-copy tests and npm package checks passed. "
report+="The final native isolation test also exercises regulated previews. Fixture derivation tests reject invalid policies and verify unchanged physical/configuration fields.\n"
report+="\nAll initial build/lint failures, gantry startup rejections, retention-fault client failures and tuning runs are retained under `raw/`. "
report+="Physical faults are outcomes, not discarded test cases. `passed` in experiment JSON means experiment assertions passed, not that the grasp/lift succeeded. "
report+="Source/build and artifact hashes are in `provenance.json` and `sha256.json`.\n"
(output/"report.md").write_text(report)
(output/".gitattributes").write_text("* -text\n")
hashes={}
for file in output.rglob("*"):
    if not file.is_file() or file.name=="sha256.json":continue
    data=file.read_bytes()
    text=gzip.decompress(data) if file.suffix==".gz" else data
    assert not re.search(rb"(?:sk-proj-|sk-ant-)[A-Za-z0-9_-]{16,}",text),str(file)
    hashes[file.relative_to(output).as_posix()]=hashlib.sha256(data).hexdigest()
(output/"sha256.json").write_text(json.dumps(hashes,indent=2)+"\n")
print(json.dumps(dict(files=len(hashes),bytes=sum(f.stat().st_size for f in output.rglob("*") if f.is_file()),tests=counts,report_chars=len(report))))
