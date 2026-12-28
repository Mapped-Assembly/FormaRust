// Trusted P11 experiment build only. One worker, one preloaded pair, no UI or agent grants.
export async function runLocator(data, openRuntime) {
  const sim = await openRuntime(data.files, 'machine-package.json', null,
    {module_or_path:data.forma}, undefined, undefined, {wasmBinary:data.mujoco, locateFile:p=>p});
  try {
    sim.restoreLocator(data.saved);
    const scope = JSON.parse(new TextDecoder().decode(data.files.get('observation.json')));
    const observe = () => sim.observe(scope);
    const start = observe(), events = [];
    const {stock, consumed, ...identity} = data.saved.batch;
    const ledger = JSON.parse(data.saved.boundary).requests;
    const [a,b] = Object.keys(stock).sort();
    if (Object.keys(stock).length !== 2 || stock[a] === stock[b] ||
        Object.keys(consumed).length !== 1 || !ledger[consumed[a]] ||
        Object.keys(stock).some(id=>start.objects[id].source_digest !== stock[id]))
      throw Error('Stock identity or cycle mismatch');
    const [prior, receipt] = ledger[consumed[a]];
    // Retry the first pull on the new host. The journal must answer without a tick.
    if (JSON.stringify(sim.dispatch(prior)) !== JSON.stringify(receipt) ||
        observe().identity.runtime_revision !== start.identity.runtime_revision)
      throw Error('First pull repeated on restore');
    for (const command of data.commands) {
      const result = {};
      if (command.op === 'move_end_effector') {
        const solved = sim.checkReachability(scope, command);
        command.action.expected_revision = observe().identity.runtime_revision;
        const action = {...command.action, parameters:solved.targets};
        result.receipt = sim.dispatch(action);
        if (result.receipt.status !== 'completed' || !result.receipt.feedback_valid)
          throw Error('Gantry move failed');
        // A retry must be a ledger read, even after importing earlier requests.
        if (JSON.stringify(sim.dispatch(action)) !== JSON.stringify(result.receipt))
          throw Error('Conflicting motion retry');
      } else if (command.op === 'wait' && command.seconds === 0.6) {
        const samples = [];
        let revision = command.expected_revision = observe().identity.runtime_revision;
        for (let i=0; i<30; i++) {
          sim.wait(command.epoch,revision,0.02);
          const sample = observe();
          revision = sample.identity.runtime_revision;
          samples.push(sample);
        }
        result.recorded_observations = samples;
        result.controls_maintained = true;
      } else throw Error('Unsupported spacer command');
      result.observation = observe();
      events.push({command,result});
    }
    const batch = {...identity,stock,consumed:{...consumed,[b]:events[0].result.receipt.request_id}};
    self.postMessage({start,events,saved:{...sim.saveLocator(),batch}});
  } finally { sim.dispose(); }
}
