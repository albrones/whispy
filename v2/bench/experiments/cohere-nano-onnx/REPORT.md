# Cohere Transcribe 2 Nano, 4-bit ONNX, from Rust

Experiment for issue #95, run on 2026-12-15 on an Apple M5 Pro (48 GB). Nothing
in Whispy's shipped code changed: a separate crate (this directory, outside the
`v2` workspace) runs the model, `banc --transcribe` runs Parakeet, and a separate
Python environment runs the full-precision model.

**Result: yes, #93 can start from this model.** Earshot's 4-bit export
([rjwittams/cohere-transcribe-2-nano-onnx-q4](https://huggingface.co/rjwittams/cohere-transcribe-2-nano-onnx-q4))
loads and runs from Rust with the `ort` crate Whispy already uses, on the CPU,
with no conversion. On 12 French clips its text is word-for-word the full
model's on 11, and one word apart on the 12th. The conversion step of #93 can
be skipped.

## What it takes

- **Crate:** `ort = "=2.0.0-rc.15"` (ONNX Runtime 1.31, CPU provider), the
  exact line of `whispy-core`. The graphs use ONNX Runtime contrib ops
  (`MatMulNBits`, `GroupQueryAttention`, `MultiHeadAttention`); the native CPU
  provider has them, so both `encoder.onnx` and `decoder.onnx` load as they are.
- **Files:** `encoder.onnx` + `.data` (241 MB) and `decoder.onnx` + `.data`
  (53 MB). The fp16 encoder, `decoder.bin` (Earshot's WebGPU decoder) and
  `align.onnx` (word timestamps) are not needed for text.
- **Not in the model repository:** the mel filterbank and the tokenizer. The
  export's README says so ("Tokenizer, mel filters and prompt construction live
  in the app"). They come from the Earshot Space (`assets/mel_filters.bin`,
  `assets/tokenizer.json`), which `scripts/export_assets.py` writes from the
  original model's processor.
- **Code to write (~300 lines here):** the log-mel features (pre-emphasis 0.97,
  512-point FFT, Hann 400, hop 160, 128 Slaney bands, per-band normalisation),
  a decode-only SentencePiece, the prompt
  (`▁ <|startofcontext|> <|startoftranscript|> <|pnc|> <|verbatim|> <|fr|>`,
  ids `13764 7 4 5 221 69`, the same as the model card's own test file), and a
  greedy loop over the decoder with its per-layer KV cache (`past_k_i`,
  `seqlens_k`, `total_seq_len`). All ported from Earshot's `src/features.ts`,
  `src/tokenizer.ts` and `src/asr.ts`, Apache 2.0.

## Corpus (12 clips, no personal data)

- **Bench references (10):** every French `sentence` and `long` clip of
  `v2/bench/reference/` (macOS `say`, voices Thomas and Jacques, 2 to 12 s).
  Synthetic voices, not dictations.
- **FLEURS (2):** the two French real-voice clips the model card ships for its
  own tests (`tests/audio/fr_fr-*.wav`, 10 s and 24 s), with the full model's
  expected transcript in `tests/samples.json`.

No dictation from `~/.whispy/` was used, and no audio is committed.

## Text

| clip | 4-bit ONNX (Rust) | full model | Parakeet |
|---|---|---|---|
| 8 bench sentences, 2 bench long | 10 / 10 identical to the full model | – | identical on 7; differs on 3 |
| fr-sentence-mixed | « sur **J-Hub** » | « sur **J-Hub** » | « sur **JEB** » (said: GitHub) |
| fr-sentence-numbers-annee | « En 2026 nous visons 10 % » | same | « En 2026, nous visons 10% » |
| fr-sentence-fixture | « Test 1-2-3, » | same | « Test 123, » |
| FLEURS 1765 (10 s) | identical to the full model and to the model card's transcript | | « d'**Azuncion** » for d'Asunción |
| FLEURS 1735 (24 s) | « le pinson **immigrant** » | « le pinson **émigrant** » (also the model card's) | « l'université de **Psalyn** », « Jospisa **Fortice** » |

The one 4-bit vs full difference is a single word on the longest clip, and the
4-bit word is the one the human reference has (« immigrant »). The exact lines
are in `results/`.

## Speed and memory

Warm model, one clip's features + encoder + greedy decode, ONNX Runtime CPU
provider for both engines (wall time from `results/*.tsv`):

| | 4-bit Nano (Rust) | Parakeet (`banc`, padded) |
|---|---|---|
| 8 sentences, 2.2 to 4.2 s: median | 0.116 s | 0.081 s |
| 8 sentences: slowest | 0.133 s | 0.092 s |
| fr-long-projet, 11.9 s | 0.324 s | 0.188 s |
| fr-long-vacances, 8.7 s | 0.271 s | 0.149 s |
| FLEURS 1765, 10 s | 0.267 s | 0.160 s |
| FLEURS 1735, 23.7 s | 0.740 s | 0.330 s |
| peak memory, the 10 bench clips | 520 MiB | 922 MiB |
| model load | 0.64 s | – |

Peak memory is `/usr/bin/time -l`'s maximum resident set size over the run.
On a ~3 s sentence the 4-bit model spends about 60 ms in the encoder and 45 ms
in the decoder (stderr of the run). The decoder loop here is naive: it copies
the cross K/V and the whole KV cache in and out of ONNX Runtime at every token;
binding them once (IoBinding) is the obvious first optimisation for #93.

The full model's times (`results/nano-full.tsv`, transformers fp32 on CPU,
1.3 to 2.1 s a clip) measure transformers' `generate`, not the model; they are
there only to show where its text came from.

## Limits

- 12 clips, French only, 10 of them synthetic voices: enough to say the
  4-bit export is faithful to the full model, not to rank it against Parakeet.
  That is #93's job, on Alexis's own dictations.
- One chunk only (clips under 35 s), no loop guard, no word timestamps.
- Not tried: Linux, Intel Macs (ONNX Runtime 1.22 there, which may lack some
  of these contrib ops), the CoreML provider.

## Reproduce

From this directory, on macOS:

```bash
bash fetch.sh                      # models/q4 (checked against manifest.json) and models/assets
cargo run --release -- models/q4 models/assets ../../reference/fr-sentence-*.wav ../../reference/fr-long-*.wav
(cd ../../.. && cargo run --release --bin banc -- --transcribe parakeet padded <the same clips>)
python -I full.py <the same clips>     # needs torch and transformers from git
```

`--lang auto` leaves the language slot of the prompt open, as Earshot does.
