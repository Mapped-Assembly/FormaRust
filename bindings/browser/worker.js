/** Platform clock and message binding. All simulation decisions execute in Rust. */
import {openRuntime,openLive,validateWorkcell} from './index.js';
import {fork_live} from './pkg/forma_wasm.js';

let runtime, timer, last, sent;
// Only opted-in hosts acknowledge replaceable timer previews. Commands,
// receipts, faults and terminal snapshots never wait for display credit.
let previewPort, sequence = 0, outstanding = 0, lastEvent;
let frozen = false, loading = false, disposed = false;
// Host diagnostics stay outside the Rust checkpoint and inventory clock.
const maxIntervalMs = 100;
let limitedMs = 0, overruns = 0, publishedTick, publishedStatus;

function stop() {
  if (timer !== undefined) clearInterval(timer);
  timer = undefined;
}

// Use the snapshot already needed for display. Avoid serializing
// the full receipt history on every physics tick.
function displaySnapshot() {
  const snapshot = runtime.snapshot();
  if (snapshot.requests) {
    snapshot.frozen = frozen;
    snapshot.clock = {
      owner:runtime.stopPolicy ? 'agent' : frozen ? 'manual' : 'timer',
      limitedMs, overruns,
    };
  }
  return snapshot;
}

// Receipts are append-only. Ignore continuous telemetry, including nested
// clocks, but forward changes to requests, ledgers, machine states and any
// unfamiliar report. Never edit the snapshot itself.
function eventKey(snapshot) {
  const {feedback, clock, tick, ticks, runtime_revision, receipts, ...reports} = snapshot;
  if (reports.factory) reports.factory = {...reports.factory, tick:undefined};
  if (reports.machines) {
    reports.machines = Object.fromEntries(Object.entries(reports.machines)
      .map(([id, lane]) => [id, {...lane, time_s:undefined}]));
  }
  if (reports.truck_dispatch) {
    const truck = {...reports.truck_dispatch};
    for (const key of ['peak_speed_mm_s','peak_wheel_rad_s','max_drift_mm','minimum_deck_n_in_transit',
      'travel_mm','rear_y_mm','peak_steer_deg','peak_yaw_deg','max_track_error_mm','lateral_mm','yaw_deg'])
      delete truck[key];
    reports.truck_dispatch = truck;
  }
  return JSON.stringify([receipts?.length, reports]);
}

function publish(initial = false, now = performance.now(), periodic = false) {
  const snapshot = displaySnapshot();
  if (frozen || snapshot.status !== 'running') stop();
  let preview;
  if (previewPort) {
    const event = eventKey(snapshot);
    if (periodic && snapshot.status === 'running' && event === lastEvent) {
      if (outstanding) {
        sent = now;
        return;
      }
      preview = outstanding = ++sequence;
    }
    lastEvent = event;
  }
  if (snapshot.requests) {
    publishedTick = snapshot.tick;
    publishedStatus = snapshot.status;
  }
  self.postMessage({
    ...(initial ? {cartesian:runtime.cartesian,model: runtime.model, assets:runtime.assets, axes:runtime.axes, pendingProgram:runtime.pendingProgram, engineVersion: runtime.engineVersion} : {}),
    ...(preview ? {preview} : {}),
    snapshot,
    frame: runtime.frame(),
  });
  sent = now;
  if (!frozen && snapshot.status === 'running' && timer === undefined) {
    last = performance.now();
    timer = setInterval(tick, 4);
  }
}

function tick() {
  if (timer === undefined) return;
  const now = performance.now();
  try {
    // Rust accepts a maximum of 100 ms per advance. Disclose any skipped
    // wall time without inventing solver ticks or aging a reservation.
    const elapsed = Math.max(0, now - last);
    if (elapsed > maxIntervalMs) {
      limitedMs += elapsed - maxIntervalMs;
      overruns++;
    }
    runtime.advance(Math.min(elapsed, maxIntervalMs) / 1000);
    last = now;
  } catch (error) {
    stop();
    // The host handles errors separately from frames. Send the Rust fault
    // snapshot first, even when the next display frame is not due yet.
    try {
      self.postMessage({snapshot:displaySnapshot(), frame:runtime.frame()});
    } finally {
      self.postMessage({error: String(error)});
    }
    return;
  }
  if (now - sent >= 1000 / 60) {
    try {
      publish(false, now, true);
    } catch (error) {
      stop();
      self.postMessage({error: String(error)});
    }
  }
}

self.onmessage = async ({data}) => {
  try {
    if (data.command === 'load') {
      if (runtime || loading) throw Error('One runtime per worker');
      previewPort = data.previewPort;
      if (previewPort) previewPort.onmessage = ({data:sequenceNumber}) => {
        if (sequenceNumber === outstanding) outstanding = 0;
      };
      loading = true;
      try {
        const wasm = data.forma ? {module_or_path:data.forma} : undefined;
        const engine = data.mujoco ? {wasmBinary:data.mujoco, locateFile:path => path} : undefined;
        frozen = data.files instanceof Uint8Array;
        if (!frozen && data.taskPath === null && data.files.has('observation.json'))
          await validateWorkcell(data.files, wasm);
        runtime = frozen ? await openLive(data.files, wasm, engine, data.policy) :
          await openRuntime(data.files, data.packagePath, data.taskPath, wasm, undefined, undefined, engine);
      } finally {
        loading = false;
      }
      if (disposed) return runtime.dispose();
      publish(true);
    } else if (data.command === 'htmlGeometry') {
      try {
        if (!frozen) throw Error('Pause before exporting live HTML.');
        self.postMessage({reply:data.id, result:runtime.htmlGeometry()});
      } catch (error) {
        self.postMessage({reply:data.id, rejected:String(error)});
      }
    } else if (data.command === 'asset') {
      try {
        self.postMessage({reply:data.id, result:runtime.asset(data.request)});
      } catch (error) {
        self.postMessage({reply:data.id, rejected:String(error)});
      }
    } else if (data.command === "inventory") {
      try {
        if (!frozen) throw Error("Freeze the workcell before an inventory transaction.");
        if (runtime.stopPolicy && JSON.parse(data.request) !== 'inspect')
          throw Error("Stop the agent before an inventory transaction.");
        self.postMessage({reply:data.id,result:runtime.liveInventory(data.request)});
      } catch (error) {
        self.postMessage({reply:data.id,rejected:String(error)});
      }
    } else if (data.command === 'checkpoint') {
      // The worker is the only clock owner. Freeze between complete ticks,
      // without a scheduler pause/start pair consuming two revisions.
      let result;
      const {op, tick} = data.request;
      if (runtime.stopPolicy && !['sample','stopPolicy','freeze'].includes(op)) {
        self.postMessage({reply:data.id, rejected:'Agent owns the clock. Stop the agent before manual control.'});
        return;
      }
      // Multiple callers can queue work against the same displayed tick.
      // A step publishes its new tick before the next request is handled.
      if ((op === 'sample' || op === 'step') && tick !== publishedTick) {
        self.postMessage({reply:data.id, rejected:'Stale clock tick. Refresh the snapshot before stepping.'});
        return;
      }
      if (frozen && runtime.stopPolicy && data.request.op === 'stopPolicy') {
        result = runtime.stopPolicy();
        runtime.stopPolicy = null;
      } else if (frozen && runtime.stopPolicy && op === 'sample' && publishedStatus === 'running') {
        // Bounded work at a tick boundary. The wall-clock timer stays off.
        runtime.stepLive(10);
      } else if (data.request.op === 'freeze') {
        frozen = true;
      } else if (data.request.op === 'save' || (frozen && !runtime.stopPolicy && data.request.op === 'fork')) {
        try {
          // Keep exactly the bytes the child names as its parent for recovery.
          const parent = runtime.saveLive(data.request.steps);
          result = data.request.op === 'fork'
            ? {parent, child:fork_live(parent, crypto.randomUUID().replaceAll('-', ''))}
            : parent;
          frozen = true;
        } catch (error) {
          last = performance.now();
          self.postMessage({reply:data.id, rejected:String(error)});
          return;
        }
      } else if (frozen && data.request.op === 'resume') {
        frozen = false;
      } else if (frozen && data.request.op === 'step' && runtime.snapshot().status === 'running') {
        runtime.stepLive();
      } else {
        self.postMessage({reply:data.id, rejected:'Invalid checkpoint transition'});
        return;
      }
      publish();
      self.postMessage({reply:data.id, result});
    } else if (data.command === 'cartesian') {
      try {
        if (frozen && data.request.op!=='observe') throw Error('Resume the checkpoint first.');
        const result = data.request.op==='observe' ? runtime.readCartesian() :
          runtime.cartesianCommand(data.request);
        publish();
        self.postMessage({reply:data.id,result});
      } catch (error) {
        publish();
        self.postMessage({reply:data.id,rejected:String(error)});
      }
    } else if (data.command === 'agent') {
      // Command failures are recoverable. Keep the existing engine and its clock.
      let result;
      try {
        if (frozen && data.request.op !== 'discover') throw Error('Resume the checkpoint first.');
        result = runtime.agent(data.request);
      } catch (error) {
        self.postMessage({reply: data.id, rejected: String(error)});
        return;
      }
      if (data.request.op !== 'discover') publish();
      self.postMessage({reply: data.id, result});
    } else if (data.command === 'dispose') {
      disposed = true;
      previewPort?.close();
      stop();
      runtime?.dispose();
      self.close();
    } else if (['start', 'pause', 'cancel'].includes(data.command)) {
      if (frozen) return;
      runtime[data.command]();
      publish();
    } else {
      throw Error('Unsupported runtime command');
    }
  } catch (error) {
    self.postMessage({error: String(error)});
  }
};
