# P5.6 physical preflight

Before inference, **12/12 fixtures in A and 12/12 in B** passed the original
full-task independent evaluator and deterministic native replay. Accepted
attempts and binary/agent hashes are pinned in `freeze.json`.

The frozen original P5 bytes were restored with hash verification. The B
derivation checks that only contact-control policy and configuration pins differ.
Layout, geometry, physical guards, actuator limits, simulation configuration,
objectives and evaluation goals remain identical.

The reference is the existing credential-free P5 client. The ordinary reference
passed 11/12 A cases and 10/12 B cases. Its failures on rotated payloads remain
recorded. The existing `--align-yaw 1` reference-only option then passed A/5111,
B/5111 and B/5112. This changes the independent reference approach, not the
fixtures or inference agent. Reference trajectories and scoring goals are never
included in model context.

Two initial reference batches were terminated by an outer 120-second harness
timeout. Seven A and five B complete recordings were independently audited;
the interrupted A/5108 and B/5106 directories have provenance but no complete
session. They receive no feasibility or replay credit. Continuations used new
attempt directories and a longer outer timeout. See `references/interruption.json`.

In total: **27 complete reference recordings**, including **3 physical
failures**, all **27 passing deterministic replay**; **2 interrupted attempts**
without complete recordings. No reference run is an autonomous success.

The failed unaligned A/5111 and B/5111 approaches each hit the unchanged 3 mm
penetration guard (measured 3.044056 mm, payload/table pair). The unaligned
B/5112 closure timed out and applied its opening controls after 1,138 release
steps within the 1,139-step limit. This was not a successful grasp or a terminal
guard fault. All three failed recordings replayed; their aligned replacements
are separate reference attempts, never replacements of autonomous results.

The unchanged evaluator passed its real positive case and all nine adversarial
checks. Workspace, native MuJoCo, Goose and budget-monitor regressions passed.
Separate reporting tests verify that a plan alone, an unobserved executed step,
a protocol failure or a nonzero exit cannot earn the corresponding success credit.
