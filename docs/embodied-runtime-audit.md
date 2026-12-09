# P1 — Embodied runtime capability audit

Tracks [epic #52](https://github.com/Mapped-Assembly/FormaRust/issues/52). Evidence baseline: FormaRust dev after PR #53 (merge commit 158fddc6093bb710c5f0a68652bc5e8c3741c61e); NYCRoboGarden main tree dc72fe733c354471a6cd2d0308ec618598564456. This is an audit and proposed integration contract, not a runtime implementation or successful benchmark.

## NYCRoboGarden: what to retain and retire

| Evidence | Finding | Disposition |
| --- | --- | --- |
| [garden_patrol.py:146–172](https://github.com/isayahc/NYCRoboGarden/blob/main/simulation/garden_patrol.py#L146-L172) | Elliptical route; reset data and assign qpos/time each pose; forward kinematics, not physical locomotion | Retain geometry and visual reference only |
| [farm_mission.py:12–57](https://github.com/isayahc/NYCRoboGarden/blob/main/simulation/farm_mission.py#L12-L57) | Fixed stops, dwell and scan amplitudes; completion from clock | Retain mission objective as benchmark, not procedure |
| [harvest_mission.py:33–80](https://github.com/isayahc/NYCRoboGarden/blob/main/simulation/harvest_mission.py#L33-L80) | Time-selected phases and precomputed bed-specific waypoints | Replace with agent action selection |
| [harvest_mission.py:95–110](https://github.com/isayahc/NYCRoboGarden/blob/main/simulation/harvest_mission.py#L95-L110) | Position-only damped IK with bounded iterations and joint clipping | Reference for generic IK on scratch model data; never mutate live qpos for motion |
| [harvest_mission.py:112–145](https://github.com/isayahc/NYCRoboGarden/blob/main/simulation/harvest_mission.py#L112-L145) | Direct arm qpos and produce mocap positions; grasp/release scheduled by time | Reject as physical evidence; require contact-based transport and independent evaluation |
| [server.py:55–115](https://github.com/isayahc/NYCRoboGarden/blob/main/simulation/server.py#L55-L115) | One server clock and read-only pose stream, but results derived from scripted completion | Retain single-owner/read-only display pattern; not mission runtime |

No NYCRoboGarden files need modification for this epic.

## FormaRust capability inventory

| Existing owner | Reuse | Gap |
| --- | --- | --- |
| [core execution](../crates/forma-core/src/execution.rs) | Physics trait, Feedback, action validation, rate limits, dwell, timeouts, pause/cancel, receipts | Complete nonempty task validated at construction; no incremental dispatch or idle session |
| [core physics](../crates/forma-core/src/physics.rs) | Named scalar hinge/slide position servo binding, unit conversion, native limits, gravity check, verified artifacts | No general Cartesian IK, grasp capability or collision-pair interface |
| [native physics](../crates/forma-service/src/physics.rs) | Private MuJoCo Engine, actual positions, numeric body positions/travel, per-geom normal force, max penetration, joint excursions, fault | CLI creates engine per run and drives task to terminal state; no persistent action session exposed; no TCP pose, orientation, pair contacts or object grasp state in Feedback |
| [WASM binding](../crates/forma-wasm/src/lib.rs) | Same Execution, thin host physics callback, lifecycle and snapshots | No incremental action API |
| [HTTP contract](http.md) | Workspace/session identity, scene revision, structured errors, runtime-owner detach | No robot action endpoint; scene command is not physics command; detach is not execution |
| [browser runtime](browser-runtime.md) | Single runtime and read-only display; verified model inputs | Native 3.3.7 vs browser 4.1.0 MuJoCo; no bitwise parity promise; legacy OF IK not migrated |
| [Goose spike](../spikes/goose/README.md) | Optional provider integration experiment | Tool execution, cancellation, live inference and compatibility not established by merge alone |

Existing tests in [execution.rs](../crates/forma-core/tests/execution.rs) cover uninterrupted dwell, pause/cancel, timeout and bad pins/parameters. They use mock physics, not a live robot benchmark.

## Proposed incremental contract (P2/P3 implementation input)

Extend the existing core Execution authority rather than create a second scheduler or create one new Execution per agent action. Extract shared invocation validation from the existing constructor; preserve upfront validation of scripted tasks. Introduce a separate interactive construction path that pins the same package/configuration and can wait for a request without a preauthored sequence. Keep one Engine and one Execution per runtime epoch. Maintain last actuator controls, feedback, engine clock and receipts across requests. No implicit reset or return to neutral between actions. No unbounded queue.

Proposed lifecycle: waiting_for_action -> running -> waiting_for_action on successful action or recoverable timeout; fatal physics fault -> faulted; cancel -> cancelled. Paused running action resumes unchanged. Existing scripted statuses remain compatible. When waiting, MVP simulation time freezes; document this discrete decision model rather than claim continuous real time. Future continuous hold stepping must use the same authority and physical validation.

Recoverable command rejection never steps physics. A timeout after stepping preserves actual state and reports failure; distinguish this from solver warnings, nonfinite state, penetration/joint-limit violations and clock errors, which are terminal until a trusted recovery/reinitialization. Current tick discards invalid feedback before updating self.feedback: never present prior valid state as the current state after a fault; explicitly mark last-valid versus diagnostic actual observations.

### Identity and concurrency

Bind interactive session to workspace/session identity, runtime owner machine/epoch, immutable model/configuration digest, and initial scene revision/asset pins. Keep a separate monotonically increasing runtime revision reflecting observable physics advancement and lifecycle changes, not scene edit revision. Host assigns session/epoch; agent cannot alter pins or runtime owner. Single writer; each request includes expected runtime revision, unique action ID and typed arguments. Reject stale/busy/unknown/invalid commands without stepping. Exact duplicate ID and payload returns original receipt without re-execution; changed payload with same ID rejects. Bound action and receipt budgets; never silently evict retry history during active epoch. Do not replay uncertain actions after restart. Distinguish request ID from package action definition ID.

### Observation and units

Reuse Feedback as authoritative numeric evidence, not a parallel state store. Extend read-only host observation projection for robot joints, named TCP/site pose, object pose and dimensions, relevant collision pairs/contact forces and gripper state. Unknown/occluded values remain unknown. Local agent scope enforced by host; no goal solution in observation. Derive semantic identity from version-pinned scene/model bindings; don't assume a body name equals an asset ID. Grasp state requires evidence, not gripper command or scripted attachment.

Scene convention is right-handed meters Y-up; native MuJoCo coordinates are model-local (often Z-up), existing numeric body feedback uses mm and joint axes use declared degrees/mm. Explicit frame ID, units, transform and rotation convention required on every spatial observation or command; use existing frame contracts where applicable. Do not silently swap axes or infer a transform. Contact forces N; sim time seconds; native angular values radians before declared-unit conversion. No normalization by guessing.

### Tool feasibility

| Tool | Implementation boundary |
| --- | --- |
| observe | Read-only projection of latest valid physics feedback and pinned model/scene identity |
| inspect_object | Authorized semantic/geometry metadata plus actual observed pose |
| get_capabilities | Discover validated package actions/axis limits and supported tools; no invented capabilities |
| check_reachability | Generic bounded IK on scratch state; report geometric reachability separately from collision-free path |
| move_end_effector | Generic IK/path adapter submits validated servo targets through same Execution; never set live qpos |
| set_gripper | Validated bound servo command; report observed gripper/contact state |
| get_contacts | Extend native/WASM observation boundary with actual pairs and forces |
| capture_image | Optional later host observation; not baseline prerequisite |

Initially expose generic joint-target actions if Cartesian tool not available; do not advertise Cartesian motion until implemented and tested. Do not expose scene editing, arbitrary actuator writes, arbitrary task definition injection, shell or filesystem tools to the embodied agent. Independent evaluator reads actual final geometry/velocity/contact evidence and goal predicate, not agent claims or receipt count.

## Proposed tests before live agent runs

- Preserve existing scripted tests and native/WASM contracts.
- Two dynamically selected actions on the same mock Physics instance: clock and control state continuous, no neutral reset.
- Invalid, stale, duplicate and busy requests never step; exact retry returns original receipt; revision changes only on accepted state transition/physics advance.
- Successful action returns to waiting; recoverable timeout retains physical state; subsequent valid action can proceed; physical fault/cancel forbids further movement.
- Observation units/frame transformations explicitly tested, including Y-up scene vs model-local frame; unknown remains unknown.
- Native SO-101 fixture with actual joint limits, contact grasp, gravity/support and release; independent evaluator cannot be fooled by commanded target or elapsed time.
- Native and WASM use shared core validation; report host/engine version, not numerical equivalence.

## Handoff and unresolved blockers

P2: implement typed observation/capability projection and frame mapping. P3: incremental dispatch, persistent native host and generic motion/gripper tools. P4: connect verified Goose provider and budgeted feedback loop. P5: physical benchmark. P0 still requires actual SDK tool-loop validation; merging its spike did not establish that. No tests executed for this documentation-only audit. No production runtime, main branch or external repository changes.
