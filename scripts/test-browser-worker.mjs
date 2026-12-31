/** Exercise the worker clock without a real-time dependency or a WASM build. */
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {test} from 'node:test';
import {runInNewContext} from 'node:vm';

const source = readFileSync(new URL('../bindings/browser/worker.js', import.meta.url), 'utf8')
  .replace(/^import .*$/gm, '');

async function load({fault = false, boundedPreviews = false, finish = 52, failAt, receiptAt, reports} = {}) {
  let now = 0, status = 'ready', ticks = 0, nextId = 0;
  const timers = new Map(), messages = [], receipts = [];
  const calls = {advance: 0, snapshot: 0, frame: 0, dispose: 0};
  const runtime = {
    model: {}, engineVersion: 'test',
    start() {
      if (!['ready', 'paused'].includes(status)) throw Error('Cannot start');
      status = 'running';
    },
    pause() { if (status === 'running') status = 'paused'; },
    cancel() { status = 'cancelled'; },
    advance(seconds) {
      calls.advance++;
      if (status !== 'running') return;
      if (fault || ticks === failAt) {
        status = 'faulted';
        throw Error('physics fault');
      }
      ticks += Math.round(seconds * 1000);
      if (ticks === receiptAt) receipts.push({ticks});
      if (ticks >= finish) {
        receipts.push({ticks});
        status = 'completed';
      }
    },
    snapshot() { calls.snapshot++; return {status, ticks, receipts: [...receipts], ...reports?.(ticks)}; },
    frame() { calls.frame++; return {ticks}; },
    dispose() { calls.dispose++; },
  };
  const self = {postMessage: value => messages.push(value), close() {}};
  runInNewContext(source, {
    self, openRuntime: async () => runtime, performance: {now: () => now},
    setInterval(callback, ms) {
      assert.equal(ms, 4);
      const id = nextId++;
      timers.set(id, callback);
      return id;
    },
    clearInterval: id => timers.delete(id),
  });
  const previewPort = boundedPreviews ? {close() { this.onmessage = null; }} : undefined;
  const acknowledge = data => previewPort.onmessage({data});
  const send = command => self.onmessage({data: {command,previewPort:command==='load'?previewPort:undefined}});
  function step(ms) {
    for (let i = 0; i < ms; i += 4) {
      now += 4;
      for (const callback of [...timers.values()]) callback();
    }
  }
  function idle() {
    const before = {...calls, messages: messages.length};
    step(1000);
    assert.deepEqual({...calls, messages: messages.length}, before);
    assert.equal(timers.size, 0);
  }
  await send('load');
  return {send, acknowledge, step, idle, messages, timers, calls};
}

test('ready and paused clocks sleep, resumed ticks and receipts match continuous execution', async () => {
  const w = await load();
  assert.equal(w.messages[0].snapshot.status, 'ready');
  assert.equal(w.messages[0].engineVersion, 'test');
  w.idle();
  await w.send('start');
  await w.send('start');
  assert.equal(w.timers.size, 1);
  w.step(20);
  await w.send('pause');
  await w.send('pause');
  assert.equal(w.messages.at(-1).snapshot.status, 'paused');
  assert.equal(w.messages.at(-1).frame.ticks, 20);
  w.idle();
  await w.send('start');
  w.step(40);
  w.idle();
  const control = await load();
  await control.send('start');
  control.step(60);
  control.idle();
  const final = w.messages.at(-1).snapshot;
  assert.deepEqual(final, {status: 'completed', ticks: 52, receipts: [{ticks: 52}]});
  assert.deepEqual(final, control.messages.at(-1).snapshot);
  assert.equal(w.messages.filter(m => m.snapshot?.status === 'completed').length, 1);
});

test('cancel and dispose stop an active clock before the next frame', async () => {
  for (const command of ['cancel', 'dispose']) {
    const w = await load();
    await w.send('start');
    w.step(4);
    await w.send(command);
    if (command === 'cancel') assert.equal(w.messages.at(-1).snapshot.status, 'cancelled');
    else assert.equal(w.calls.dispose, 1);
    w.idle();
  }
});

test('a thrown fault sends its final snapshot and error immediately', async () => {
  const w = await load({fault: true});
  await w.send('start');
  w.step(4);
  assert.equal(w.messages.at(-2).snapshot.status, 'faulted');
  assert.match(w.messages.at(-1).error, /physics fault/);
  w.idle();
});

test('slow host skips only replaceable frames, never receipts or completion', async () => {
  const w = await load({boundedPreviews:true, receiptAt:60, finish:120});
  await w.send('start');
  w.step(40);
  const first = w.messages.at(-1);
  assert.equal(first.frame.ticks,20);
  assert.ok(first.preview);
  w.step(20);
  assert.deepEqual(w.messages.at(-1).snapshot.receipts,[{ticks:60}]);
  w.acknowledge(first.preview);
  w.step(20);
  const second = w.messages.at(-1);
  assert.equal(second.frame.ticks,80);
  w.acknowledge(first.preview);
  w.step(20);
  assert.equal(w.messages.at(-1),second);
  w.step(20);
  assert.deepEqual(w.messages.at(-1).snapshot.receipts,[{ticks:60},{ticks:120}]);
  assert.equal(w.messages.at(-1).snapshot.status,'completed');
  w.idle();
});

test('pause, cancellation and faults bypass outstanding previews', async () => {
  const w = await load({boundedPreviews:true});
  await w.send('start');
  w.step(40);
  await w.send('pause');
  assert.equal(w.messages.at(-1).snapshot.ticks,40);
  await w.send('cancel');
  assert.equal(w.messages.at(-1).snapshot.status,'cancelled');
  const broken = await load({boundedPreviews:true, failAt:40});
  await broken.send('start');
  broken.step(44);
  assert.equal(broken.messages.at(-2).snapshot.status,'faulted');
  assert.match(broken.messages.at(-1).error,/physics fault/);
  broken.idle();
});

test('changing clocks and travel do not hide ledger events or lane faults', async () => {
  const w = await load({boundedPreviews:true, finish:160, reports:t=>({
    factory:{tick:t, ledger:{events:t>=60?[{tick:60}]:[]}},
    machines:{first:{time_s:t/1000,status:t<80?'running':'faulted'}},
    truck_dispatch:{travel_mm:t,events:t>=100?[{phase:'held'}]:[]},
  })});
  await w.send('start');
  w.step(140);
  assert.deepEqual(w.messages.slice(2).map(m=>m.snapshot.ticks),[20,60,80,100]);
  assert.equal(w.messages.at(-1).snapshot.truck_dispatch.travel_mm,100);
  assert.equal(w.messages.at(-1).snapshot.factory.tick,100);
});
