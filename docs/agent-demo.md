# Installed articulated agent demo

Extract the Linux x86_64 agent archive and run this single command:

```sh
python3.12 forma-demo/run-agent-demo.py
```

The first invocation creates an isolated environment from the bundled wheels,
without downloading packages. It starts Rust, the OpenForma control host and a
passive OI dashboard, then opens the browser automatically. No Node, Cargo, git
checkout, cloud credentials, manual service setup or binding copy/paste is needed.
Python 3.12 with venv support, Linux x86_64 (including a compatible WSL2 distro),
and a WebGL browser are required. The archive is built on Ubuntu 24.04; its native
libraries require a compatible glibc system. macOS and native Windows are not
supported by this artifact. In headless WSL2, open the printed URL on the host.

The demonstration agent uses the public OI SDK to:

1. Generate two CAD links from the bundled JSON specifications and publish them.
2. Bind the declared shoulder/elbow hierarchy and execute the first action.
3. Retire the owned virtual runtime and detach both guards atomically.
4. Edit and publish only the forearm as v1.
5. Start a new runtime epoch, explicitly rebind, and execute the second action.

The browser automatically observes this explicitly selected demo. It never claims
a lease, controls a machine or writes scene poses. Completion comes from OpenForma
action receipts. The SDK agent supplies explicit heartbeats while executing and while holding
the final virtual pose for observation. The completed demo remains virtually armed
until shutdown; it dispatches no further actions.
This proves virtual ideal kinematics, not contact physics or real hardware readiness.

After completion, services and the observed virtual pose remain available. Ctrl-C releases
the virtual lease and stops this invocation's processes. Every invocation creates
a fresh run beneath `~/.local/share/forma-agent-demo/`; it does not resume or
silently rebind old guards. Earlier assets, logs and evidence remain on disk.

```sh
python3.12 forma-demo/run-agent-demo.py --data-dir ./demo-runs --ui-port 5173
python3.12 forma-demo/run-agent-demo.py --no-browser --once
```

All ports default to available ephemeral ports. The launcher prints the URL,
service endpoint and run directory. `execution.json` contains both bindings,
receipts, sampled feedback and the final scene. `demo.json` records progress;
`forma-workspace/assets/<asset-id>/vN/` retains native authored artifacts.
An interrupted or failed run remains available for inspection; a fresh invocation
never overwrites it. The archive's `.agent-venv` must be writable on first install.
Do not run simultaneous first-time installs into the same extracted bundle.

## Build and acceptance

```sh
python scripts/package_demo.py --oi ../OpenIndustries \
  --oi-revision REVIEWED_OI_COMMIT \
  --agent-openforma-revision REVIEWED_OPENFORMA_COMMIT \
  --output dist/forma-agent-demo-linux-x86_64.tar.gz
```

Build with Python 3.12. The archive contains the Rust binary, Node executable,
built dashboard/SDK, declarative fixture, Python client and the OpenForma/native
CAD wheel dependency closure. Source revisions and platform details are recorded
in `manifest.json`. No repository checkout is consulted at runtime.

The installed acceptance test extracts the archive outside the source checkout,
installs with `--no-index`, runs the real agent, checks automatic browser
observation and both completed receipts, then verifies shutdown and a second
invocation's separate evidence directory. CI publishes the archive and screenshots
as workflow artifacts; this is not a PyPI or GitHub Release publication.
