# Physical entity history

Use one `forma_core::lifecycle::Ledger` per simulation run. This is an opt-in contract for physical inventory. Existing editor commands, physics adapters and standalone HTML files are unchanged. A host adopting it should use the Rust ledger as the only writer for the inventory it covers.

## Audit a run

```sh
cargo run --locked -p forma-service -- audit-lifecycle < fixtures/lifecycle-mill.json
```

The [mill example](../fixtures/lifecycle-mill.json) is a synthetic trace with nine operations. The carton and roll leave inside the pallet at revision 8. The mill sends 100,000 mg of trim for recycling at revision 9. Only 4,000 mm of film remains active. Removing the remainder from the observation causes the command to fail with `MISSING_ENTITY`. Removing it from the process outputs causes `BALANCE` instead.

The command accepts a versioned `history` and complete final `observed` inventory. On success it returns the accepted history, current `active` locations and an `entities` index. Each entry records its creation revision, optional retirement revision and direct contents. Revision zero refers to the opening manifest. Other revisions address `history.events[revision - 1]`. Inspect the retirement event of a shipped roll to find the carrier load and destination. Follow its creation event to the contributing inputs. Mixed batches preserve all potential input lots for each output. They do not establish an exact allocation between individual lots.

## Run live

1. Create a ledger from a trusted opening manifest or restore it with `Ledger::replay`. Save the accepted history together with the host's run checkpoint. Replaying validates every event and reconstructs the indexes.
2. Submit an `Event` to `apply` after the host has validated the effect. Use the current revision, a stable operation key and a nondecreasing tick. An identical retry returns the original revision. A rejected command leaves the ledger unchanged. Store only one copy of each accepted event.
3. Compare the complete physical observation with `verify` after each inventory change. Include hidden and packed items with their direct parent. A mismatch should stop the host for reconciliation. Verification does not roll back a physical action. A final audit alone cannot detect a transient discrepancy between observations.
4. Read `active()` for placement and `lineage(id)` for contributing identities, including nested contents after shipment. Display culling, mesh pooling and level of detail never consume stock.

The WASM binding exposes `audit_lifecycle(input)` and `new Lifecycle(history)`. The latter accepts JSON text and exposes `apply(event)`, `verify(observed)`, `lineage(id)` and `snapshot()`. The revision returned by `apply` is a BigInt. Preserve JSON integers losslessly when processing snapshots in JavaScript. Pass the snapshot's history back to the constructor for restart.

## Boundaries

- A delivery admits one fresh ID per unique inbound manifest line. The host authenticates the opening manifest, deliveries, process permissions and destinations.
- A transformation consumes whole, unpacked entities at one station. It must return the same total for each material and unit, including scrap and partial stock. Supported units are pieces, milligrams and millimeters. Use a conserved basis across the entire operation. There is no implicit conversion or yield model.
- Pack and unpack preserve IDs. Only a root can move or leave, taking all its contents. Dispatched IDs cannot be reused. Opening a carton requires unpacking it from its pallet first.
- Transfers check the recorded station, destination, mechanism and evidence reference. The host must verify that evidence against the physical execution before submission. The sample uses a scripted reference. A successful audit alone proves neither a continuous trajectory nor contact.
- This contract covers provenance and balances. Reservation, capacity, durable transactional storage and host-specific execution gates remain separate work under [#114](https://github.com/Mapped-Assembly/FormaRust/issues/114). Exporters under [#118](https://github.com/Mapped-Assembly/FormaRust/issues/118) can carry the history and observations alongside trajectory evidence.
