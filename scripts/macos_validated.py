#!/usr/bin/env python3
"""Tell whether a push to main brings a content whose macOS checks just passed.

Run by .github/workflows/release.yml before the CI suite. GitHub's macOS
machines are scarce, and a merge used to run again, on the same content, the
macOS checks its pull request had just passed. It prints ``validated=true``
only when all of this holds:

- the pushed commit is the merge of one pull request to main, whose branch is
  in this repository (a fork's runs are never trusted: its own copy of the
  workflows decides what they check);
- the branch's last commit has the same git tree as the pushed commit, and
  contains the main it was merged into. Pull request runs check the branch
  merged into main: only then is that merge the same content too;
- in the latest pull request run of each workflow on that commit, every macOS
  job succeeded, REQUIRED among them, at most MAX_AGE before the merge.

Anything else, an API error included, prints ``validated=false``: the macOS
checks run. The reason goes to stderr.

    python3 scripts/macos_validated.py --repo owner/name --sha <pushed> --before <main before it>
"""

from __future__ import annotations

import argparse
import datetime as dt
import json
import subprocess
import sys
from collections.abc import Callable
from typing import Any

# The job a validated push skips (`macos_validated` in ci.yml).
REQUIRED = (".github/workflows/ci.yml", "v2")
# The runner image and the stable Rust toolchain move without a commit here.
MAX_AGE = dt.timedelta(days=7)

Get = Callable[[str], Any]


class Doubt(Exception):
    """Why the macOS checks must run."""


def gh(path: str) -> Any:
    done = subprocess.run(["gh", "api", path], check=True, capture_output=True, text=True, timeout=30)
    return json.loads(done.stdout)


def when(stamp: str) -> dt.datetime:
    return dt.datetime.fromisoformat(stamp.replace("Z", "+00:00"))


def page(get: Get, path: str, key: str) -> list[dict]:
    """A listing that must fit in one page: a missing item could be a red one."""
    answer = get(path)
    if answer["total_count"] != len(answer[key]):
        raise Doubt(f"{answer['total_count']} {key}, {len(answer[key])} read")
    return answer[key]


def merged_pull(get: Get, repo: str, sha: str) -> dict:
    pulls = [
        p
        for p in get(f"repos/{repo}/commits/{sha}/pulls")
        if p["merged_at"] and p["merge_commit_sha"] == sha and p["base"]["ref"] == "main"
    ]
    if len(pulls) != 1:
        raise Doubt(f"{sha[:7]} is not the merge of one pull request")
    if (pulls[0]["head"]["repo"] or {}).get("full_name") != repo:
        raise Doubt(f"#{pulls[0]['number']} comes from a fork")
    return pulls[0]


def check_content(get: Get, repo: str, sha: str, before: str, head: str) -> None:
    trees = [get(f"repos/{repo}/git/commits/{c}")["tree"]["sha"] for c in (sha, head)]
    if trees[0] != trees[1]:
        raise Doubt(f"{sha[:7]} and the branch's {head[:7]} have different contents")
    if get(f"repos/{repo}/compare/{before}...{head}")["merge_base_commit"]["sha"] != before:
        raise Doubt(f"the branch's {head[:7]} was behind main ({before[:7]})")


def check_macos_jobs(get: Get, repo: str, head: str, merged_at: str) -> None:
    latest: dict[str, dict] = {}
    for run in page(get, f"repos/{repo}/actions/runs?head_sha={head}&event=pull_request&per_page=100", "workflow_runs"):
        if run["event"] != "pull_request" or run["head_sha"] != head or run["head_repository"]["full_name"] != repo:
            continue
        if run["run_number"] > latest.get(run["path"], {"run_number": 0})["run_number"]:
            latest[run["path"]] = run
    found = False
    for path, run in latest.items():
        if run["status"] != "completed":
            raise Doubt(f"{path} is still running")
        for job in page(get, f"repos/{repo}/actions/runs/{run['id']}/jobs?filter=latest&per_page=100", "jobs"):
            required = (path, job["name"]) == REQUIRED
            if not required and not any(label.startswith("macos") for label in job["labels"]):
                continue
            if job["conclusion"] != "success":
                raise Doubt(f"{path}, job {job['name']}: {job['conclusion']}")
            if when(merged_at) - when(job["completed_at"]) > MAX_AGE:
                raise Doubt(f"{path}, job {job['name']}: passed more than {MAX_AGE.days} days before the merge")
            found = found or required
    if not found:
        raise Doubt(f"no {REQUIRED[1]} job on {head[:7]}")


def decide(get: Get, repo: str, sha: str, before: str) -> tuple[bool, str]:
    try:
        pull = merged_pull(get, repo, sha)
        head = pull["head"]["sha"]
        check_content(get, repo, sha, before, head)
        check_macos_jobs(get, repo, head, pull["merged_at"])
    except Doubt as doubt:
        return False, str(doubt)
    except Exception as error:  # an API down or changed is a doubt like any other
        return False, f"could not tell ({type(error).__name__}: {error})"
    return True, f"#{pull['number']} passed them on the same content ({head[:7]})"


def main(argv: list[str] | None = None, get: Get = gh) -> int:
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--repo", required=True)
    ap.add_argument("--sha", required=True, help="the pushed commit")
    ap.add_argument("--before", required=True, help="main before the push")
    args = ap.parse_args(argv)
    validated, reason = decide(get, args.repo, args.sha, args.before)
    print(f"::notice::macOS checks {'not run again' if validated else 'run'}: {reason}", file=sys.stderr)
    print(f"validated={str(validated).lower()}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
