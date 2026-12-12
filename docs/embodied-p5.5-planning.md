# P5.5 bounded motion planning

The interactive native operation `plan_trajectory` and browser method
`planTrajectory(goal)` take the same revision-bound goal as P5.4. Goose
exposes `plan_trajectory` and `execute_planned_step`. Planning never sends
controls to the live engine. Executing a step consumes one ordinary action
and the observation identity. Observe again before planning the next step.

The shared Rust planner validates the requested action and solves Cartesian
endpoints with the existing IK path. It tests the direct move first. For a
fully parameterized action it can also try turns and parallel offsets toward
the declared limits. It uses up to seven candidates, three legs per candidate
and 30,000 total physics steps. P5.4 limits still apply per leg. Each route
begins with an independent copy of the same integration state. Its legs share
the evolving scratch physics and scheduler, including persistent grasp state.

A clean direct motion wins immediately. Otherwise completed routes without
contact changes rank ahead of those with changes, then fewer physics steps
win, with stable generation order breaking ties. Faults, lost grasps,
timeouts, incomplete telemetry and exhausted simulations cannot authorize
a step. Contact changes require review, including possible support contacts.
Only `plan_found` supplies a revision-bound `next_action`. Dispatch only this
first action, using a fresh request ID. Re-observe and search again from
measured state. No suffix carries execution authority.

This limited joint-space search can miss feasible paths. The Cartesian goal
constrains the endpoint. The search does not enforce a Cartesian path or
continuous clearance. Contact intent, physical grasp stability and autonomous
task completion require separate evaluation.

After building both bindings and preparing the P5.4 fixtures, run
`node scripts/validate-planning.mjs /tmp/trajectory target/debug/forma-service`.
This credential-free regression gives the planner the unobstructed and blocked
goals without waypoints, verifies the live state is unchanged by search, then
dispatches one leg per observation until the measured endpoint is reached.
It saves the plans, observations and receipts in the experiment directory.

The matched trajectory tests also compare the planner's direct candidate
with the standalone forecast for held objects, a carried payload striking
an obstacle and an exhausted preview. These tests still execute the
original direct trial so a successful detour cannot hide a regression.
The `trajectory-plans` CI artifact contains the two-host traces and these
candidate reports. The Linux Goose job saves a separate
`goose-planning-replay` artifact with the Cartesian tool session and its
independent replay comparison. Both jobs use the real simulation without
provider inference.
