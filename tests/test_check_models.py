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


def test_a_small_file_is_downloaded_and_hashed():
    small = Model("https://example.org/a/vocab.txt", hashlib.sha256(b"hello\n").hexdigest(), 6)
    git_id = {"x-linked-etag": '"' + "c" * 40 + '"', "x-linked-size": "6"}
    assert check_models.problem(small, head=lambda _: git_id, body=lambda _: b"hello\n") is None
    assert "another file" in check_models.problem(small, head=lambda _: {}, body=lambda _: b"hullo\n")
