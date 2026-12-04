"""Transcribe the clips with an MLX engine (Apple GPU), model warm.

usage: HF_HUB_OFFLINE=1 python -I mlx_run.py <mlx-whisper|parakeet-mlx> <clips.txt> > results/<engine>.tsv

One line per clip: path, seconds (transcription only, model loaded), text as JSON.
Models come from the local Hugging Face cache: mlx-community/whisper-large-v3-turbo
(French forced, no conditioning on previous text) and mlx-community/parakeet-tdt-0.6b-v3.
The first clip is transcribed once before the timed pass, to warm the model up.
"""

import glob
import json
import os
import sys
import time
from collections.abc import Callable

WHISPER_CACHE = "~/.cache/huggingface/hub/models--mlx-community--whisper-large-v3-turbo/snapshots/*"


def load(engine: str) -> Callable[[str], str]:
    if engine == "mlx-whisper":
        import mlx_whisper

        repo = glob.glob(os.path.expanduser(WHISPER_CACHE))[0]

        def whisper(path: str) -> str:
            result = mlx_whisper.transcribe(path, path_or_hf_repo=repo, language="fr", condition_on_previous_text=False)
            return result["text"].strip()

        return whisper
    from parakeet_mlx import from_pretrained

    model = from_pretrained("mlx-community/parakeet-tdt-0.6b-v3")

    def parakeet(path: str) -> str:
        return model.transcribe(path).text.strip()

    return parakeet


def main() -> None:
    engine, listing = sys.argv[1], sys.argv[2]
    files = [line.strip() for line in open(listing, encoding="utf-8") if line.strip()]
    started = time.time()
    run = load(engine)
    run(files[0])
    print(f"load+warmup\t{time.time() - started:.2f}s", file=sys.stderr)
    for path in files:
        begin = time.time()
        text = run(path)
        print(f"{path}\t{time.time() - begin:.3f}s\t{json.dumps(text, ensure_ascii=False)}", flush=True)


if __name__ == "__main__":
    main()
