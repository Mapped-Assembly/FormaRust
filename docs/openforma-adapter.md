# Installed OpenForma authoring adapter

The Rust service can now execute queued asset jobs through the installed OpenForma API. Rust retains job lifecycle/retry/cancellation authority; OpenForma owns declarative compilation, native CAD exports and immutable local asset versions. No geometry is generated in Rust or substituted by the renderer.

## Client compatibility for [#110](https://github.com/Mapped-Assembly/FormaRust/issues/110)

The standard-library HTTP client requires no OpenForma installation. Each client
wheel declares its exact optional `authoring` dependency in `Requires-Dist`.
Use the complete version including its local suffix or the specific wheel file.
A plain `==0.1.0` requirement allows multiple local builds.

| Build or workflow | Client version for new builds | Exact OpenForma pin |
| --- | --- | --- |
| Standalone, HTTP demo and installed adapter CI | `0.1.0+openforma.0.4.3.local.assetjobs.1` | `0.4.3+assetjobs.1` from `f8eb4751` |
| FormaRust workspace, distribution and release-wheel CI | `0.1.0+openforma.0.4.5` | `0.4.5` from `a6256c23` |
| Workspace packaged with the OpenForma 0.4.8 release wheel | `0.1.0+openforma.0.4.8` | `0.4.8` |

The historical OpenForma 0.4.8 Linux workspace and standalone clients both
reported `0.1.0`. Keep those artifacts pinned by digest in the [audit baseline](https://github.com/Mapped-Assembly/FormaRust/issues/108#issuecomment-7779812318).
For new packages, `scripts/package_demo.py` records `python_client.version`,
`openforma_version` and the wheel SHA-256 in the bundle manifest. The bootstrap
verifies the digest and installs the exact client and OpenForma pair offline.

Run `python -I -m forma_client.authoring --check` using the intended interpreter
before starting a workspace. The check reports the expected, installed and
imported versions and checks native authoring imports. Failure leaves the
project untouched. Create a fresh environment using the matching bundle if
versions disagree. Keep the existing workspace and installed environment intact.

Test the wheel metadata and mismatched installation with
`python scripts/check-client-wheels.py /path/to/openforma-0.4.8-py3-none-any.whl`.
For a matching pair, set `FORMA_SERVICE_BIN` to the absolute service binary
path and run `python -m unittest discover -s tests -p test_workspace.py -v`
from the repository in the installed authoring environment. Both workspace
tests must run with native dependencies. Keep the [OpenForma installed release check](https://github.com/Mapped-Assembly/OpenForma/issues/119)
and offline restart acceptance separate.

## Install and start

Tested on Linux x86_64, Debian 13, Python 3.12. The minimum adapter Python is 3.11 (OpenForma requirement). Supported preview: `openforma==0.4.3+assetjobs.1`, `formacad==0.2.5`, CadQuery 2.8.0 and cadquery-ocp 7.9.3.1.1. OpenForma's new API is in [PR #103](https://github.com/Mapped-Assembly/OpenForma/pull/103); the released 0.4.3 does not contain it. The preview is not published to PyPI. Install its pinned source archive directly, or install a wheel built from that commit:

```sh
python3 -m venv .venv
.venv/bin/pip install 'https://github.com/Mapped-Assembly/OpenForma/archive/f8eb4751bf34f507223ad4146de57e5e7e9a7f78.zip' 'cadquery==2.8.0' 'cadquery-ocp==7.9.3.1.1'
.venv/bin/pip install /path/to/forma_rust_client-0.1.0+openforma.0.4.3.local.assetjobs.1-py3-none-any.whl
.venv/bin/python -I -m forma_client.authoring --check
forma-service serve --data-dir ./scene-data \
  --openforma-python "$PWD/.venv/bin/python" \
  --asset-workspace ./forma-workspace --authoring-timeout 300
```

Use the service's printed loopback endpoint. Add `--allow-origin` for a browser client. Both worker options and a durable data directory are required when enabling authoring. Build the client wheel from this PR using `python -m pip wheel --no-deps ./python -w dist`; a distribution can ship that wheel and the service binary. Runtime requires neither an OpenForma nor OI development checkout, and never uses repository-only agent scripts. Installation requires the native wheels above; no additional optional OpenForma provider/render/physics extras are needed for this declarative path.

Without worker options, #9's queue/poll/cancel mode is preserved. With options, capabilities report `executor_available: true` (worker configured), `supported_inputs: ["forma.solid-asset/1"]` and `prompt_provider_available: false`. A missing interpreter/package/version becomes a failed job with diagnostics; configured does not guarantee the dependencies are healthy.

## Generate and edit

Read `fixtures/authoring/table.json`: a complete OpenForma declaration of a tabletop and four legs using existing box/add operations. This file is input data, not hardcoded adapter behavior. The schema accepts 1–128 existing OpenForma box/cylinder add/cut operations, with an initial add. Source lengths/positions are mm, right handed, Z up. The manifest explicitly preserves those coordinates; converting to scene metres/Y up belongs to #11.

```python
import json
from pathlib import Path
from forma_client import Client

client = Client("http://127.0.0.1:8001")  # use the reported endpoint
specification = json.loads(Path("table.json").read_text())
request = {
    "job_version": "1", "job_id": "generate-table-001",
    "scene_id": "room-table", "expected_scene_revision": 0,
    "scope": {"kind": "insert", "instance_id": "new-table"},
    "request": {"operation": "generate", "input": {
        "kind": "declarative", "specification": specification,
    }},
}
client.submit_job(request)
print(client.job("generate-table-001"))  # poll until succeeded, failed or cancelled
```

A successful job returns the stable asset ID, exact integer vN, workspace-relative manifest path and SHA-256 of that manifest. Resolve it under the configured workspace. The manifest includes authoritative STEP and derived STL/tree paths, each file's bytes/hash, measured bounds/volume, units/frame, source declaration/compiler, package versions, job provenance, diagnostics and any base-version pin. Generation IDs are deterministic UUIDs derived from the job ID; a preexisting identity causes recovery-required rather than overwriting it.

To edit, copy the pinned version's full `specification.json`, change the intended operation, and submit a **new job ID** with `request.operation: edit`, `request.base: {asset_id, version}`, and `scope: {kind: replace, instance_ids: [...]}`. The adapter verifies the selected base's files before reserving the next version. It never reads implicit `latest`. The reference table test changes only the tabletop X dimension from 1200 to 1600 mm; the new STEP has that actual width, and every v0 byte remains unchanged.

Requests currently require a full replacement declaration, not a free-form CAD patch. Natural-language prompts fail with `PROVIDER_UNAVAILABLE`; there is no configured LLM provider, no hidden prompt-to-table fallback and no LLM-dependent success claim. Agents can use the same declarative input interface.

## Lifecycle, failure and cancellation

A single worker claims queued work through the same persist-before-dispatch transition boundary as other job operations. It starts the chosen Python with `-I -m forma_client.authoring`, so the installed module is used rather than a checkout/PYTHONPATH. Source JSON goes through stdin; no caller command, source code or file path is executed. The bridge calls OpenForma's installed authoring API. stdout/stderr capture is bounded and drained; success/error responses are validated against the Rust contract.

Queued/running jobs can be cancelled. Rust records cancellation first, then requests termination of its worker subprocess. Cancellation wins over late results at the final durable transition. SIGINT/SIGTERM shutdown also stops and reaps the current worker. Timeout (1–3600 seconds, default 300) terminates the worker and records `AUTHORING_TIMEOUT`. Forced termination or a crash may leave a reserved/incomplete version, or a fully authored but unreferenced result. It is never auto-applied or overwritten; inspect it explicitly before a new attempt. OS/kernel delays can prevent immediate termination. #15 owns broader artifact cleanup/recovery.

Successful results have `application: pending`. Generation/editing does **not** automatically add or replace scene assets. Use the explicit [asset publication API](asset-publication.md) to validate and commit the result (#11). Scene conflicts do not cause authoring to rerun, and cancelled output cannot enter scene state through this adapter.

Errors include `INPUT_INVALID`, `PROVIDER_UNAVAILABLE`, `DEPENDENCY_MISSING`, `DEPENDENCY_VERSION`, `ARTIFACT_IO`, `RECOVERY_REQUIRED`, `AUTHORING_FAILED`, `AUTHORING_TIMEOUT` and `ADAPTER_PROTOCOL`. Native CAD errors remain errors; no analytic, mesh-only or visual substitute is used.

## Validation evidence

The installed wheel was imported from site-packages outside the OpenForma checkout. Real Rust → isolated installed Python → OpenForma → formacad/OCCT tests verified:

- Table generation v0, 1200→1600 mm tabletop edit v1, increased native volume, identical v0 file hashes, exact base/provenance and pending application.
- Identical completed-job retries and service restarts retain the exact result without creating v2.
- Invalid schema, unavailable prompt provider, absent base, missing interpreter, missing OpenForma package and failed native boolean map to terminal errors.
- Running cancellation remains cancelled across shutdown/restart without a result.

Run with the supported packages installed:

```sh
cargo test --workspace --locked
cargo build --locked
FORMA_OPENFORMA_PYTHON="$PWD/.venv/bin/python" .venv/bin/python -m unittest discover -s tests -v
```

The default lightweight tests skip the real CAD suite when `FORMA_OPENFORMA_PYTHON` is absent. The dedicated `Installed OpenForma adapter` CI job installs the pinned upstream archive and always enables those tests. The upstream API additionally tests actual STEP import, invalid declarations, corrupted base detection and incomplete failed versions. LLM-dependent tests: none (provider explicitly unavailable).

## Opt in to the Rust solid compiler during migration

For the paired #175 development branches, build
[forma-solid](forma-solid.md) and use OpenForma's
[feature/175-rust-cad-assets branch](https://github.com/Mapped-Assembly/OpenForma/tree/feature/175-rust-cad-assets).
The isolated worker below needs the migration build of OpenForma 0.4.9
with backend selection. The published 0.4.9 alone lacks that API.
Keep this environment separate from the legacy authoring extra.
The example assumes the two checkouts are siblings and starts at
the FormaRust repository root.

```bash
cargo build --locked -p forma-core --bin forma-solid
python -m venv .venv-rust-worker
source .venv-rust-worker/bin/activate
python -m pip install 'pydantic>=2.12,<3'
python -m pip install --no-deps ../OpenForma ./python
export PATH="$PWD/target/debug:$PATH"
export FORMA_CAD_BACKEND=rust
python -I -m forma_client.authoring --check
python tests/test_rust_worker.py -v
```

Start the service with the same environment and pass this interpreter
to `--openforma-python`. Backend selection belongs to the host. No job
can select an executable. The existing default still checks the legacy
OpenForma pin and CadQuery. A missing binary, incompatible OpenForma
build or unsupported operation never switches from Rust to OCCT.
This setup covers declarative solid authoring only. It does not enable
STEP inspection, simulation or full OpenForma functionality in this
minimal environment. Distribution pins and installers are unchanged.
