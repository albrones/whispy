"""Tests for scripts/check_models.py: the daily check of the pinned speech models."""

import hashlib
import importlib.util
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
_spec = importlib.util.spec_from_file_location("check_models", ROOT / "scripts" / "check_models.py")
check_models = importlib.util.module_from_spec(_spec)
sys.modules["check_models"] = check_models
_spec.loader.exec_module(check_models)

Model = check_models.Model
BIG = Model("https://example.org/a/model.onnx", "a" * 64, 600_000_000)


def test_every_pinned_file_is_read_from_models_rs():
    models = check_models.pinned(check_models.MODELS_RS.read_text(encoding="utf-8"))
    assert [m.url.rsplit("/", 1)[1] for m in models] == [
        "encoder-model.int8.onnx",
        "decoder_joint-model.int8.onnx",
        "vocab.txt",
        "ggml-small.bin",
    ]
    assert all(re.fullmatch(r"https://huggingface\.co/.+/resolve/[0-9a-f]{40}/.+", m.url) for m in models)
    assert all(re.fullmatch(r"[0-9a-f]{64}", m.sha256) for m in models)
    # The size the installer announces while it waits (packaging/wait_for_models.sh).
    assert round(sum(m.size for m in models) / 1e6, -1) == 1160


def test_a_stored_file_is_checked_by_its_headers():
    same = {"x-linked-etag": f'"{BIG.sha256}"', "x-linked-size": str(BIG.size)}
    assert check_models.problem(BIG, head=lambda _: same) is None
    other = {**same, "x-linked-etag": '"' + "b" * 64 + '"'}
    assert "another file is there" in check_models.problem(BIG, head=lambda _: other)
    assert "no longer gives its hash" in check_models.problem(BIG, head=lambda _: {})


def test_the_mirror_is_compared_with_the_pins():
    source = check_models.MODELS_RS.read_text(encoding="utf-8")
    assert check_models.mirror_release(source).endswith("/repos/albrones/whispy/releases/tags/models-1")
    asset = {"name": "model.onnx", "digest": f"sha256:{BIG.sha256}", "size": BIG.size}
    assert check_models.mirror_problems([BIG], {"assets": [asset]}) == []
    assert check_models.mirror_problems([BIG], {"assets": []}) == ["model.onnx: missing"]
    assert check_models.mirror_problems([BIG], {"assets": [{**asset, "digest": "sha256:0"}]})


def test_the_mirror_is_prepared_and_never_published(tmp_path, monkeypatch, capsys):
    spec = importlib.util.spec_from_file_location("mirror_models", ROOT / "scripts" / "mirror_models.py")
    mirror_models = importlib.util.module_from_spec(spec)
    monkeypatch.syspath_prepend(str(ROOT / "scripts"))
    spec.loader.exec_module(mirror_models)
    source = tmp_path / "model.onnx"
    source.write_bytes(b"hello\n")
    model = Model(source.as_uri(), hashlib.sha256(b"hello\n").hexdigest(), 6)
    folder = tmp_path / "out"
    mirror_models.prepare([model], folder)
    assert sorted(f.name for f in folder.iterdir()) == ["ATTRIBUTION.md", "SHA256SUMS", "model.onnx"]
    text = (folder / "ATTRIBUTION.md").read_text(encoding="utf-8")
    assert "CC-BY-4.0" in text and "NVIDIA" in text and "OpenAI" in text and "MIT" in text
    # Every pinned revision is the one the attribution names.
    models_rs = check_models.MODELS_RS.read_text(encoding="utf-8")
    assert all(revision in text for revision in re.findall(r"/resolve/([0-9a-f]{40})", models_rs))
    assert "subprocess" not in (ROOT / "scripts" / "mirror_models.py").read_text(encoding="utf-8")


def test_a_small_file_is_downloaded_and_hashed():
    small = Model("https://example.org/a/vocab.txt", hashlib.sha256(b"hello\n").hexdigest(), 6)
    git_id = {"x-linked-etag": '"' + "c" * 40 + '"', "x-linked-size": "6"}
    assert check_models.problem(small, head=lambda _: git_id, body=lambda _: b"hello\n") is None
    assert "another file" in check_models.problem(small, head=lambda _: {}, body=lambda _: b"hullo\n")
