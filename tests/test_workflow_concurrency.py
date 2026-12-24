"""A new commit cancels the superseded checks of its pull request, and nothing else."""

from pathlib import Path

import pytest
import yaml

WORKFLOWS = Path(__file__).resolve().parent.parent / ".github" / "workflows"
# BaseLoader: `on` stays a string, not True.
ALL = {p.stem: yaml.load(p.read_text(encoding="utf-8"), yaml.BaseLoader) for p in WORKFLOWS.glob("*.yml")}
ON_PULL_REQUESTS = sorted(name for name, w in ALL.items() if "pull_request" in w["on"])


@pytest.mark.parametrize("name", ON_PULL_REQUESTS)
def test_only_a_pull_request_run_can_be_cancelled(name):
    concurrency = ALL[name]["concurrency"]
    if set(ALL[name]["on"]) == {"pull_request"}:
        assert "github.event.pull_request.number" in concurrency["group"]
        return
    # The literal name keeps apart the workflows one release calls; the run id
    # gives every run outside a pull request a group of its own.
    assert concurrency == {
        "group": f"{name}-${{{{ github.event.pull_request.number || github.run_id }}}}",
        "cancel-in-progress": "${{ github.event_name == 'pull_request' }}",
    }


def test_a_release_is_never_cancelled():
    release = ALL["release"]
    assert "concurrency" not in release
    assert [j["concurrency"]["cancel-in-progress"] for j in release["jobs"].values() if "concurrency" in j] == ["false"]
