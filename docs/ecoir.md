# EcoIR v1: existing environmental models in the Rust core

`forma-core::eco::Document` owns the versioned environmental contract, validation,
and deterministic batch evaluation. The models include the original Faux Cap
daily tank budget, a conservative tracer and a paired moisture-retention study
for #124 P4. The Python client maps inputs and calls the Rust service.

## Ownership and scope

| Component | Responsibility |
| --- | --- |
| `forma-core::eco` | Strict `forma.eco/1` input, physical validation, time evolution, conservation and `forma.eco-result/1` output |
| Existing scene authority | Geometry, asset versions, scene identity and revision |
| `forma-service` | CLI and `POST /v1/eco/evaluate`, using the same core |
| `forma_client.eco` | Authoring/import only; no environmental stepping |
| Existing OpenForma fluidics | Native network connectivity, nominal flow and pressure-budget validation before source-study import |
| Consumers | Display returned time series, assumptions and explicit source evidence |

These are **derived batch evaluations**, not persistent live environmental state
or equipment commands. A scene-bound request resolves the currently loaded scene,
validates its exact revision, and evaluates while holding its authority lock. It
never creates another scene store, changes geometry, or claims to actuate pumps.
Results include their complete input document and scene pin. Persisting committed
live environmental state, equipment coupling and dashboard/MCP-specific UI remain
follow-up work; they must reuse this core rather than implement another solver.

The native CLI, HTTP service and `evaluateEco` in the physics-free advisory
WASM module use the same Rust evaluator. The portability suite compares
results and rejection cases in the native service, Node and offline Chromium.

## Contract and numerical semantics

Inputs reject unknown fields, unsupported schema/model/unit choices, nonfinite or
negative physical quantities, duplicate/unresolved IDs, invalid fractions, stale
scene references, missing forcing days, and excessive work. Units are encoded in
field names; tracer `mass_unit` must explicitly be `kg`. Version 1 accepts complete
one-day steps only, without interpolation or implicit weather defaults. Limits:
128 regions/beds, 512 tracer exchanges, 32 scenarios, and 100,000 work cells.

### Water budget

The source model's daily order is preserved:

1. Capture roof rain and add explicit external supply.
2. Spill water above tank capacity.
3. Apply fractional storage loss.
4. Calculate each bed's same-day net demand from `max(0, ETo × Kc − effective rain) × area`.
5. Divide by irrigation efficiency, cap by declared branch flow × irrigation minutes.
6. Share available tank inventory proportionally among eligible requests.
7. Record withdrawal, irrigation loss, unmet demand, delivery-window versus storage
   shortages, ending storage and balance residual.

Direct bed rainfall remains separate from roof collection. There is no soil-water
memory. Flow is prescribed, not solved hydraulically. Every bed's growing-medium
XZ area is checked against its pinned scene asset. Tank/catchment design metrics,
source scene SHA-256 and native network checks are preserved by `import_water_study`;
callers using lower-level `water_document` supply reviewed design assumptions and
nominal rates explicitly. Direct service calls do not claim native fluidic validation.

### Paired moisture retention

The [reference study](../fixtures/eco/retention.json) uses one horizontal
growing medium in the [Faux Cap scene](../fixtures/eco/scene.json). Rust
resolves its instance, asset version and source digest against the pinned
scene revision. A 1.1 × 3.9 m footprint and 0.22 m depth give 943.8 L of bulk
medium. Assumed porosity of 0.45 and field capacity of 0.28 by volume give
424.71 L saturation and 264.264 L field capacity. The cover is a surface
boundary specified by two transmission fractions. There is no second bed
or independent weather trace to tune.

Each arm starts with 255 L. Across seven days it receives 47.19 L gross rain
and 34 L of irrigation beneath the cover. For the control, both fractions
are one. The same Rust step applies to each arm in this order.

1. Multiply rain depth in mm by area in m² to get litres. Count excluded rain
   as an outflow and add transmitted rain and irrigation to yesterday's storage.
2. Spill above saturation. Drain the specified daily fraction of water above
   field capacity, here 0.5.
3. Multiply potential evaporation by area, cover evaporation transmission and
   `min(1, remaining storage / field capacity)`. Limit the loss to available
   water. Carry the new storage into the next day.
4. Check starting storage plus gross rain and irrigation against ending storage
   plus excluded rain, overflow, drainage and evaporation. Recheck cumulative
   totals after each day. With the assumed density of 1 kg/L the mass and
   volume balances have the same numerical value.

The reported gain is covered minus uncovered ending storage. An independent
check compares this with total avoided losses. A gain of at least 20 L passes
the illustrative target. The target never enters the water equation.

| Rain transmission | Evaporation transmission | End water | Gain over open bed | Verdict |
| ---: | ---: | ---: | ---: | --- |
| 100% | 45% | 246.23 L | +46.53 L | Pass |
| 100% | 20% | 260.95 L | +61.25 L | Pass |
| 100% | 80% | 217.19 L | +17.49 L | Fail |
| 0% | 80% | 186.05 L | −13.65 L | Fail |
| 100% | 100% | 199.70 L | 0.00 L | Fail |

The nominal cover saves 69.76 L of evaporation, but the wetter medium drains
23.23 L more. Excluding all rain can reverse the benefit. These synthetic
sensitivity cases have no assigned probabilities. Weather, delivery, porosity,
drainage, evaporation response and transmission need independent measurements
before predicting a field result. The model assumes no plants, capillary rise,
lateral flow or recirculation. It resolves neither subsurface gradients nor
intraday rainfall intensity. The separate tank budget still has no soil memory.

#### Reproduction and evidence checks

From the repository root, with a native Rust toolchain installed, run the
paired study and verify the complete result.

```sh
cargo test --locked -p forma-core --test eco --test retention
cargo build --locked -p forma-service
python3 - <<'PYTHON' | target/debug/forma-service eco-verify
import json
import subprocess
from pathlib import Path
root = Path("fixtures/eco")
request = {key: json.loads((root / name).read_text())
           for key, name in [("document", "retention.json"), ("scene", "scene.json")]}
result = json.loads(subprocess.check_output(
    ["target/debug/forma-service", "eco-evaluate"], input=json.dumps(request), text=True))
print(json.dumps({"request": request, "result": result}))
PYTHON
```

The shared execution workflow retains `moisture-retention-evidence`, including
the paired request and native result in `retention.json` and the tested Git
revision in `provenance.json`. Run `forma-service eco-verify < retention.json`
to recompute and check every field. A verified record can include failed
trials. Verification checks reproducibility under the supplied inputs. For an
independent audit, compare the request to the trusted fixture and scene at the
tested revision first. Altering both the request and its recomputed result
would constitute a different experiment.

### Conservative tracer

All exchanges read beginning-of-day inventories and apply simultaneously. Incoming
mass cannot travel through a second edge during the same day. The outgoing fractions
for each inventory cannot exceed one in any scenario. Offsite export and captured
waste remain explicit inventories so the entire ledger conserves mass. Transfer
fractions are discrete daily fractions, not continuous decay constants. Water
volumes in the old prototype are provenance, not a groundwater-flow solution.

Rust uses f64; the water reference used Decimal. Comparisons and conservation use
absolute tolerance `1e-9` plus relative tolerance `1e-12`. Source shortage detection
retains its `1e-8 L` threshold. Full original trajectories are checked within those
tolerances, not claimed bit-identical across Decimal and binary floating point.

## Run existing fixtures

From the repository root:

```bash
cargo build --locked -p forma-service
python3 - <<'PY' | target/debug/forma-service eco-evaluate
import json
from pathlib import Path
root = Path('fixtures/eco')
print(json.dumps({'document': json.loads((root/'water.json').read_text()),
                  'scene': json.loads((root/'scene.json').read_text())}))
PY
```

For the tracer fixture, use `tracer.json` and `scene: None` in that envelope.
No OpenForma installation is needed to run either canonical fixture.

For the HTTP client, start `target/debug/forma-service serve --port 0`, use the
reported endpoint, and install the client with `python -m pip install ./python`:

```python
import json
from pathlib import Path
from forma_client import Client

client = Client('http://127.0.0.1:REPORTED_PORT')
root = Path('fixtures/eco')
client.load_snapshot(json.loads((root/'scene.json').read_text()))
result = client.evaluate_eco(json.loads((root/'water.json').read_text()))
print(result['scenarios'][0]['summary'])
```

To import the original project declaration (requires OpenForma's fluidics package):

```python
from pathlib import Path
from forma_client import Client
from scripts.import_water_study import import_water_study

document, scene = import_water_study(
    Path('/path/to/openai-hackday/spaces/faux-cap/v1/water-loop/scenarios.json'))
client = Client('http://127.0.0.1:REPORTED_PORT')
client.load_snapshot(scene)
result = client.evaluate_eco(document)
```

Existing project calculators are retained at their source as reference evidence;
new integrations should use the Rust endpoint. This change does not silently edit
or delete code in the independent `openai-hackday` repository.

## Regression provenance

- Water source: [openai-hackday e40e028](https://github.com/isayahc/openai-hackday/tree/e40e028f39f28bacf881fc6263b1dcdd3c50e3a4/spaces/faux-cap/v1/water-loop).
  `water-reference.json` and `scene.json` are verbatim saved source files.
  `water.json` maps the source parameters and native nominal branch rates, without
  calculating replacement expectations.
- Tracer source: saved `ecoir_example.zip`, SHA-256
  `2a10e222a03fd328d83b2904a993502735d0dbc00662c3d27e29589ab5a4f580`.
  `tracer-reference.csv` is the original saved output. `tracer.json` maps its input
  graph and retains unused region metadata in provenance.
- Rust tests compare every scenario/day/bed water field and every tracer mass in
  the original CSV. Additional tests preserve analytical shortage, refill,
  overflow, delivery-bottleneck, direct-rain and storage-loss cases, conservation,
  determinism, invalid inputs, stale bindings, and an unseen tracer topology.
- Python integration tests exercise both models through the actual CLI and HTTP
  service, confirm equal responses and unchanged scene state, and test stale
  revisions, authoring adapters and structured errors.
- The existing Faux Cap scene contains optional normalized `color_rgb` asset fields.
  Core snapshots now preserve and validate those fields so the actual scene can
  load unchanged. No geometry/color stripping is used to make fixtures pass.

## Deliberate limitations

No calibrated crop yield, soil retention, infiltration, drainage, heat/humidity
balance, weather forecasting, hydraulic pressure/flow solve, wind/sand protection,
treatment kinetics or physical-trial validation is claimed. Inputs and results
remain explicitly synthetic. [OpenForma #113](https://github.com/Mapped-Assembly/OpenForma/issues/113)
tracks the larger environmental scope; this implements its reusable first models,
not every proposed greenhouse capability.
