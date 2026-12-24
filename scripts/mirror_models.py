#!/usr/bin/env python3
"""Prepare Whispy's own copy of its speech models. Publishes nothing.

Downloads the files pinned in v2/whispy-core/src/models.rs, checks their sizes
and SHA-256, and puts them in a folder with SHA256SUMS and the attribution
their licenses ask for (packaging/models/ATTRIBUTION.md). It then prints the
command that publishes the folder as the release the app falls back on: a
person runs it, once.

    python3 scripts/mirror_models.py dist/models-1      # about 1.2 GB
"""

from __future__ import annotations

import hashlib
import shutil
import sys
import urllib.request
from pathlib import Path

from check_models import MODELS_RS, Model, mirror_release, pinned

ATTRIBUTION = MODELS_RS.parents[3] / "packaging" / "models" / "ATTRIBUTION.md"


def prepare(models: list[Model], folder: Path) -> None:
    folder.mkdir(parents=True, exist_ok=True)
    sums = []
    for model in models:
        name = model.url.rsplit("/", 1)[1]
        partial = folder / f"{name}.part"
        digest = hashlib.sha256()
        with urllib.request.urlopen(model.url, timeout=60) as answer, partial.open("wb") as out:
            while block := answer.read(1 << 20):
                digest.update(block)
                out.write(block)
        if (digest.hexdigest(), partial.stat().st_size) != (model.sha256, model.size):
            partial.unlink()
            raise SystemExit(f"{name} is not the pinned file: nothing to publish")
        partial.rename(folder / name)
        sums.append(f"{model.sha256}  {name}\n")
        print(f"ok   {name}")
    (folder / "SHA256SUMS").write_text("".join(sums), encoding="utf-8")
    shutil.copy2(ATTRIBUTION, folder / "ATTRIBUTION.md")


def main() -> int:
    if len(sys.argv) != 2:
        print(__doc__)
        return 2
    folder = Path(sys.argv[1])
    source = MODELS_RS.read_text(encoding="utf-8")
    prepare(pinned(source), folder)
    tag = mirror_release(source).rsplit("/", 1)[1]
    print(f"\nReady in {folder}. Nothing is published. To publish it:\n")
    print(f'  gh release create {tag} --latest=false --title "Speech models ({tag})" \\')
    print(f"    --notes-file {folder}/ATTRIBUTION.md {folder}/*")
    return 0


if __name__ == "__main__":
    sys.exit(main())
