# Live P8 execution protocol

- Source: merged P8 on `dev`, exact commit and executable hashes in `freeze.json`.
- Model: GPT-5.5; canonical MuJoCo 3.3.7 native service and unchanged Goose agent.
- Holdout: seeds 8201 and 8202, selection, counterweight, assembly, handoff,
  and team_stack; ten live attempts, paired with ten privileged references.
- Before inference: documented locked builds and credential-free development
  evaluation/replay passed 4/4. Holdout fixtures and public objectives were
  generated and hashed before the first paid request.
- User approved $2 per case ($20 nominal total), including explained final-request
  overshoot. This is a between-request estimated allocation, not a hard billing
  cap. Both roles share the case allocation and runtime. Missing usage is not free.
- Invocation uses `run-embodied-p8.py --split holdout --agent ... --usd-per-case 2`.
  `execute-embodied-p8-live.py` calls that unchanged runner, checks the frozen inputs
  before each live case, and delivers completed-row notifications through a FIFO.
  It stops on runner errors for investigation; scored agent failures continue.
- No retries, policy changes, physical threshold changes or scripted advice to
  the agent. Private rubrics are used only by host-side independent scoring.
- All recorded tool results, observations, trajectories, provider usage, and
  available conversations are retained. Private model reasoning not returned by
  the provider is unavailable; planning analysis uses observable calls and results.
- The P8 runner independently scores and natively replays each completed session.
  Offline analysis repeats scoring; playback applies recorded poses without
  resimulating or inventing successful trajectories.
- Existing evidence is preserved. New large text recordings are gzip-compressed
  with deterministic timestamps and hashed. Evidence is scanned for the configured
  credential and credential patterns before publication.
- Wall times are observed on a shared WSL host. Offline test compilation and
  playback rendering overlapped some live requests; these are not isolated
  inference-latency measurements.

## Continuation after trial 4

8201/handoff hit a physical penetration guard (3.731950469 mm against 3 mm).
The native service withheld final feedback. The canonical runner saved the
session, successfully replayed it and scored it as a failure, then dereferenced
the unavailable final state while collecting simulated time. The operational
wrapper stopped. No paid request was interrupted and usage was retained.

`interrupted-summary.json` preserves that exact summary. The host-only
`continue-embodied-p8-live.py` executes only the six pending live cases and their
references using the unchanged P8 runner's execution, replay and scoring
functions. It retains missing final feedback explicitly and uses the last
recorded timestamp only as a separately labeled metric. The error row is not
retried or promoted to a success. All source/executable/fixture hashes are
rechecked. No agent, native runtime, threshold or fixture change is made.

## Offline reproduction

From the repository root, with the documented Python/MuJoCo environment:

```sh
python scripts/analyze-embodied-p8-live.py evidence/embodied-p8/live
python scripts/report-embodied-p8-live.py
```

The analyzer re-scores compressed sessions and checks equality with the saved
independent evaluation. Native replay was performed by the canonical P8 runner;
its per-case results are in `holdout/summary.json`. To regenerate a player/GIF,
pass `--playback 8202-team_stack --oi /path/to/pinned/OpenIndustries` to the
analyzer, with Pillow, Playwright and Chromium installed. The exact OI revision
is recorded in the report. Rendering reads measured states and uses no inference.

The execution and continuation wrappers require a caller-supplied FIFO, with a
reader consuming one JSON row after each live trial. A blocked FIFO pauses
between cases; it does not interrupt a live request. The continuation consumes
only pending rows and refuses an existing paid-attempt stdout file.
