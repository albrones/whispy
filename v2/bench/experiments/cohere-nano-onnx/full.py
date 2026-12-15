"""The full-precision model (CohereLabs/cohere-transcribe-2.0-nano, transformers, fp32,
CPU, greedy, French forced) on the same clips, to compare with the 4-bit ONNX run.

usage: python -I full.py <clip.wav>... > results/nano-full.tsv

Prints the cohere-nano-onnx TSV (file, seconds, transcript as JSON) after one
unreported warm-up run on the first clip. Needs torch and transformers from git
(the CohereAsr model is newer than the last release used here).
"""

import json
import os
import sys
import time

import soundfile as sf
import torch
from transformers import AutoModelForSpeechSeq2Seq, AutoProcessor

MODEL = "CohereLabs/cohere-transcribe-2.0-nano"


def main() -> None:
    torch.set_num_threads(os.cpu_count() or 1)
    processor = AutoProcessor.from_pretrained(MODEL)
    model = AutoModelForSpeechSeq2Seq.from_pretrained(MODEL, torch_dtype=torch.float32).eval()

    def transcribe(path: str) -> tuple[float, str]:
        audio, rate = sf.read(path, dtype="float32")
        assert rate == 16000 and audio.ndim == 1, f"{path}: needs 16 kHz mono"
        started = time.perf_counter()
        inputs = processor.apply_transcription_request(audio, language="fr")
        with torch.inference_mode():
            outputs = model.generate(**inputs)
        text = processor.decode(outputs, skip_special_tokens=True, audio_chunk_index=inputs["audio_chunk_index"])[0]
        return time.perf_counter() - started, text.strip()

    transcribe(sys.argv[1])
    for path in sys.argv[1:]:
        seconds, text = transcribe(path)
        print(f"{os.path.basename(path)}\t{seconds:.3f}s\t{json.dumps(text, ensure_ascii=False)}", flush=True)


if __name__ == "__main__":
    main()
