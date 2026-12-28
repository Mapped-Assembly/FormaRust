/** Platform clock and message binding. All simulation decisions execute in Rust. */
import {openRuntime} from './index.js';

let runtime, timer, last, sent;
let loading = false, disposed = false;

function stop() {
  if (timer !== undefined) clearInterval(timer);
  timer = undefined;
}

// Use the snapshot already needed for display. Avoid serializing
// the full receipt history on every physics tick.
function publish(initial = false, now = performance.now()) {
  const snapshot = runtime.snapshot();
  if (snapshot.status !== 'running') stop();
  self.postMessage({
    ...(initial ? {model: runtime.model, engineVersion: runtime.engineVersion} : {}),
    snapshot,
    frame: runtime.frame(),
  });
  sent = now;
  if (snapshot.status === 'running' && timer === undefined) {
    last = performance.now();
    timer = setInterval(tick, 4);
  }
}

function tick() {
  if (timer === undefined) return;
  const now = performance.now();
  try {
    runtime.advance(Math.min((now - last) / 1000, .1));
    last = now;
  } catch (error) {
    stop();
    // The host handles errors separately from frames. Send the Rust fault
    // snapshot first, even when the next display frame is not due yet.
    try {
      self.postMessage({snapshot: runtime.snapshot(), frame: runtime.frame()});
    } finally {
      self.postMessage({error: String(error)});
    }
    return;
  }
  if (now - sent >= 1000 / 60) {
    try {
      publish(false, now);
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
      loading = true;
      try {
        runtime = await openRuntime(data.files, data.packagePath, data.taskPath,
          data.forma ? {module_or_path: data.forma} : undefined, undefined, undefined,
          data.mujoco ? {wasmBinary: data.mujoco, locateFile: path => path} : undefined);
      } finally {
        loading = false;
      }
      if (disposed) return runtime.dispose();
      publish(true);
    } else if (data.command === 'agent') {
      // Command failures are recoverable. Keep the existing engine and its clock.
      let result;
      try {
        result = runtime.agent(data.request);
      } catch (error) {
        self.postMessage({reply: data.id, rejected: String(error)});
        return;
      }
      if (data.request.op !== 'discover') publish();
      self.postMessage({reply: data.id, result});
    } else if (data.command === 'dispose') {
      disposed = true;
      stop();
      runtime?.dispose();
      self.close();
    } else if (['start', 'pause', 'cancel'].includes(data.command)) {
      runtime[data.command]();
      publish();
    } else {
      throw Error('Unsupported runtime command');
    }
  } catch (error) {
    self.postMessage({error: String(error)});
  }
};
