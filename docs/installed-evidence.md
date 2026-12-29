# Review and reproduce the installed reference projects

Open `FormaRust-Evidence.html` directly in Chromium with networking off.
The **Recorded replay** label means the measurements and final decisions
were made earlier by the installed Rust service. No engine, server, project
directory or Python process is needed to review the file.

Pick a project, two trials and an entity. Inspect the time and label of the
last recorded sample beside each value. The transfer plot includes the
declared start. All later markers are observations. The assembly plot
samples action boundaries and the proof pull. The moisture plot shows daily
storage. The cursor moves across the whole chart in four seconds at 1×.
Changing speed, frame rate or camera only affects presentation. Seeking
never advances the solver, issues a command or credits a delivery.

## What to compare

| Project | Paired intervention | Where to look |
| --- | --- | --- |
| Carton transfer | Compare the open path with a jam on lane 2 or 9. Switch to clearing, a miss or an interruption. | Select the affected carton. Compare support, release, recovery, dock proof and inventory history. Dispatch in this fixture is virtual. |
| Locator assembly | Compare both seated stops with the right socket empty under the same proof load. | Inspect the blank and each stop. The loose part remains in the scene. The verdict applies to the complete locator. Inspect the accepted load band and measured error range. |
| Moisture retention | Compare the open bed with the nominal cover, then exclude rain or transmit all rain and evaporation. | Inspect the medium, daily inputs, changes in storage, losses and conservation residuals. Weather, cover parameters and the 20 L decision threshold are illustrative. There is no field calibration. |

A successful evidence check includes failed and unresolved trials. The
nine transfer runs should give 84 verified transfers, four failures and
two unresolved transfers across 90 attempts. The locator should fail
with the empty socket. For the seven-day synthetic moisture study the
nominal gain is about 46.53 L. Excluding rain with 80% evaporation
transmission gives a loss of about 13.65 L. Full transmission of both
flows gives no difference.

## Reproduce headlessly

Use the matching Linux x86-64 workspace archive from **Workspace distribution
and MCP**, Python 3.12 and the packaged MuJoCo 4.1.0 runtime. Set `BUNDLE` to
the absolute installed directory reported by `forma install`, or unpack the
matching workspace archive and use its `forma-demo` directory. No checkout or
installed browser is needed for these commands. Choose a fresh output path.

```sh
set -eu
OUT="$PWD/reference-run"
SERVICE="$BUNDLE/bin/forma-service"
python3.12 -I -S "$BUNDLE/scripts/run-reference-projects.py" "$OUT"
"$SERVICE" eco-verify < "$OUT/retention/retention.json"
"$SERVICE" live html --replay "$OUT/recording.json" "$(cat "$OUT/recording.sha256")" "$OUT/FormaRust-Evidence.html" > "$OUT/export.json"
```

The driver uses the installed manifest, fixtures and existing headless
controllers to run all three projects. It checks the executable, solver,
scripts and fixture digests before starting. It keeps original reports
alongside failed controls. Transfer trials rerun the same machine on two
intervention lanes. The locator controller replays the ordered commands
and challenges incomplete, fabricated and stale observations. EcoIR
recomputes the paired study and rejects an edited failure verdict.
The Python driver organizes data for comparison. All decisions come
from the Rust runtime.

The second command compares every result against a fresh computation
under the supplied request. Independently compare that request with the
pinned scene and document before accepting a study. A different physical
condition requires a new run on a host with the appropriate solver.
Reopening the replay cannot change the original inventory or evidence.

## Artifact contents and verification boundary

The `installed-reference-evidence` artifact contains the following files.

- `physical/` holds inputs, receipts, recovery feedback, per-carton rows,
  rejected configurations, native reports and solver benchmarks.
- `assembly/` holds both complete sessions, fixture inputs, reports and
  the comparison in `verification.json`.
- `retention/` holds the paired request, results and rejection trace.
- `project/` contains the reference drivers, source fixtures and build
  manifest for review. Use the matching workspace artifact for binaries.
- `recording.json` and `recording.sha256` bind the displayed evidence.
  `export.json` records the Rust revision, service fingerprint, file digest
  and capabilities. `browser.json` records the offline playback matrix.
- `FormaRust-Evidence.html` is the portable comparison. Its JSON download
  returns the original recording bytes, including full-precision samples.

The Rust HTML target accepts a bounded, data-only `forma.recording/1` file
plus a digest from the trusted run. It checks executable identity, project,
trial and entity identities, comparison sets and ordered samples. It refuses
to overwrite an existing output. Exporting one committed recording twice
must produce identical bytes. Separate runs can differ in wall and solver
timings. A digest detects a substitution under a trusted pin. It cannot
authenticate an arbitrary replacement of both the recording and its pin,
or a rewritten HTML viewer. Use a trusted build and its logs for provenance.

CI runs the installed checks after shutting down the workspace and MCP.
It copies only the HTML into a fresh directory for offline Chromium, checks
all 102 entity and trial combinations against the recording, and compares
both panels during and after playback in front and isometric views at 15
and 60 fps, at 1× and 8×. A controlled browser clock and draw counts verify
that the frame-rate controls change the drawing schedule.
The browser must reject altered embedded data and export the original bytes.
