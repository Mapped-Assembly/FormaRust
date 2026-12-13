# P7 embodied session playback

Download the **so101-playback** artifact from the Goose workflow, extract it and open
`index.html` in a WebGL2 browser. Drag to orbit, play or scrub the samples, or select
any tool call to jump to its result. Calls sharing the same simulation instant keep
their original order. The outcome and footer summarize the entire attempt.

The example is P5.6 A/5108. The SO-101 lifted the target 57.3 mm and retained it
for 0.606 s. Its inference allocation ran out before placement. The final grasp
does not satisfy the independent goal. This is an archived failure.

## Reproduce from the FormaRust checkout

Use Python 3.12, Node 22 and a fresh output directory. No provider key is used.

```bash
git clone https://github.com/Mapped-Assembly/OpenIndustries.git ../oi
git -C ../oi checkout --detach 913e87c1904422943eefc66c38aff8325384f48b
npm ci --ignore-scripts --prefix ../oi
python -m pip install mujoco==3.3.7 Pillow playwright
python -m playwright install --with-deps chromium --only-shell
python scripts/prepare-embodied-p56.py /tmp/p7-prepared
python scripts/test-embodied-playback.py /tmp/p7-prepared
python scripts/export-embodied-playback.py evidence/embodied-p5.6/live-A/5108 \
  /tmp/p7-prepared/A/5108/fixture ../oi /tmp/playback --gif
```

Omit `--gif` to skip Chromium. To use an existing Chromium set `CHROMIUM_PATH`.
The exporter applies measured joints and free-body poses to the pinned MJCF using
forward kinematics. OpenIndustries renders the resulting transforms. No physics
steps, interpolated poses or provider calls are added. The GIF samples roughly
every 100 ms, includes action boundaries and holds the last frame for one second.
`gif-frames.json` maps each frame to a zero-based sample, revision and duration.

## Evidence and limits

The authoritative record stays in the trial directory. The session contains the
objective, observations, tool arguments and results, final state and reported usage.
The exporter checks its digest, fixture hashes, identity, scenario and goal. It
runs the independent evaluator again and requires agreement with the saved score.
`summary.json` joins results with seed, source and model identifiers, guard faults,
recovery evidence, timing, tokens and estimated cost. Replay status comes from
the saved replay check. For interrupted attempts the cohort monitor supplies
elapsed time. Incomplete usage means reported tokens and estimated cost may
exclude requests. Simulation time excludes provider delays.

The CI mock uses the live Goose state machine against a native gantry. It checks
observation feedback, motion, usage and denial at the request limit. This tests
the provider contract independently of the archived SO-101 results.

For a newly authorized benchmark use the existing `scripts/run-embodied-p5.py`
with a fresh output path, frozen `--prepared-suite`, passing `--feasibility`
evidence, `OPENAI_API_KEY`, `FORMA_REASONING_MODEL=gpt-5.5`, explicit
`--allow-live-inference`, positive `--allocation-usd` and
`--budget-at-request-boundary`. The estimate cannot guarantee a hard billing cap.
For a complete trial from this runner pass its seed directory and its own
`fixture` directory to the exporter. Keep the parent manifest and summary.
Live runs remain outside CI and require separate authorization (#73).
