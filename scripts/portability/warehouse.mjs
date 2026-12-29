// Reuse the actual inbound manifests and order destinations from the scheduler fixture.
import assert from "node:assert/strict";
import {readFileSync} from "node:fs";
import {compareInventory} from "./inventory-hosts.mjs";

const project = JSON.parse(readFileSync("fixtures/factory/warehouse.json"));
const arrivals = project.jobs.filter(j=>j.action.kind==="receive").map(j=>j.action);
const [north, express, west] = arrivals;
const open = {open:{
  schema_id:"forma.inventory/1",account:"bay",capacity:2,initial:[],
  machines:["inbound","forklift","picker","outbound"],tools:[],
  warehouse:{dock:"dock",receiving_slots:1,dispatch_per_tick:1},
}};
const store = lot => ({kind:"store",lot});
const reserve = (lot,quantity=8) => ({
  kind:"reserve",lot,amount:{material:"housing",unit:"piece",quantity},
});
const ship = (lot,reservation) => ({
  kind:"dispatch",reservation,shipment:"shipment/"+lot,
  destination:project.jobs.find(j=>j.action.kind==="dispatch" && j.action.id===lot).action.destination,
});
const command = (operation,expected_revision,action,tick=10,owner="outbound") =>
  ({apply:{operation,expected_revision,owner,tick,action}});

function audit(state) {
  const {locations,receiving,stored} = state.warehouse;
  const at = station => Object.values(locations).filter(l=>l.at===station).length;
  assert.equal(at("dock"),receiving);
  assert.equal(at("bay"),stored);
  assert.ok(receiving<=1 && stored<=2);
  assert.deepEqual(Object.keys(locations).sort(),Object.keys(state.lots).sort());
  assert.equal(state.revision,state.receipts.length);
  // Account for each identity exactly once, including stock still on the dock.
  const active = {};
  const shipments = new Set();
  const expectedLocations = {};
  let received = 0, shipped = 0;
  for (const {action} of state.history.events) {
    if (action.kind==="receive") {
      assert.equal(active[action.entity.id],undefined);
      assert.deepEqual(action,arrivals.find(a=>a.delivery===action.delivery));
      active[action.entity.id]=action.entity.components[0];
      received+=active[action.entity.id].quantity;
      expectedLocations[action.entity.id]={at:"dock"};
    } else if (action.kind==="transfer") {
      assert.equal(expectedLocations[action.id].at,"dock");
      assert.equal(action.to,"bay");
      expectedLocations[action.id]={at:"bay"};
    } else if (action.kind==="dispatch") {
      assert.ok(active[action.id]);
      assert.equal(action.reason,"shipment");
      assert.ok(!shipments.has(action.id));
      assert.equal(expectedLocations[action.id].at,"bay");
      assert.equal(action.destination,ship(action.id,"").destination);
      shipped+=active[action.id].quantity;
      delete expectedLocations[action.id];
      shipments.add(action.id);
      delete active[action.id];
    }
  }
  assert.deepEqual(state.lots,active);
  assert.deepEqual(locations,expectedLocations);
  assert.equal(Object.values(active).reduce((total,lot)=>total+lot.quantity,0)+shipped,received);
  return shipped;
}

async function exercise(host,reopen) {
  const trace = [];
  const inspect = async () => {
    const result = await host.send("inspect");
    assert.ok(result.ok);
    audit(result.state);
    return result.state;
  };
  async function restart() {
    if (!reopen) return;
    const before = await inspect();
    await host.restart();
    assert.deepEqual(await inspect(),before);
  }
  async function step(request,code) {
    const before = await inspect();
    const result = await host.send(request);
    const after = await inspect();
    if (code) {
      assert.equal(result.ok,false);
      assert.equal(result.error.code,code,JSON.stringify(request));
      assert.deepEqual(after,before);
    } else {
      assert.equal(result.ok,true,JSON.stringify(result));
      if (request.preview) assert.deepEqual(after,before);
      else assert.deepEqual(after,result.state);
    }
    trace.push({request,result,after});
    return result;
  }
  assert.ok((await host.send(open)).ok);
  const receive = command("receive-n",0,north,10,"inbound");
  await step({preview:receive.apply});
  const inbound = await step(receive);
  await step(command("receive-e",1,express),"DOCK_FULL");
  await step(command("claim",1,reserve("north")),"NOT_STORED");
  await restart();
  assert.deepEqual((await step(receive)).receipt,inbound.receipt);
  await step(command("move-n",1,store("north"),10,"forklift"));
  await step(command("redeliver",2,{...express,delivery:north.delivery}),"DUPLICATE_ID");
  await step(command("receive-e",2,express,10,"inbound"));
  await step(command("move-e",3,store("express"),10,"forklift"));
  await step(command("receive-w",4,west,10,"inbound"));
  await step(command("move-w",5,store("west")),"CAPACITY");
  await step(command("partial",5,reserve("north",4)));
  await step(command("short",6,ship("north","partial")),"PARTIAL_HOLD");
  await step(command("cancel",6,{kind:"release",reservation:"partial"}));
  await step(command("hold-n",7,reserve("north")));
  await step(command("hold-e",8,reserve("express")));
  const dispatch = command("send-n",9,ship("north","hold-n"));
  await step(command("steal",9,dispatch.apply.action,10,"picker"),"OWNER");
  await step(command("invalid",9,{...dispatch.apply.action,destination:""}),"IDENTITY");
  await step({preview:dispatch.apply});
  if (host.abortNextWrite) {
    const before = await inspect();
    await host.abortNextWrite();
    await assert.rejects(host.send(dispatch),/Inventory write aborted/);
    await host.restart();
    assert.deepEqual(await inspect(),before);
  }
  const sent = await step(dispatch);
  assert.equal(sent.state.warehouse.stored,1);
  await restart();
  assert.deepEqual((await step(dispatch)).receipt,sent.receipt);
  await step(command("send-n",9,{...dispatch.apply.action,destination:"other"}),"CONFLICT");
  await step(command("again",10,dispatch.apply.action),"NOT_RESERVED");
  await step(command("send-e",10,ship("express","hold-e")),"DISPATCH_LIMIT");
  await step(command("move-w",10,store("west"),10,"forklift"));
  await step(command("send-e",11,{...ship("express","hold-e"),shipment:"shipment/north"},11),"DUPLICATE_ID");
  await step(command("send-e",11,ship("express","hold-e"),11));
  await step(command("hold-w",12,reserve("west"),11));
  await step(command("send-w",13,ship("west","hold-w"),10),"TIME");
  await step(command("send-w",13,ship("west","hold-w"),11),"DISPATCH_LIMIT");
  const final = await step(command("send-w",13,ship("west","hold-w"),12));
  await restart();
  assert.equal(audit(final.state),24);
  assert.equal(final.state.revision,14);
  assert.deepEqual(final.state.lots,{});
  assert.deepEqual(final.state.reservations,{});
  assert.deepEqual((await step(receive)).state,final.state);
  await step(command("reissue",14,{...north,delivery:"fresh"},12),"DUPLICATE_ID");
  return trace;
}

async function race(a,b) {
  assert.ok((await a.send(open)).ok);
  const requests = [command("north",0,north,10,"inbound"),command("express",0,express,10,"forklift")];
  const results = await Promise.all([a.send(requests[0]),b.send(requests[1])]);
  assert.equal(results.filter(r=>r.ok).length,1);
  const loser = results.findIndex(r=>!r.ok);
  assert.equal(results[loser].error.code,"REVISION");
  const retry = await b.send({apply:{...requests[loser].apply,expected_revision:1}});
  assert.equal(retry.error.code,"DOCK_FULL");
  await b.restart();
  const {state} = await b.send("inspect");
  assert.deepEqual(state,results[1-loser].state);
  assert.equal(state.warehouse.receiving,1);
  return state.receipts[0].command.operation;
}

await compareInventory(exercise, race);
