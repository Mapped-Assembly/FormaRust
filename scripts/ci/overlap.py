"""Schedule a feature push independently unless the same PR job is already active.

This read-only probe runs before any expensive push job. It never cancels work,
changes PR scheduling or supplies a passing verdict for either candidate.
"""
from __future__ import annotations

import json
import os
import subprocess
import time
from datetime import datetime
from pathlib import Path
from typing import Any, Callable

Record = dict[str, Any]
Reader = Callable[[str], Record]
SHARED = {
    ".github/workflows/ci.yml": "validate",
    ".github/workflows/execution.yml": "physics",
    ".github/workflows/openforma-adapter.yml": "authoring",
}


def api(endpoint: str) -> Record:
    """Read GitHub metadata using the runner's read-only token."""
    return json.loads(subprocess.check_output(["gh", "api", endpoint], timeout=10))


def checkout() -> list[str]:
    """Read the actual push commit and tree without fetching PR code."""
    return subprocess.check_output(["git", "rev-parse", "HEAD", "HEAD^{tree}"], text=True).split()


def active_runs(root: str, push: Record, read: Reader) -> Record:
    """Allow one refresh for an already linked PR while Actions indexes its runs."""
    endpoint = (f"{root}/actions/workflows/{push['workflow_id']}/runs"
                f"?event=pull_request&head_sha={push['head_sha']}&status=in_progress&per_page=2")
    data = read(endpoint)
    links = push.get("pull_requests", [])
    if (data["total_count"] == 0 and data["workflow_runs"] == [] and len(links) == 1
            and links[0]["base"]["ref"] == "dev" and links[0]["head"]["sha"] == push["head_sha"]
            and links[0]["head"]["ref"] == push["head_branch"]):
        print("Linked PR has no visible active run yet. Refreshing metadata once in 10 seconds.")
        time.sleep(10)
        data = read(endpoint)
    return data


def same_candidate(root: str, link: Record, repo_id: int, branch: str,
                   sha: str, tree: str, read: Reader) -> bool:
    """Bind the PR run's two inputs to the live merge, including the current dev tip."""
    number = link["number"]
    live = read(f"{root}/pulls/{number}")
    if live["number"] != number or live["state"] != "open" or not live["merge_commit_sha"]:
        return False
    base = link["base"]["sha"]
    for pr in (link, live):
        head, target = pr["head"], pr["base"]
        if (head["repo"]["id"] != repo_id or target["repo"]["id"] != repo_id
                or head["ref"] != branch or head["sha"] != sha
                or target["ref"] != "dev" or target["sha"] != base):
            return False
    merge = read(f"{root}/git/commits/{live['merge_commit_sha']}")
    return (merge["sha"] == live["merge_commit_sha"] and merge["tree"]["sha"] == tree
            and [p["sha"] for p in merge["parents"]] == [base, sha]
            and read(f"{root}/git/ref/heads/dev")["object"]["sha"] == base)


def match(event: Record, env: dict[str, str], commits: list[str],
          read: Reader = api) -> int | None:
    """Return one matching PR run ID or leave the full push job scheduled."""
    repo = env["GITHUB_REPOSITORY"]
    ref = env["GITHUB_REF"]
    branch = ref.removeprefix("refs/heads/")
    source = event["repository"]
    sha, tree = commits
    if (env["GITHUB_EVENT_NAME"] != "push" or env["GITHUB_RUN_ATTEMPT"] != "1"
            or env["GITHUB_REF_PROTECTED"] != "false" or not ref.startswith("refs/heads/")
            or branch in {"dev", "main", source["default_branch"]} or branch.startswith("release/")
            or source["fork"] or source["full_name"] != repo or event["ref"] != ref
            or event["deleted"] or sha != event["after"] or sha != env["GITHUB_SHA"]):
        print("The checkout or push event is not eligible for sharing.")
        return None

    root = f"repos/{repo}"
    push = read(f"{root}/actions/runs/{env['GITHUB_RUN_ID']}")
    path = push["path"]
    if (path not in SHARED or str(push["id"]) != env["GITHUB_RUN_ID"]
            or push["event"] != "push" or push["run_attempt"] != 1
            or push["status"] != "in_progress" or push["head_sha"] != sha
            or push["head_branch"] != branch or push["head_repository"]["full_name"] != repo):
        print("Push run metadata does not confirm this active attempt.")
        return None
    data = active_runs(root, push, read)
    if data["total_count"] != 1 or len(data["workflow_runs"]) != 1:
        print("Expected exactly one visible active PR run.")
        return None
    run = data["workflow_runs"][0]
    age = datetime.fromisoformat(run["created_at"]) - datetime.fromisoformat(push["created_at"])
    if (run["event"] != "pull_request" or run["path"] != path or run["status"] != "in_progress"
            or run["head_repository"]["full_name"] != repo or run["head_branch"] != branch
            or run["workflow_id"] != push["workflow_id"] or run["head_sha"] != sha
            or run["run_attempt"] != 1 or not 0 <= age.total_seconds() <= 120
            or len(run["pull_requests"]) != 1):
        print("PR run does not identify one fresh matching candidate.")
        return None
    if not same_candidate(root, run["pull_requests"][0], source["id"], branch, sha, tree, read):
        print("PR, merge tree or dev tip changed.")
        return None

    # An active workflow alone is insufficient if its corresponding job was skipped.
    run_id = int(run["id"])
    jobs = read(f"{root}/actions/runs/{run_id}/jobs?per_page=100")
    owners = [job for job in jobs["jobs"] if job["name"] == SHARED[path]]
    if jobs["total_count"] != len(jobs["jobs"]) or len(owners) != 1:
        print("Expected exactly one corresponding job in a complete PR job list.")
        return None
    job = owners[0]
    if (job["status"] != "in_progress" or job["run_id"] != run_id
            or job["run_attempt"] != 1 or job["head_sha"] != sha):
        print("Corresponding first-attempt PR job is not active on this commit.")
        return None
    return run_id


def main() -> None:
    """Only publish a scheduling decision after every read succeeds."""
    try:
        event = json.loads(Path(os.environ["GITHUB_EVENT_PATH"]).read_bytes())
        run = match(event, dict(os.environ), checkout())
    except (OSError, ValueError, KeyError, TypeError, subprocess.SubprocessError) as error:
        print(f"::warning::Keeping both candidates ({type(error).__name__}).")
        return
    if run:
        with Path(os.environ["GITHUB_OUTPUT"]).open("a", encoding="utf-8") as out:
            print(f"pr_run={run}", file=out)
        print(f"Equivalent PR job active in run {run}. Skipping only the duplicate push job.")
    else:
        print("No proven overlap. Keeping independent checks.")


if __name__ == "__main__":
    main()
