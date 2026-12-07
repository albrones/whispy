"""Score each run's transcripts against the labels next to the clips.

usage: python -I score.py <results-dir> <run>... > results/score.md

Reads results/<run>.tsv (clip path, seconds, ..., transcript as JSON) and the
`<clip>.json` label beside each clip ({"ref", "kind"}). Prints aggregates
only, never a clip's text: the labelled clips are the user's own voice.
Text is normalized before WER: NFKC, lowercase, numbers spelled out in
French (engines write some in digits), punctuation dropped, elisions split.
"""

import json
import os
import re
import statistics
import sys
import unicodedata

import jiwer
import soundfile as sf
from num2words import num2words


def normalize(text):
    text = unicodedata.normalize("NFKC", text).lower().replace("’", "'")
    text = re.sub(r"(\d+),(\d+)", r"\1 virgule \2", text)
    text = re.sub(r"\d+", lambda m: " " + num2words(int(m.group()), lang="fr") + " ", text)
    text = text.replace("%", " pour cent ")
    text = re.sub(r"[^\w']+", " ", text).replace("'", "' ").replace("-", " ")
    return " ".join(text.split())


def load(path):
    rows = {}
    for line in open(path, encoding="utf-8"):
        parts = line.rstrip("\n").split("\t")
        if len(parts) < 3:
            continue
        rows[parts[0].removesuffix(".wav")] = (float(parts[1].rstrip("s")), json.loads(parts[-1]))
    return rows


def main():
    results_dir, runs = sys.argv[1], sys.argv[2:]
    print("| Run | Set | Clips | WER | Words invented on noise | Median latency | p95 latency | Max latency | RTF |")
    print("|---|---|---|---|---|---|---|---|---|")
    for run in runs:
        rows = load(os.path.join(results_dir, run + ".tsv"))
        sets = {}
        for name, (secs, text) in rows.items():
            label = json.load(open(name + ".json", encoding="utf-8"))
            dur = sf.info(name + ".wav").duration
            kind = label.get("kind", "jargon")
            for key in (kind, "speech" if kind != "noise" else None, "all"):
                if key:
                    sets.setdefault(key, []).append((label.get("ref", ""), text, secs, dur, kind))
        for key in ("jargon", "chunk", "dictation", "speech", "noise", "all"):
            items = sets.get(key)
            if not items:
                continue
            speech = [(normalize(r), normalize(h)) for r, h, _, _, k in items if k != "noise"]
            wer = jiwer.wer([r for r, _ in speech], [h for _, h in speech]) * 100 if speech else None
            invented = sum(len(normalize(h).split()) for _, h, _, _, k in items if k == "noise")
            lat = sorted(s for _, _, s, _, _ in items)
            p95 = lat[min(len(lat) - 1, round(0.95 * (len(lat) - 1)))]
            rtf = sum(s for _, _, s, _, _ in items) / sum(d for _, _, _, d, _ in items)
            noise = str(invented) if any(k == "noise" for *_, k in items) else "—"
            print(
                f"| {run} | {key} | {len(items)} | {'—' if wer is None else f'{wer:.1f} %'} | {noise} | {statistics.median(lat):.2f} s | {p95:.2f} s | {lat[-1]:.2f} s | {rtf:.3f} |"
            )


if __name__ == "__main__":
    main()
