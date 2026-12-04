# Issue #6 validation

Actual browser capture: [reopened scene](installed-demo.png).

Validated on Debian 13 / glibc 2.41 / Linux x86_64 with Python 3.12 and Chromium. The test extracts the built archive into a temporary directory, creates a fresh virtualenv, installs the wheel with `--no-index`, removes PYTHONPATH, and starts the installed launcher outside both source checkouts. No runtime OI/OpenForma checkout, Node process or build tool is used by the installed application.

Browser operations: move table to X=3.25 m; create a work zone; resize it to 2.5 × 1.75 m; save revision 3; terminate the launcher and both servers; restart from the same data directory; connect to the restored scene. The installed Python client compares the complete pre/post-restart snapshot, including source geometry, IDs, versions, coordinate declarations, transforms and regions. All equal. The screenshot shows the reopened zone dimensions and revision.

Checks passed:
- 23 Rust contract/editing tests; rustfmt; Clippy with warnings denied.
- 14 real HTTP tests, including durable process restart, invalid/corrupt load rejection, stale-save conflict, forced disk-write failure, exclusive store ownership and safe scene-ID paths.
- OI production build and renderer adapter tests.
- Existing real Rust/browser/Python regression suite (numeric edits, drag/cancel, resize, undo/redo, conflicts, lost-response retries, read-only, disconnect isolation).
- Installed archive browser/Python restart test.

Reproduce from the repository root (build prerequisites documented in the quickstart):

```sh
python scripts/package_demo.py --oi ../OpenIndustries --oi-revision 92a83a1840cd442bcad8167fc8f462659f2322c1 --output dist/forma-demo-linux-x86_64.tar.gz
cd ../OpenIndustries
FORMA_DEMO_ARCHIVE=../FormaRust/dist/forma-demo-linux-x86_64.tar.gz node scripts/installed-demo-test.mjs
```

Use CHROME_PATH when the browser is installed outside Playwright's default cache. The manual `Installed Linux demo` workflow performs the same packaging/test steps and uploads the archive and evidence on success. The workflow and release publication have not been run from this local session; no public release is claimed.
