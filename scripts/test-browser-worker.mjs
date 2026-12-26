/** Exercise the worker clock without a real-time dependency or a WASM build. */
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {test} from 'node:test';
import {runInNewContext} from 'node:vm';

const source = readFileSync(new URL('../bindings/browser/worker.js', import.meta.url), 'utf8')
  .replace("import {openRuntime} from './index.js';", '');

async function load({fault = false} = {}) {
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
      if (fault) {
        status = 'faulted';
        throw Error('physics fault');
      }
      ticks += Math.round(seconds * 1000);
      if (ticks >= 52) {
        receipts.push({ticks});
        status = 'completed';
      }
    },
    snapshot() { calls.snapshot++; return {status, ticks, receipts: [...receipts]}; },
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
  const send = command => self.onmessage({data: {command}});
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
  return {send, step, idle, messages, timers, calls};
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
