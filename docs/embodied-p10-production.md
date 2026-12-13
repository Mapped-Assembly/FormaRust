# P10 production from a finished-product goal

P10 adds serial production planning to forma-core and connects it to a simulated
gantry. There are three ways to use it.

## Plan a job from a capability catalog

```sh
cargo run --locked -p forma-service -- plan-production < fixtures/production/brackets.json
```

The [bracket order](../fixtures/production/brackets.json) asks for two finished
brackets. The shortest route assembles a jig from a plate and bushing, uses it
twice to drill two blanks, then fastens one bolt per blank. Removing the drill
press makes this order unreachable. This fixture demonstrates resource planning
only. There is no drilling simulation.

The planner searches forward from inventory by breadth first search. Each edge
is one batch on an available machine. Inputs are consumed, tools must still
be available after reserving those inputs, and outputs enter the projected
inventory. All quantities are positive integers. The catalog author defines
units and yields. The planner does not derive material properties or validate
mass conservation across unlike units. Goal quantities must match exactly,
and unrelated inventory may remain. Operation IDs break ties deterministically.

The returned route is advisory. Only the first batch has an expected inventory
for reconciliation. Call again with measured stock after execution. The other
outcomes are complete, unreachable and search_limit. The latter means the
distinct-state budget was reached before a conclusion.

## Assemble a modular weight

Build with the native library setup from the [Linux Goose workflow](../.github/workflows/goose-spike.yml)
and MuJoCo 3.3.7. Use a new output directory per order.

```sh
cargo build --locked --release -p forma-service --features mujoco
python scripts/run-production.py target/release/forma-service /tmp/weight-75 --grams 75 --seed 10001
```

The adapter reuses the P8 load plate scene. It reads masses and dimensions from
the authored model. Contact pairs and measured body positions determine which
pieces remain loose and which form a supported stack. The planning goal is the
requested mass in grams. Each available block contributes one possible transfer.
No ordered list of parts is supplied.

The controller implements a pick-and-place primitive for this gantry. It uses
measured centers and heights, previews each Cartesian movement in the native
runtime, checks contact changes, and requires bilateral grip during transport.
After release the observed inventory must agree with the first batch prediction.
Unexpected contacts, failed grasps or mismatched stock stop the job. Recovery
from those failures and automatic discovery of new machine primitives remain open.

The scorer ignores the proposed route. It checks lift and retention, release,
support, centering, unused stock, withdrawal, half a second of rest and the
measured force on the plate within 0.02 N of the expected load. Native replay
checks the original commands and observations. A failed order exits nonzero
and keeps the report and compressed session.

[Recorded orders](../evidence/embodied-p10/orders.json) used the deterministic
controller with no model calls. The 25 g and 50 g orders on seed 10002 selected
different single blocks. The 75 g order on seed 10001 used both. A 40 g request
on seed 10002 was unreachable and issued no motion or gripper commands.
The assembly is gravity-supported and has no permanent joint.

## Let Goose choose the operations

For an authorized paid run, build live_reasoning from this branch and set
OPENAI_API_KEY and FORMA_REASONING_MODEL=gpt-5.5. Append
`--agent spikes/goose/target/debug/live_reasoning --usd-per-case AMOUNT`
to the physical command with a fresh directory. The allocation is checked
between provider requests and the last request may exceed it.

This selects --production-session. Goose receives the objective and the
existing scoped physical tools. It can submit a hypothetical resource model
through plan_production after observing the scene. The tool uses the same
Rust planner with a 512-state maximum. It grants no authority to move or
modify stock. Goose chooses its actions without access to the deterministic
controller's route. This mode has not been benchmarked with a live provider.
