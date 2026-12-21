# P1.1 modular shelter

This fixture tests a scale, open-ended rigid shelter on a prepared foundation. Two fixed robot stations push separate prefabricated side frames into place and drive captive sliding hold-down bars across their feet. An overhead carriage feeds a preassembled pitched roof into the two retaining channels. The three stations withdraw before a separate jack pushes up on the ridge. Each module and both bars exist at reset. Contact and friction transfer the loads.

## Run

Use the MuJoCo 4.1.0 native build and dynamic library environment in [the P1 instructions](../../docs/physical-sandboxes.md). From the repository root, supply fresh output directories.

```sh
python scripts/servo_assembly.py target/release/forma-service fixtures/assembly /tmp/single-cell --seed 0
python scripts/check_servo_assembly.py target/release/forma-service fixtures/assembly /tmp/assembly
```

Inspect report.json for the action order, body membership, contact forces and replay result. Each session.json.gz contains the planning requests, native commands and sampled responses. The suite expects two successes and a rejected run with a contact pair excluded by check.json. The fault leaves the bar visible and able to travel. A position-only check could miss the defect.

## Contract

- cell.xml defines the bodies, passive joints, actuator geometry and contacts in SI units.
- cell.json maps each opening unit to an existing body. Each axis has a maximum stroke in mm and rate in mm/s. Capabilities declare a machine, axis, stroke, unit inputs and one unit output. The catalog is unordered.
- Each during or after guard is either [geometry, geometry, minimum newtons] or [observation, inclusive minimum, inclusive maximum]. Both stroke and withdrawal must succeed before the adapter transfers the input body identities to the output.
- The common Rust plan-production planner receives opaque identifiers, stock, capabilities and a goal. The adapter executes the first proposed operation, verifies its receipts and replans. A fresh native replay checks reproducibility.

The proof requires at least 19 N at the jack and 5 N at each of the two roof channels and two foundation bars simultaneously for 0.5 simulated seconds, followed by release and position checks. These are simulation regression thresholds. They provide no structural certification. The model assumes aligned parts, rigid subassemblies, ideal linear drives and a fixed base. It does not test ground penetration, flexible fabric, mobile manipulation or autonomous discovery of stroke parameters.
