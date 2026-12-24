"""Guards for the speech engine of the website's trial, ``website/try/``.

What it hears, and how each browser runs it, takes a browser and the models: not
tested here.
"""

import json
import re
from pathlib import Path

REPO = Path(__file__).resolve().parent.parent
TRY = REPO / "website" / "try"
FILES = (TRY / "files.js").read_text(encoding="utf-8")
LIBRARY = TRY / "vendor" / "ort.wasm.bundle.min.mjs"


def _number(text: str) -> int:
    return int(text.replace("_", ""))


def _files(block: str) -> list[tuple[str, int, str]]:
    return [
        (url, _number(size), sha)
        for url, size, sha in re.findall(r'url: [`"]([^`"]+)[`"],\s+bytes: ([\d_]+),\s+sha256: "([0-9a-f]{64})"', block)
    ]


def _engine(name: str) -> list[tuple[str, int, str]]:
    """The files of one engine, the runtime first."""
    block = FILES.split(f"  {name}: [", 1)[1].split("\n  ],", 1)[0]
    assert "RUNTIME," in block
    return _files(FILES.split("const RUNTIME", 1)[1].split("};", 1)[0]) + _files(block)


def test_the_light_version_weighs_100_mb_at_most():
    files = _engine("light")
    assert len(files) == 4
    assert sum(size for _, size, _ in files) + LIBRARY.stat().st_size <= 100_000_000


def test_the_real_model_is_the_one_the_app_runs():
    rust = (REPO / "v2/whispy-core/src/models.rs").read_text(encoding="utf-8")
    address = re.search(r'PARAKEET_URL: &str =\s+"https://huggingface.co([^"]+)"', rust)
    assert address and f"${{HUB}}{address[1]}`" in FILES
    sums = re.findall(r'"([0-9a-f]{64})"', rust.split("PARAKEET_SHA256", 1)[1].split("];", 1)[0])
    sizes = re.search(r"PARAKEET_BYTES: \[u64; 3\] = \[([^\]]+)\]", rust)
    assert sizes
    app = list(zip([_number(size) for size in sizes[1].split(", ")], sums, strict=True))
    assert [(size, sha) for _, size, sha in _engine("real")[1:]] == app


def test_the_two_halves_of_the_runtime_go_together():
    script = LIBRARY.read_text(encoding="utf-8")
    version = re.search(r"ONNX Runtime Web v([\d.]+)", script)
    assert version and f"onnxruntime-web@{version[1]}/" in _engine("light")[0][0]
    size = re.search(r"LIBRARY_BYTES = ([\d_]+)", FILES)
    assert size and _number(size[1]) == LIBRARY.stat().st_size
    assert f"ONNX Runtime Web {version[1]}" in (REPO / "NOTICE").read_text(encoding="utf-8")


def test_only_the_home_pages_and_the_engine_are_isolated():
    config = json.loads((REPO / "vercel.json").read_text(encoding="utf-8"))
    isolation = {"Cross-Origin-Opener-Policy": "same-origin", "Cross-Origin-Embedder-Policy": "require-corp"}
    rules = {rule["source"]: {h["key"]: h["value"] for h in rule["headers"]} for rule in config["headers"]}
    assert rules == dict.fromkeys(["/", "/fr", "/fr/", "/try/(.*)"], isolation)
