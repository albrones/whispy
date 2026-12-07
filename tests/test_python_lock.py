"""Guards of the hash-locked Python tooling (issue #90).

requirements-dev.txt says what the tooling needs; requirements-dev.lock pins
every package, direct and transitive, with its SHA-256 hashes, and is what
`make install` and CI install with `--require-hashes`. These tests catch a
lock that was not regenerated (`make lock`) after editing the requirements,
and a pin left without a hash. Known vulnerabilities are checked by the
pip-audit job of .github/workflows/supply-chain.yml.
"""

import re
from pathlib import Path

import pytest

ROOT = Path(__file__).resolve().parent.parent
REQUIREMENTS = ROOT / "requirements-dev.txt"
LOCKS = [ROOT / "requirements-dev.lock", ROOT / ".github" / "supply-chain" / "pip-audit.lock"]

# The DevGating campaign (Island, December 2026): front and helper packages
# that run a payload on import once `requests` is loaded.
DEVGATING = {"webreader", "pafer", "resion", "pafex", "colook", "basic-crypt", "mailreader", "confext"}

PIN = re.compile(r"^([A-Za-z0-9][A-Za-z0-9._-]*)==([^\s;\\]+)")


def _name(raw):
    return re.sub(r"[-_.]+", "-", raw).lower()


def _entries(lock):
    """One (name, version, text) per pinned package of a pip lock file."""
    entries, current = [], None
    for line in lock.read_text().splitlines():
        match = PIN.match(line)
        if match:
            current = [_name(match.group(1)), match.group(2), line]
            entries.append(current)
        elif current and line.startswith(" "):
            current[2] += "\n" + line
    return entries


def _direct():
    """{name: exact version or None} for each line of requirements-dev.txt."""
    direct = {}
    for line in REQUIREMENTS.read_text().splitlines():
        line = line.split("#", 1)[0].strip()
        if line:
            match = re.match(r"([A-Za-z0-9][A-Za-z0-9._-]*)\s*(==\s*([^\s;]+))?", line)
            direct[_name(match.group(1))] = match.group(3)
    return direct


@pytest.mark.parametrize("lock", LOCKS, ids=lambda p: p.name)
def test_every_locked_package_has_a_hash(lock):
    entries = _entries(lock)
    assert entries, f"{lock.name} pins no package"
    unhashed = [name for name, _, text in entries if "--hash=sha256:" not in text]
    assert not unhashed, f"{lock.name}: no hash for {unhashed}; run `make lock`"
    for line in lock.read_text().splitlines():
        stripped = line.strip()
        assert not stripped.startswith(("-e ", "--editable", "git+", "http://", "https://")), (
            f"{lock.name}: only PyPI pins are allowed, found {stripped!r}"
        )


def test_lock_covers_requirements():
    locked = {name: version for name, version, _ in _entries(LOCKS[0])}
    for name, version in _direct().items():
        assert name in locked, f"{name} is in requirements-dev.txt but not in the lock; run `make lock`"
        if version:
            assert locked[name] == version, (
                f"{name}=={version} in requirements-dev.txt, {locked[name]} in the lock; run `make lock`"
            )


@pytest.mark.parametrize("lock", LOCKS, ids=lambda p: p.name)
def test_no_devgating_package(lock):
    found = {name for name, _, _ in _entries(lock)} & DEVGATING
    assert not found, f"{lock.name} pins DevGating packages: {sorted(found)}"
