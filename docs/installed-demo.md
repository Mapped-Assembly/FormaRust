# Installed scene editor demo

Supported target: Linux x86_64, tested on Debian 13 with glibc 2.41 and Python 3.12. Python 3.10+ and a modern WebGL browser are required. Windows, macOS and physics are not validated by this package.

## Install the built archive

Extract `forma-demo-linux-x86_64.tar.gz`, then from its parent directory:

```sh
python3 -m venv .venv
.venv/bin/pip install --no-index --find-links forma-demo/wheels forma-rust-client==0.1.0
.venv/bin/forma-demo --bundle ./forma-demo --data-dir ./scene-data
```

Open the printed `url`, then press **Connect**. No Node, Cargo, OI checkout, OpenForma checkout, cloud login or network download is needed at runtime. Both ports default to available ephemeral ports. Set `--port 8001 --ui-port 5173` for fixed ports. The launcher owns both child servers; Ctrl-C stops them.

Select the table, enable Edit mode, change its position and Apply. Create a work zone, change its dimensions and Apply. Press **Save scene** and wait for the saved revision message. Ctrl-C the launcher, restart the same command with the same data directory, open its newly printed URL and Connect. The launcher reopens the saved scene automatically. Direct service users may use **Open saved scene** instead.

Python reads exactly the same state:

```python
from forma_client import Client
client = Client("http://127.0.0.1:8001")  # use the printed endpoint
scene = client.snapshot("room-table")
print(scene["revision"], scene["instances"], scene["regions"])
client.save(scene["id"], scene["revision"])
```

## Persistence contract

`forma-service serve --data-dir ./scene-data` enables persistence. Without it the service remains in-memory. `POST /v1/scenes/{id}/save` accepts `{"expected_scene_revision": N}` and returns `saved_revision`. A stale revision fails with 409. `POST /v1/saved-scenes/{id}/open` validates the complete saved snapshot before creating a fresh editor; existing live scene IDs are never replaced. Python exposes `save(id, revision)` and `open_saved(id)`.

Only explicit saves survive restart. Scene schema/revision, poses, parent frames, asset/version references, regions and opaque source geometry metadata are preserved. Undo/redo and command receipt caches reset on reopen: never retry a pre-restart command blindly. Saved IDs support 1–100 UTF-8 bytes and are hex-encoded on disk. Snapshots are limited to 8 MiB and existing entity limits apply. A process lock rejects another service using the same directory. Temporary files are synced, atomically renamed on the same filesystem, and the directory synced. A failed write before rename preserves the previous file; a rare directory-sync failure after rename reports uncertainty (the valid new snapshot may already exist). Corrupt snapshots fail loudly; no reset fallback occurs. Use a local Linux filesystem, not a network filesystem.

The bundled fixture includes renderable geometry. OI reports missing/mismatched asset geometry and retains its last good view. This is a scene placement/planning editor, not CAD generation or active physics. No saved-scene browser or autosave is included; open by scene ID.

## Build a distributable

From the FormaRust source with Cargo, Python build tooling and Node installed:

```sh
python scripts/package_demo.py --oi ../OpenIndustries --oi-revision "$(git -C ../OpenIndustries rev-parse HEAD)" --output dist/forma-demo-linux-x86_64.tar.gz
```

The OI checkout must be clean and match the supplied full commit. The archive records the OI commit, Rust compiler, Cargo.lock hash and Forma source fingerprint in `manifest.json`. Build from the reviewed PR commits. Distribution is an archive produced by this build step; it is not yet a published GitHub Release or PyPI release.
