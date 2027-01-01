# CI coverage and duplicate runs

The comparison point for [#419](https://github.com/Mapped-Assembly/FormaRust/issues/419) is
[`dev` at 08b1e49](https://github.com/Mapped-Assembly/FormaRust/tree/08b1e492906108d00dfca9b682bfb2398aa9d7da/.github/workflows).
That revision has 21 workflows, 33 jobs before matrix expansion and 352 steps, including
75 uploads. The rollout adds three read-only overlap checks and evidence checks.
The original workflow definitions remain available at that commit.
All PR checks still run on the merge candidate, including PR-only jobs and steps.

## Which runs can supersede one another?

| Event | Scheduling |
|---|---|
| First PR attempt | A workflow shares a group only with its own PR number. A newer invocation cancels obsolete work. Different PRs, including forks with identical branch names, have separate groups. |
| First feature push with a matching PR to dev | The push can skip its own duplicate `validate`, `physics` or `authoring` job before it starts. The corresponding PR job must already be running. |
| Direct push with no active match, changed merge tree or unavailable evidence | The push runs independently. Unlinked pushes proceed without waiting for a PR to open. |
| Default branch, dev, main, protected ref, release/*, tag, manual dispatch, schedule or rerun | No duplicate suppression. The existing release synchronization lock remains in place. |

The read-only probe runs on the feature push. It compares the checked-out commit
and tree with a single in-progress first PR attempt of the same workflow created
within 120 seconds after the push run. If the push already links one matching PR
to dev and the first lookup returns zero active runs, the probe refreshes that
metadata once after 10 seconds. It never retries a test or accepts a queued job.
The source repository, branch, head SHA, PR number, target and base SHA must
agree. The live merge must have the exact
ordered parents and the same Git tree as the push. The probe checks the current
dev tip separately because the PR can still report an old base after another
change lands. It then checks that the corresponding PR job is actually running.
Missing, ambiguous or stale data keeps both jobs scheduled. A skipped or failed
probe cannot suppress an acceptance job.

On a match, the probe logs the PR run ID. Only the redundant push job is
skipped. No cross-event cancellation is requested. A successful probe or push
workflow is scheduling information only. Inspect the PR jobs and evidence for
the merge candidate. A cancelled or failed PR has no passing substitute.
Offline resume still requires a successful physics producer and runs in a clean
VM. No rollout step writes to the Actions API or imports a test verdict.

For an uncoalesced comparison, set the repository variable `FORMA_CI_FULL=true`
before triggering new runs. This isolates run IDs, disables the probes and keeps the
new evidence checks. Reruns are also isolated. For rollback, revert the rollout
commit and retain any newer acceptance additions. Do not replace workflows that
have since gained new coverage with historical files.

## Inventory and actual coverage

[baseline.json](../scripts/ci/baseline.json) records events, branch and path filters,
job names, dependencies, OS, matrix dimensions, profiles, fixtures, controls,
step descriptions and expected artifacts. Each workflow has a digest covering
the complete YAML, including unnamed commands and conditions. A matrix job's
status uses the listed name plus the matrix values. The inventory describes
what should run. Use job results and artifacts to establish what actually ran.

- [projects.json](../scripts/ci/projects.json) pins 55 project IDs and 126 invalid
  inputs after [#416](https://github.com/Mapped-Assembly/FormaRust/pull/416).
  The [build-tree suite](https://github.com/Mapped-Assembly/FormaRust/actions/runs/53080281948)
  and [installed Linux suite](https://github.com/Mapped-Assembly/FormaRust/actions/runs/53080282084)
  cover the same cases. The Linux job joins all six groups and checks production
  resume evidence for both the bracket and freight orders. Changes to either
  the manifest or its validator trigger installed qualification.
  Each producer checks its own completed report against that manifest and its
  own revision. Duplicate IDs, changed verdicts, missing controls and broken
  native, headless WASM or Three.js comparisons fail. Keep the original verifiers
  for diagnostics, byte checks and negative-control behavior. Compare any future
  shards only after merging and checking for duplicate evidence. A failed gate
  preserves the diagnostic uploads and blocks release staging.
- [physics.json](../scripts/ci/physics.json) pins 13 trajectory IDs and 21 V3 replay IDs.
  The original first-parent diff and [sparse inputs](ci-checkout.md) still select
  replay. The `execution-coverage` artifact ties run, attempt and tested revision
  to the native and WASM summaries. A PR that exits the replay step early records
  `not-selected`, a push records `push`, and `selected` requires both verified
  replay summaries. Missing evidence never proves execution. Failure logs and
  the existing diagnostic uploads remain available. A receipt with
  `verified: false` reports missing or invalid evidence and fails the job.

Run the contract tests from the repository root with Python 3.11+, Node 20+,
Git and Bash. The JavaScript test evaluates the workflow expressions with
GitHub's parser. The Python tests exercise actual Git path selection and
negative controls without launching a duplicate simulation.

```bash
python -m pip install PyYAML==6.0.3
npm ci --prefix scripts/ci --ignore-scripts --no-audit --no-fund
python scripts/ci/inventory.py
python -m unittest discover -s scripts/ci -v
node scripts/ci/test_scheduler.mjs
```

When a workflow changes, review the trigger, OS, command and evidence differences.
Update the scope annotations in `inventory.py` for new jobs. Regenerate with
`python scripts/ci/inventory.py --write` and review the JSON diff before committing.
If the strict CAD dependency audit flags a new or changed reference, inspect
the matched lines and update only their reviewed roles and fingerprints in
`fixtures/cad175/dependencies.json`. Run the checks with
`python -m unittest discover -s tests -p test_cad_migration.py`.
For new project families, verify both full producer reports, add cases, expected
outcomes and rejection IDs explicitly and update the count tests. Never infer
expected coverage from a partial candidate report. Keep runtime checks enabled
when changing the scheduling policy.

## Measure a revision

Use an authenticated read-only GitHub CLI and a full PR **head** SHA. The
snapshot is optional and lets a reviewer repeat the calculation offline.

```bash
head_sha=$(gh pr view 417 --repo Mapped-Assembly/FormaRust --json headRefOid --jq .headRefOid)
python scripts/ci/timings.py "$head_sha" --save-snapshot /tmp/forma-actions.json > /tmp/forma-timings.json
python scripts/ci/timings.py "$head_sha" --snapshot /tmp/forma-actions.json
```

The collector reads paginated run and job data for both push and PR events,
including earlier attempts. Check warnings and run IDs before comparing.
A head used for several branches or PRs includes every matching run.
Elapsed time runs from the first creation to the last update per event.
Queue time sums creation-to-start across jobs, so parallel waits overlap.
The longest dependency chain uses active job seconds along `needs` edges
and the slowest matrix leg. First failure uses the earliest observed failure
completion, even on a later successful retry. In a cancelled job, steps after
the interruption still count toward runner time and appear in the diagnostics.
They cannot turn cancellation cleanup into a first failure. Phase durations are estimates
by step name. Mixed steps count once. Runner seconds are unweighted.

The [#417 historical example](../scripts/ci/timing-example.json) totals 17,013
runner seconds across both events. Its PR finished in 2,991 seconds. The
4,784 push seconds include setup and unique work. Measure savings on matched
revisions, including failures and queue time, before reporting an improvement.
