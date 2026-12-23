"""scripts/macos_validated.py: when a merge may skip the macOS checks its pull request passed."""

import copy
import importlib.util
import subprocess
import sys
from pathlib import Path

import pytest
import yaml

ROOT = Path(__file__).resolve().parent.parent
_spec = importlib.util.spec_from_file_location("macos_validated", ROOT / "scripts" / "macos_validated.py")
macos_validated = importlib.util.module_from_spec(_spec)
sys.modules["macos_validated"] = macos_validated
_spec.loader.exec_module(macos_validated)

REPO, SHA, BEFORE, HEAD = "o/whispy", "a" * 40, "b" * 40, "c" * 40
CI, INSTALL = ".github/workflows/ci.yml", ".github/workflows/install.yml"


def _run(id, path, number=1, **changes):
    run = {"id": id, "path": path, "run_number": number, "status": "completed", "event": "pull_request"}
    return run | {"head_sha": HEAD, "head_repository": {"full_name": REPO}} | changes


def _job(name, conclusion="success", label="macos-latest", at="2026-12-22T10:00:00Z"):
    return {"name": name, "conclusion": conclusion, "labels": [label], "completed_at": at}


class Api:
    """The answers of a merge that may skip the checks; each test breaks one."""

    def __init__(self):
        head = {"sha": HEAD, "repo": {"full_name": REPO}}
        self.pulls = [
            {
                "number": 1,
                "merged_at": "2026-12-22T11:00:00Z",
                "merge_commit_sha": SHA,
                "base": {"ref": "main"},
                "head": head,
            }
        ]
        self.trees = {SHA: "t1", HEAD: "t1"}
        self.merge_base = BEFORE
        self.runs = [_run(1, CI), _run(2, INSTALL)]
        self.jobs = {1: [_job("v2"), _job("lint", label="ubuntu-latest")], 2: [_job("macos")]}
        self.hidden = 0

    def __call__(self, path):
        if path.endswith(f"/commits/{SHA}/pulls"):
            return copy.deepcopy(self.pulls)
        if "/git/commits/" in path:
            return {"tree": {"sha": self.trees[path.rsplit("/", 1)[1]]}}
        if f"/compare/{BEFORE}...{HEAD}" in path:
            return {"merge_base_commit": {"sha": self.merge_base}}
        if "/actions/runs?" in path:
            return {"total_count": len(self.runs) + self.hidden, "workflow_runs": self.runs}
        jobs = self.jobs[int(path.split("/runs/")[1].split("/")[0])]
        return {"total_count": len(jobs), "jobs": jobs}

    def decide(self):
        return macos_validated.decide(self, REPO, SHA, BEFORE)


def test_the_same_content_with_every_macos_job_green_is_validated():
    assert Api().decide() == (True, f"#1 passed them on the same content ({HEAD[:7]})")


BREAKS = {
    "direct push": lambda a: a.pulls.clear(),
    "open pull request": lambda a: a.pulls[0].update(merged_at=None),
    "commit of a pull request, not its merge": lambda a: a.pulls[0].update(merge_commit_sha="d" * 40),
    "merged elsewhere": lambda a: a.pulls[0].update(base={"ref": "next"}),
    "fork": lambda a: a.pulls[0]["head"].update(repo={"full_name": "x/whispy"}),
    "deleted fork": lambda a: a.pulls[0]["head"].update(repo=None),
    "other tree": lambda a: a.trees.update({HEAD: "t2"}),
    "branch behind main": lambda a: setattr(a, "merge_base", "d" * 40),
    "no run": lambda a: a.runs.clear(),
    "no v2 job": lambda a: a.jobs[1].pop(0),
    "a job named v2 in another workflow": lambda a: a.jobs.update({1: [], 2: [_job("v2")]}),
    "run of a fork on the same commit": lambda a: a.runs[0].update(head_repository={"full_name": "x/whispy"}),
    "run by hand": lambda a: a.runs[0].update(event="workflow_dispatch"),
    "still running": lambda a: a.runs[1].update(status="in_progress"),
    "newer run cancelled": lambda a: (a.runs.append(_run(3, CI, 2)), a.jobs.update({3: [_job("v2", "cancelled")]})),
    "too many runs for one page": lambda a: setattr(a, "hidden", 1),
    "too old": lambda a: a.jobs[1].__setitem__(0, _job("v2", at="2026-12-15T10:00:00Z")),
    **{f"v2 {c}": lambda a, c=c: a.jobs[1].__setitem__(0, _job("v2", c)) for c in ("cancelled", "failure", "skipped")},
    "installer cancelled": lambda a: a.jobs.update({2: [_job("macos", "cancelled")]}),
}


@pytest.mark.parametrize("case", BREAKS)
def test_any_doubt_runs_the_checks(case):
    api = Api()
    BREAKS[case](api)
    validated, reason = api.decide()
    assert not validated
    assert not reason.startswith("could not tell"), reason  # refused by a rule, not by a broken test


def test_a_green_rerun_replaces_a_cancelled_run():
    api = Api()
    api.runs.append(_run(3, CI, 2))
    api.jobs |= {1: [_job("v2", "cancelled")], 3: [_job("v2")]}
    assert api.decide()[0]


def test_an_api_down_runs_the_checks(capsys):
    def down(path):
        raise subprocess.CalledProcessError(1, "gh")

    assert macos_validated.main(["--repo", REPO, "--sha", SHA, "--before", BEFORE], get=down) == 0
    out, err = capsys.readouterr()
    assert out == "validated=false\n"
    assert "could not tell" in err


def _workflow(name):
    return yaml.load((ROOT / ".github" / "workflows" / name).read_text(encoding="utf-8"), yaml.BaseLoader)


def test_the_workflows_skip_the_job_the_script_checks_and_no_other():
    path, job = macos_validated.REQUIRED
    jobs = _workflow(Path(path).name)["jobs"]
    assert jobs[job]["runs-on"].startswith("macos")
    assert "name" not in jobs[job]  # the API gives the display name
    assert [n for n, j in jobs.items() if "macos_validated" in j.get("if", "")] == [job]


def test_only_the_release_job_may_write():
    release = _workflow("release.yml")
    assert release["permissions"] == {"contents": "read"}
    writers = [n for n, j in release["jobs"].items() if "write" in j.get("permissions", {}).values()]
    assert writers == ["release"]
