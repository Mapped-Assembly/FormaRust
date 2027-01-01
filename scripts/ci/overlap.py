"""Identify one live feature push whose job can be superseded by this PR job.

No write API. A positive result only changes the concurrency group. The PR
still runs all its steps, including checks that do not apply on push.
"""
from __future__ import annotations

import json
import os
import subprocess
from datetime import datetime
from pathlib import Path
from typing import Any, Callable

Record = dict[str, Any]
SHARED = {"ci.yml", "execution.yml", "openforma-adapter.yml"}


def api(endpoint: str) -> Record:
    """Read GitHub metadata using the runner's read-only token."""
    return json.loads(subprocess.check_output(["gh", "api", endpoint], timeout=10))


def checkout() -> list[str]:
    """Read candidate SHA, ordered parents, candidate tree and source tree."""
    return subprocess.check_output(
        ["git", "rev-parse", "HEAD", "HEAD^1", "HEAD^2", "HEAD^{tree}", "HEAD^2^{tree}"], text=True
    ).split()


def match(event: Record, env: dict[str, str], commits: list[str],
          read: Callable[[str], Record] = api) -> int | None:
    """Return a first-attempt push ID only for a fresh, unambiguous equivalent run."""
    if (env["GITHUB_EVENT_NAME"] != "pull_request" or env["GITHUB_RUN_ATTEMPT"] != "1"
            or event["action"] not in ("opened", "synchronize")):
        return None
    repo = env["GITHUB_REPOSITORY"]
    pr = event["pull_request"]
    head, base = pr["head"], pr["base"]
    number = event["number"]
    branch = head["ref"]
    if (base["ref"] != "dev" or branch in {"dev", "main", event["repository"]["default_branch"]}
            or branch.startswith("release/") or head["repo"]["full_name"] != repo
            or base["repo"]["full_name"] != repo or head["repo"]["fork"]
            or env["GITHUB_REF"] != f"refs/pull/{number}/merge"):
        return None
    sha, first, second, tree, source = commits
    if (sha != env["GITHUB_SHA"] or first != base["sha"] or second != head["sha"]
            or tree != source):
        return None

    root = f"repos/{repo}"
    current = read(f"{root}/actions/runs/{env['GITHUB_RUN_ID']}")
    path = current["path"]
    if (path not in {f".github/workflows/{file}" for file in SHARED}
            or current["event"] != "pull_request" or current["head_sha"] != second
            or current["run_attempt"] != 1 or current["status"] != "in_progress"):
        return None
    data = read(f"{root}/actions/workflows/{current['workflow_id']}/runs"
                f"?event=push&head_sha={second}&status=in_progress&per_page=2")
    if data["total_count"] != 1 or len(data["workflow_runs"]) != 1:
        return None
    push = data["workflow_runs"][0]
    age = datetime.fromisoformat(current["created_at"]) - datetime.fromisoformat(push["created_at"])
    if (push["event"] != "push" or push["path"] != path or push["status"] != "in_progress"
            or push["head_repository"]["full_name"] != repo or push["head_branch"] != branch
            or push["workflow_id"] != current["workflow_id"] or push["head_sha"] != second
            or push["run_attempt"] != 1 or not 0 <= age.total_seconds() <= 120):
        return None
    live = read(f"{root}/pulls/{number}")
    if (live["state"] != "open" or live["merge_commit_sha"] != sha
            or live["base"]["sha"] != first or live["head"]["sha"] != second
            or live["head"]["ref"] != branch or live["base"]["ref"] != "dev"):
        return None
    return int(push["id"])


def main() -> None:
    """Uncertainty leaves both jobs scheduled in their own groups."""
    try:
        event = json.loads(Path(os.environ["GITHUB_EVENT_PATH"]).read_bytes())
        run = match(event, dict(os.environ), checkout())
    except (OSError, ValueError, KeyError, TypeError, subprocess.SubprocessError) as error:
        print(f"::warning::Keeping both candidates ({type(error).__name__}).")
        return
    if run:
        with Path(os.environ["GITHUB_OUTPUT"]).open("a", encoding="utf-8") as out:
            print(f"push={run}", file=out)
        print(f"Equivalent push run {run}. This PR will run the complete merge candidate.")
    else:
        print("No proven overlap. Keeping independent checks.")


if __name__ == "__main__":
    main()
