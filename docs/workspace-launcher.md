# Persistent workspace launcher — milestone 1

The general launcher starts an empty workspace or reopens its saved scene. It
never generates the demo arm, starts a machine runtime, claims a lease or arms
hardware. Rust handles declarative CAD jobs by default.

After extracting the reviewed workspace archive:

```sh
python3.12 forma-demo/run-forma.py start --workspace ./my-project
```

The first invocation installs from the bundled wheels without network downloads.
The dashboard opens and connects automatically. Its normal scene and asset editing
controls remain available. From the installed environment, the public commands are:

```sh
forma-demo/.forma-venv/bin/forma start --workspace ./my-project
forma-demo/.forma-venv/bin/forma status --workspace ./my-project
```

An independently installed CLI can select the components with `--bundle PATH` or
`FORMA_BUNDLE`. Automatic binary/dashboard acquisition through `pip install
openforma` is the next epic milestone, not supplied by this launcher. The current
bundle targets Linux/WSL2 x86_64, Python 3.12, and Ubuntu-24.04-compatible native
libraries. The separate articulated demo remains an explicitly selected example.

## Authoring backend

Normal startup uses native asset publication with immutable
v2 manifests. The launcher skips the Python CAD preflight. The bundle still installs
the compatibility wheels and uses the OpenForma CLI for workspace commands.
Unsupported operations fail without retrying in a different kernel.

For a compatibility session, stop the workspace first and opt in at launch.

```sh
FORMA_WORKSPACE_AUTHORING=legacy python3.12 forma-demo/run-forma.py start --workspace ./my-project
```

The same environment variable works with the installed `forma start` command.
Only `rust` (default) and `legacy` are accepted. Legacy startup checks the installed
adapter before opening the workspace. `FORMA_CAD_BACKEND` only configures that
adapter and cannot enable it. Unset `FORMA_WORKSPACE_AUTHORING` or set it to
`rust` on the next restart to return to native execution. Backend choice is
per process. Already queued jobs run on the selected executor at startup.
Check `authoring_backend` in the readiness JSON or `forma status` before submitting
work. A second start requesting another backend fails until the owner stops.

## Workspace contents and ownership

- `.forma/workspace.json`: versioned scene selection and expected Rust workspace identity.
- `.forma/scenes/`: Rust-owned durable scene/job storage; never edit it by hand.
- `.forma/services.json`: current service addresses, exact identity, readiness and log location. No credentials or authoritative scene state.
- `.forma/logs/<launch-id>/`: logs for each invocation.
- `forma-workspace/assets/<asset-id>/vN/`: immutable native asset versions.

The first launch chooses an available dashboard port and subsequent launches reuse
that workspace URL from `.forma/services.json`. `--ui-port` can explicitly change it;
an occupied dashboard port fails without silently changing the address. The Rust
API can use an ephemeral port on each launch; `--port` chooses an explicit port.
`--no-browser` prints the dashboard URL for headless/WSL usage.

The dashboard reads `/.well-known/forma-workspace` from its own origin to discover
the current endpoint, scene and workspace identity. This response is not cached and
contains no credentials. Opening the bare workspace URL automatically connects;
endpoint query parameters, a Connect step and browser-stored addresses are not
required. Connection only reads workspace state; starting agent inference remains
an explicit action.

A second start with the same backend reports the existing verified endpoint and
exits. It never creates another scene authority or stops the first launcher.
An unavailable/starting workspace reports an error instead of reusing an unchecked
URL. Independent workspace directories may run simultaneously.

## Persistence and restart

Use **Save scene** to establish an explicit durable checkpoint. Ctrl-C also attempts
to save the current scene revision before shutting down its owned services. If
concurrent writes prevent that checkpoint, shutdown reports an error; previously
saved work remains intact. Abrupt termination does not promise to preserve unsaved
layout edits. Asset publication follows the existing durable Rust contract.

Restart reopens the exact saved scene, assets and dependencies under the same
workspace identity and a new service session. Missing/corrupt saved state is an
error, never a reason to reset the workspace. Persisted runtime guards remain
present: this milestone does not attach or reconcile machines after restart.
Unknown/new runtime epochs still require explicit reconciliation before motion.

## Verification

The installed acceptance test uses an extracted archive outside source checkouts:
empty automatic connection; native generation/publication via the same service;
UI edit/save; repeated startup; graceful restart with exact snapshot comparison;
preserved runtime guards without a running machine; occupied ports; corrupt saved
state; and shutdown cleanup. No agent/MCP host configuration is installed yet.

Build with `scripts/package_demo.py --workspace-openforma-revision COMMIT` and an
exact reviewed `--oi-revision`; the archive records component revisions. This is
workstream 1 of OpenForma #107, extending FormaRust #14.

## Optional embodied agent

Bundles built with `--embodied-agent` include the SO-101 example, Goose
runner and independent evaluator. Read [the agent guide](agent/README.md)
in the distribution. Set the provider credentials and allowed model list on
the host before startup. Opening the workspace never starts inference.
