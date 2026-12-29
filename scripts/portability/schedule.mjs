// Replay the same clock and controls with and without persistence interruptions.
import assert from "node:assert/strict";
import {readFileSync} from "node:fs";
import {compareInventory} from "./inventory-hosts.mjs";

const workload = process.argv[2];
assert.ok(["mill","warehouse"].includes(workload));
const mill = workload === "mill";
const project = JSON.parse(readFileSync("fixtures/factory/"+workload+".json"));
const job = id => project.jobs.find(j=>j.id===id);
const resource = mill ? "Loom" : "Forklift";
if (mill) job("fold").resource = resource;
// A rush order competes with the original for the same tool and stock.
const rush = structuredClone(job(mill ? "cut" : "move-express"));
rush.id = "rush-"+workload;
rush.priority = 10;
project.jobs.push(rush);
const shifts = {[resource]:[[0,6],[10,80]]};
if (!mill) shifts.Dispatch = [[0,18],[22,80]];
const open = {open:{project,shifts}};
const advance = (id,expected_revision,max_ticks,inputs=[],target=80) =>
  ({advance:{id,expected_revision,max_ticks,inputs,target}});
const cancel = {id:"stop",tick:8,expected_revision:0,change:{op:"cancel",job:rush.id}};

async function exercise(host,reopen,make) {
  const trace = [];
  async function inspect() {
    const reply=await host.send("inspect");
    assert.ok(reply.ok);
    return reply.state;
  }
  async function step(request,code) {
    const before=await inspect();
    const result=await host.send(request);
    const after=await inspect();
    if (code) {
      assert.equal(result.error?.code,code);
      assert.deepEqual(after,before);
    } else {
      assert.ok(result.ok,JSON.stringify(result.error));
      assert.deepEqual(result.state,after);
    }
    trace.push({request,result,after});
    return result;
  }
  assert.ok((await host.send(open)).ok);
  const first=advance("pause",0,7);
  const held=await step(first);
  assert.equal(held.receipt.remaining,73);
  assert.deepEqual(held.state.paused,[rush.id]);
  assert.ok(held.state.pending.includes(mill?"cut":"move-express"));
  assert.ok(held.state.running[rush.id].locks.length);
  if (mill) {
    assert.deepEqual(held.state.completed,["receipt"]);
    assert.ok(held.state.pending.includes("fold"));
  } else {
    assert.deepEqual(held.state.receipts.filter(r=>r.tick===4 && r.event==="completed")
      .map(r=>r.job),["receive-express","receive-north"]);
    assert.ok(held.state.running["receive-west"]);
  }
  if (reopen) await host.restart();
  assert.deepEqual(await inspect(),held.state);
  assert.deepEqual(await step(first),held);
  await step(advance("pause",0,6),"CONFLICT");
  await step(advance("stale",0,1),"REVISION");
  await step(advance("rollback",1,1,[],6),"TIME");
  await step(advance("overbudget",1,1,[{...cancel,tick:9}]),"TIME");
  await step(advance("invalid",1,0),"LIMIT");
  const stop=advance("cancel",1,1,[cancel,cancel]);
  if (host.abortNextWrite) {
    await host.abortNextWrite();
    await assert.rejects(host.send(stop),/Inventory write aborted/);
    await host.restart();
    assert.deepEqual(await inspect(),held.state);
  }
  const cancelled=await step(stop);
  assert.deepEqual(cancelled.state.running,{});
  assert.equal(cancelled.state.input_revision,1);
  if (reopen) await host.restart();
  assert.deepEqual(await step(stop),cancelled);
  await step(advance("repeat",2,1,[{...cancel,id:"stop2",tick:9,expected_revision:1}]),"CANCEL");
  const resumed=await step(advance("reopen",2,2));
  assert.deepEqual(Object.keys(resumed.state.running),[mill?"cut":"move-express"]);
  const boundary=await step(advance("progress",3,8));
  if (!mill) assert.deepEqual(boundary.state.paused,["ship-express"]);
  if (reopen) await host.restart();
  const finish=advance("finish",4,62);
  const final=await step(finish);
  assert.equal(final.state.status,"cancelled");
  const events=final.state.ledger.history.events;
  assert.equal(events.length,project.jobs.length-1);
  assert.equal(new Set(events.map(e=>e.operation)).size,events.length);
  assert.ok(!events.some(e=>e.operation===rush.id));
  assert.deepEqual(await step(finish),final);
  const retry=await step(stop);
  assert.deepEqual(retry.receipt,cancelled.receipt);
  assert.deepEqual(retry.state,final.state);
  // Identical job history with one delivery of all elapsed time, no restart.
  const once=await make("once");
  assert.ok((await once.send(open)).ok);
  const one=await once.send(advance("all",0,80,[cancel]));
  const {revision,...single}=one.state;
  assert.equal(revision,1);
  assert.deepEqual({...single,revision:5},final.state);

  // Vary the policy independently of input array order and the rush job's ID.
  const variant=structuredClone(open);
  const plan=variant.open;
  plan.project.jobs.reverse();
  const alternate=plan.project.jobs.find(j=>j.id===rush.id);
  alternate.id="priority-replacement";
  alternate.priority=12;
  plan.shifts[resource]=[[1,80]];
  if (mill) {
    plan.project.resources.Loom=2;
    plan.project.jobs.find(j=>j.id==="receipt").arrival=1;
  } else {
    plan.project.resources.Inbound=1;
    plan.project.jobs.find(j=>j.id==="receive-west").arrival=1;
  }
  const changed=await make("variant");
  assert.ok((await changed.send(variant)).ok);
  const request=advance("variant",0,80,[{...cancel,change:{op:"cancel",job:alternate.id}}]);
  const result=await changed.send(request);
  assert.ok(result.ok,JSON.stringify(result.error));
  const after=(await changed.send("inspect")).state;
  assert.deepEqual(after,result.state);
  assert.equal(after.completed.length,project.jobs.length-1);
  const starts=after.receipts.filter(r=>r.event==="started");
  const start=id=>starts.find(r=>r.job===id).tick;
  if (mill) {
    assert.equal(start("fold"),4);
    assert.equal(start("cut"),8);
  } else {
    assert.equal(start("receive-north"),4);
    assert.equal(start("receive-west"),8);
  }
  trace.unshift({request,result,after});
  return trace;
}

async function race(first,second) {
  assert.ok((await first.send(open)).ok);
  const results=await Promise.all([first.send(advance("a",0,7)),second.send(advance("b",0,7))]);
  assert.equal(results.filter(r=>r.ok).length,1);
  assert.equal(results.find(r=>!r.ok).error.code,"REVISION");
  const winner=results.find(r=>r.ok);
  await second.restart();
  assert.deepEqual((await second.send("inspect")).state,winner.state);
  return winner.receipt.id;
}

await compareInventory(exercise,race,"schedule");
