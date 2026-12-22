#!/usr/bin/env python3
"""Check that the speech models Whispy downloads are still where it looks.

Reads the pinned URLs, sizes and SHA-256 from v2/whispy-core/src/models.rs and
asks the server for each file without downloading the large ones: Hugging Face
answers a stored file with its size and SHA-256 (``x-linked-size``,
``x-linked-etag``). A small file kept in git has a git object id there
instead; it is downloaded and hashed. Exits 1 when a file is gone or is not the pinned one.
Whispy's own copy of the files (scripts/mirror_models.py) is checked the same way
once it is published. Run daily by .github/workflows/models.yml.

    python3 scripts/check_models.py
"""

from __future__ import annotations

import hashlib
import json
import os
import re
import sys
import time
import urllib.error
import urllib.request
from collections.abc import Callable
from dataclasses import dataclass
from pathlib import Path

MODELS_RS = Path(__file__).resolve().parent.parent / "v2" / "whispy-core" / "src" / "models.rs"
SMALL = 5_000_000


@dataclass(frozen=True)
class Model:
    url: str
    sha256: str
    size: int


def pinned(source: str) -> list[Model]:
    """The files `models.rs` pins, in its order."""

    def constant(name: str) -> str:
        found = re.search(rf"const {name}: [^=]+=\s*(.*?);\n", source, re.S)
        if not found:
            raise SystemExit(f"models.rs has no constant {name}")
        return found.group(1)

    def strings(name: str) -> list[str]:
        return re.findall(r'"([^"]+)"', constant(name))

    def numbers(name: str) -> list[int]:
        return [int(n.replace("_", "")) for n in re.findall(r"\d[\d_]*", constant(name))]

    files = strings("PARAKEET_FILES") + strings("WHISPER_FILE")
    bases = strings("PARAKEET_URL") * len(strings("PARAKEET_FILES")) + strings("WHISPER_URL")
    hashes = strings("PARAKEET_SHA256") + strings("WHISPER_SHA256")
    sizes = numbers("PARAKEET_BYTES") + numbers("WHISPER_BYTES")
    if not len(files) == len(bases) == len(hashes) == len(sizes):
        raise SystemExit("models.rs: files, URLs, hashes and sizes do not match up")
    return [Model(f"{b}/{f}", h, s) for b, f, h, s in zip(bases, files, hashes, sizes, strict=True)]


class _NoRedirect(urllib.request.HTTPRedirectHandler):
    """The headers wanted are on the redirect itself, not on the CDN's answer."""

    def redirect_request(self, *_args, **_kwargs):
        return None


def head(url: str) -> dict[str, str]:
    request = urllib.request.Request(url, method="HEAD")
    try:
        with urllib.request.build_opener(_NoRedirect).open(request, timeout=30) as answer:
            return {k.lower(): v for k, v in answer.headers.items()}
    except urllib.error.HTTPError as error:
        if 300 <= error.code < 400:
            return {k.lower(): v for k, v in error.headers.items()}
        raise


def body(url: str) -> bytes:
    with urllib.request.urlopen(url, timeout=60) as answer:
        return answer.read(SMALL + 1)


def problem(model: Model, head: Callable = head, body: Callable = body) -> str | None:
    """What is wrong with `model` on its server, or None."""
    headers = head(model.url)
    sha256 = headers.get("x-linked-etag", "").strip('"')
    if re.fullmatch(r"[0-9a-f]{64}", sha256):
        size = int(headers.get("x-linked-size", -1))
    elif model.size <= SMALL:
        content = body(model.url)
        sha256, size = hashlib.sha256(content).hexdigest(), len(content)
    else:
        return "the server no longer gives its hash"
    if (sha256, size) != (model.sha256, model.size):
        return f"another file is there: {size} bytes, sha256 {sha256}"
    return None


def mirror_release(source: str) -> str:
    """The API address of the release `models.rs` falls back on."""
    found = re.search(r'MIRROR_URL: &str = "https://github\.com/([^/]+/[^/]+)/releases/download/([^"/]+)"', source)
    if not found:
        raise SystemExit("models.rs has no MIRROR_URL")
    return f"https://api.github.com/repos/{found[1]}/releases/tags/{found[2]}"


def mirror_problems(models: list[Model], release: dict) -> list[str]:
    """The files the mirror's release lacks or holds in another version."""
    assets = {a["name"]: (a.get("digest"), a["size"]) for a in release["assets"]}
    return [
        f"{name}: {assets.get(name, 'missing')}"
        for m in models
        if assets.get(name := m.url.rsplit("/", 1)[1]) != (f"sha256:{m.sha256}", m.size)
    ]


def check_mirror(source: str) -> list[str]:
    address = mirror_release(source)
    # A token only lifts GitHub's hourly limit on shared CI machines.
    token = os.environ.get("GITHUB_TOKEN")
    request = urllib.request.Request(address, headers={"Authorization": f"Bearer {token}"} if token else {})
    try:
        with urllib.request.urlopen(request, timeout=30) as answer:
            release = json.load(answer)
    except urllib.error.HTTPError as error:
        if error.code == 404:
            print("note: Whispy's own copy of the models is not published yet")
            return []
        raise
    problems = mirror_problems(pinned(source), release)
    if not problems:
        print("ok   Whispy's own copy of the models")
    return problems


def main() -> int:
    failed = 0
    source = MODELS_RS.read_text(encoding="utf-8")
    for why in check_mirror(source):
        print(f"FAIL Whispy's own copy — {why}")
        failed += 1
    for model in pinned(source):
        why: str | None = None
        for attempt in range(3):
            try:
                why = problem(model)
                break
            except OSError as error:  # HTTP errors included
                why = str(error)
                # A file that is gone will not come back within a minute.
                if isinstance(error, urllib.error.HTTPError) and error.code in (401, 403, 404, 410):
                    break
                time.sleep(10 * (attempt + 1))
        print(f"{'FAIL' if why else 'ok  '} {model.url}{f' — {why}' if why else ''}")
        failed += why is not None
    if failed:
        print("::error::A new install of Whispy cannot get its speech models: fix v2/whispy-core/src/models.rs")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
