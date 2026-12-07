# Whispy vs other local dictation engines

Experiment for issue #85, run on 2026-12-04 on an Apple M1 Pro (32 GB), macOS
26.7. Only local solutions are compared: no audio left the Mac. Nothing in
Whispy's shipped code changed; the bench gained `banc --pipeline`, which runs
the app's own default pipeline on WAV files.

**Verdict: Whispy makes the fewest errors, but it is not the fastest.**
On the user's 21 labelled speech clips, Whispy has a 15.0 % WER, against
16.2 % for Apple's on-device dictation, 17.2 % for Parakeet through MLX and
18.3 % for whisper large-v3-turbo through whisper.cpp. On 5 tech-jargon
sentences, Whispy is also first: 2.7 % WER (2 errors in 74 words), against
16.2 % for Apple, which mangles the English terms. On the labelled clips, Apple's
on-device engine answers about twice as fast (median 0.18 s against 0.33 s)
for a fraction of the CPU. In daily use, the biggest single cost at the
stop of a dictation is not transcription at all: it is the paste, about
0.36 s per insertion (see "Where Whispy's delay goes").

## Corpus

- **The labelled clips of the bench** (`~/.whispy/bench`, see
  `banc --labelled`): the 35 reviewed clips, in the user's own voice, French
  with some English. 16 `chunk` clips (short passages V1 lost), 5 `dictation`
  clips (whole dictations, up to 46 s), and 14 `noise` clips (no speech: any
  word there is invented). 344 s of audio in all. They stay on the machine:
  this report and [`results/score.md`](results/score.md) hold aggregates
  only, never a clip's text.
- **5 tech-jargon sentences** ([`jargon.txt`](jargon.txt)): French with
  English tech terms, recorded once in the user's voice with
  [`record_jargon.sh`](record_jargon.sh) into `~/.whispy/bench-jargon/`
  (41 s, 74 words, outside Git). The sentences are public, so the terms each
  engine missed are listed below.

## Engines

| Run | Engine | Runtime | Notes |
|---|---|---|---|
| Whispy | Parakeet TDT 0.6b v3 int8, whisper small as fallback | ONNX Runtime and whisper.cpp, CPU (Whispy's) | `banc --pipeline`: the app's whole-dictation path (pieces at pauses, padding, gates, fallback, numbers in digits) |
| Apple on-device | `SpeechTranscriber` (macOS 26 Speech framework), `fr-FR` | system service `localspeechrecognition`, Neural Engine | [`apple.swift`](apple.swift); the on-device engine behind macOS dictation. Runs offline, no permission prompt |
| Parakeet (MLX) | the same Parakeet TDT 0.6b v3, bf16 | MLX, Apple GPU (`parakeet-mlx`) | [`mlx_run.py`](mlx_run.py) |
| whisper turbo (MLX) | whisper large-v3-turbo | MLX, Apple GPU (`mlx-whisper`) | French forced |
| whisper turbo (whisper.cpp) | whisper large-v3-turbo, ggml f16 | whisper.cpp 1.9.5 (Homebrew `whisper-server`), Metal | French forced, [`whispercpp_run.sh`](whispercpp_run.sh) |

Latency is one clip's transcription with the model already loaded (a
warm-up clip first), from the end of the audio to the text: the delay a
dictation's stop would see if it transcribed the whole clip. WER is computed
after normalization (lowercase, punctuation dropped, numbers spelled out in
French: [`score.py`](score.py)). CPU time and peak memory come from
`/usr/bin/time -l` over the whole run (model load included); GPU and Neural
Engine work is not counted as CPU.

## Results

| Run | WER, speech (21) | Words invented on noise (14) | Median latency, speech | p95 latency, speech | Max latency, all 35 | CPU time, whole run | Peak memory |
|---|---|---|---|---|---|---|---|
| **Whispy** | **15.0 %** | **0** | 0.33 s | 0.98 s | 2.33 s | 55.4 s | 1.80 GB |
| Apple on-device | 16.2 % | 3 | **0.18 s** | **0.57 s** | **0.68 s** | **≈ 6 s** | ≈ 0.12 GB (+ Neural Engine) |
| Parakeet (MLX) | 17.2 % | **0** | 0.28 s | 1.71 s | 2.39 s | 8.9 s | 1.27 GB |
| whisper turbo (MLX) | 19.4 % | 12 | 0.83 s | 3.75 s | 5.13 s | 9.6 s | 1.88 GB |
| whisper turbo (whisper.cpp) | 18.3 % | 32 | 0.84 s | 1.86 s | 2.15 s | 2.8 s | 2.01 GB |

On the 5 jargon sentences (74 words, model warm):

| Run | WER, jargon | Median latency | Terms missed |
|---|---|---|---|
| **Whispy** | **2.7 %** | 0.25 s | none (its 2 errors, « le warning », are shared by every engine) |
| Apple on-device | 16.2 % | 0.37 s | « poule request », « unoint », « Jason », « Aions », « d'Hocker », « registrie », « Webook », « Maine » |
| Parakeet (MLX) | 6.8 % | **0.22 s** | « registri », « Webook », « Maine » |
| whisper turbo (MLX) | 5.4 % | 0.73 s | « pool request », « registri » |
| whisper turbo (whisper.cpp) | 4.1 % | 0.81 s | « registri » |

The full tables, per clip kind, are in [`results/score.md`](results/score.md)
(labelled clips) and [`results/score-jargon.md`](results/score-jargon.md).

What the numbers say:

- **Whispy is at the level on accuracy**, and ahead: its pipeline (pieces at
  pauses, padding, fallback) does better than the same Parakeet model run
  alone through MLX (15.0 % vs 17.2 %). On 3 of the 16 lost chunks, Whispy's
  int8 Parakeet heard nothing and the whisper small fallback wrote the text;
  the other engines, MLX's bf16 Parakeet included, heard those 3 directly.
- **Tech jargon is Whispy's strong point**: every English term came out
  right, where Apple's French model writes them as French sounds. The same
  Parakeet through MLX (bf16) misses three terms that Whispy gets; this
  experiment does not tell whether Whispy's padding or its int8 export makes
  the difference.
- **No invented text on noise**, like Parakeet through MLX. Apple wrote 3
  words over the 14 noise clips; whisper turbo 12 through MLX and 32
  through whisper.cpp (whisper's known hallucinations on silence).
- **Whispy is slower than Apple and costs much more CPU.** Its ONNX
  Runtime runs on the CPU: 55 s of CPU for 344 s of audio, against 9 s for
  the same model on the GPU through MLX and about 6 s for Apple on the
  Neural Engine (whisper.cpp runs on the GPU through Metal: 2.8 s of CPU,
  but 0.84 s median latency).
- **Noise is Whispy's slow case**: when Parakeet hears nothing, the whisper
  fallback runs too, 0.55 to 2.3 s for an empty result, against 0.1 to 0.2 s
  elsewhere. In daily use this case is rare: 10 dictations out of 688 in
  `dictations.jsonl` (1.5 %) reached the fallback.

## Where Whispy's delay goes

Whispy keeps Parakeet loaded from the app's launch (load: 0.75 s with the
files in the disk cache; the whisper fallback loads on demand in about
0.8 s and is freed after 30 s unused, see `bench/REPORT.md`). So **loading
costs nothing at the stop of a dictation**. With « Type while speaking »
on, the stop only transcribes the tail not typed yet, then inserts it.
From the stop lines of `~/.whispy/v2/whispy2.log` (times only, issue #76):

| Stop step, since 2026-12-03 (paste through the clipboard), 65 stops | median | p95 |
|---|---|---|
| wait for the worker | 0.02 s | 0.74 s |
| last transcription | 0.25 s | 1.35 s |
| insertion, when there was text (37 stops) | **0.36 s** | 0.39 s |
| total, when there was text | 0.66 s | 1.42 s |

Before 2026-12-03 the same log shows the typing mode (« Copy to clipboard »
off): insertion took 0.00 s, and the stop total was 0.29 s median. Each
passage typed while speaking pays the same 0.36 s through the clipboard
(1,592 passages logged).

## Ways to improve, ranked by expected gain

1. **Paste without `osascript` and without waiting (≈ −0.35 s per
   insertion).** The clipboard paste spawns `osascript` to have System Events
   press ⌘V (≈ 0.2 s), then sleeps 150 ms before putting the old clipboard
   back (`v2/whispy2/src/mac/inserter.rs`). Posting ⌘V as a CGEvent from the
   private event source Whispy already uses for typing, and restoring the
   clipboard on another thread, should bring the insertion near the 0.00 s
   of typing mode: about half of the median stop (0.66 s → ≈ 0.3 s), and
   the same on every passage typed while speaking.
2. **Run Parakeet on the GPU or the Neural Engine (CPU ÷ 6, latency
   −15 % on short clips).** The same model costs 8.9 s of CPU through MLX
   against 55 s through ONNX Runtime on the CPU, and answers short clips in
   0.23 s instead of 0.32 s. The gain is mostly battery and heat during
   « Type while speaking », whose re-transcription passes cost about a third
   of the audio's duration in CPU. Leads: ONNX Runtime's CoreML execution
   provider (`ort` supports it), or a CoreML export. To measure before
   choosing: accuracy must stay at Whispy's 15.0 %.
3. **Make an empty result cheaper (≈ −1.5 s, on 1.5 % of dictations).**
   On noise, the fallback spends up to 2.3 s to return nothing. A stricter
   speech gate before the fallback, or a cap on the fallback's audio, would
   remove it, but the fallback also wrote the text of 3 lost chunks here:
   any change must keep them.

Apple's on-device engine is not a lead to adopt: it is not in Rust, not on
Linux, and makes more errors here. It does show the delay a local engine
can reach on this Mac.

## Limits of this experiment

- 21 speech clips: a WER gap of 1 or 2 points is a signal, not a proof.
  The jargon set is 5 sentences read once by one speaker.
- Latency is measured on whole clips. Apple's dictation and Whispy's
  « Type while speaking » both stream in real use, so their real delay at
  the stop is shorter than a whole clip's transcription; Whispy's own stop
  is measured from its log above.
- The Mac was not idle (a VM and Docker were running): absolute times carry
  noise, the ranking held on two runs of Apple's engine.
- Apple's memory is the `localspeechrecognition` process; the Neural
  Engine's own memory is not visible. MLX memory counts the unified GPU
  memory only in part.

## Judging a runtime change on average (issue #89)

A single pass cannot judge a change of engine or runtime. Parakeet hesitates
on some words, and a rounding change in ONNX Runtime can tip one of them.
Moving from ONNX Runtime 1.22 to 1.31 turned « webhook Slack » into
« webhookslack ». The cause is a near-tie between the tokens « ok » and
« oks » (0.4 logit apart), and 1.31 rounds its fp32 LayerNormalization
differently (by up to 1e-4; the int8 kernels are bit-identical). Under 1.22
itself, an inaudible noise writes « webhookslack » 6 times out of 20.

So a candidate is judged against the reference on the average of 11 passes,
over the 35 labelled clips and the 5 jargon sentences together:

- **Passes** ([`noisy_runs.sh`](noisy_runs.sh)): one plain pass, then 10
  passes with `banc --pipeline --noise 0.00001 --seed 1..10`. That is a
  uniform noise of 1e-5 of full scale, about −100 dBFS: far below any
  microphone's own noise, yet enough to tip the near-ties.
- **Rule** ([`judge.py`](judge.py)): on the jargon sentences and on the
  speech clips, the candidate's average WER may not exceed the reference's
  by more than **half a word per pass** (0.68 point on the 74 jargon words,
  0.08 point on the 628 speech words). A word that comes out right on some
  passes only moves the average by less than one word. A word the candidate
  always gets wrong, where the reference got it right, costs one word on
  every pass, twice the margin: it fails. The margin is strict. The averages
  themselves move by about one word from one set of seeds to the next.
- **Noise clips**: the candidate may not invent more words on average than
  the reference. There is no margin there.
- CPU time, memory and p95 latency come from one plain pass under
  `/usr/bin/time -l`, as above.

Measured on 2026-12-07, M1 Pro, with ONNX Runtime 1.22 (`ort` rc.10) as the
reference and 1.31 (`ort` rc.15) as the candidate, both with the int8 model on
the CPU:

| Set | 1.22: mean (min–max) | 1.31: mean (min–max) | Gap, words per pass | Margin | Verdict |
|---|---|---|---|---|---|
| Jargon (74 words) | 3.44 % (2.7–5.4) | 3.56 % (2.7–5.4) | +0.09 | 0.5 | not worse |
| Speech (628 words) | 14.56 % (13.9–15.8) | 14.64 % (13.9–15.6) | +0.46 | 0.5 | not worse |
| Noise clips, words invented | 0 | 0 | 0 | none | not worse |

| Plain pass, 35 clips | CPU (user+sys) | Peak memory | p95, speech |
|---|---|---|---|
| ONNX Runtime 1.22 | 54.3 s | 1.79 GB | 0.98 s |
| ONNX Runtime 1.31 | 36.8 s (−32 %) | 1.66 GB | 0.86 s |

```bash
# from v2/: the reference and the candidate, each built with its own runtime
ls ~/.whispy/bench-jargon/*.wav >> clips.txt   # the 35 labelled clips, then the 5 jargon sentences
bench/experiments/local-dictation/noisy_runs.sh <reference banc> ort122 clips.txt
bench/experiments/local-dictation/noisy_runs.sh target/release/banc ort131 clips.txt
python -I bench/experiments/local-dictation/judge.py bench/experiments/local-dictation/results ort122 ort131
```

## Reproduce

```bash
# from v2/: the Whispy run
cargo build --release --bin banc
for j in ~/.whispy/bench/*.json; do grep -q '"reviewed": *true' "$j" && echo "${j%.json}.wav"; done > clips.txt
/usr/bin/time -l target/release/banc --pipeline $(cat clips.txt) > results/whispy.tsv
# Apple on-device
swiftc -O -parse-as-library apple.swift -o apple && ./apple fr-FR $(cat clips.txt) > results/apple.tsv
# MLX (a venv with mlx-whisper parakeet-mlx jiwer num2words soundfile)
HF_HUB_OFFLINE=1 python -I mlx_run.py parakeet-mlx clips.txt > results/parakeet-mlx.tsv
HF_HUB_OFFLINE=1 python -I mlx_run.py mlx-whisper clips.txt > results/mlx-whisper.tsv
# whisper.cpp (ggml-large-v3-turbo.bin from ggerganov/whisper.cpp on Hugging Face)
./whispercpp_run.sh ggml-large-v3-turbo.bin clips.txt > results/whispercpp.tsv
python -I score.py results whispy apple parakeet-mlx mlx-whisper whispercpp > results/score.md
# jargon: the same runs on `ls ~/.whispy/bench-jargon/*.wav > jargon-clips.txt`, into results/j-<run>.tsv
python -I score.py results j-whispy j-apple j-parakeet-mlx j-mlx-whisper j-whispercpp > results/score-jargon.md
```

The `.tsv` files hold the transcripts of the user's voice: keep them out of
Git (only `results/score.md` is committed).
