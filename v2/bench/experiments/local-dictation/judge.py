"""Judge a candidate against a reference on the average of the noisy passes.

usage: python -I judge.py <results-dir> <reference run> <candidate run>

Reads every results/<run>-*.tsv written by noisy_runs.sh (the plain pass and
the noisy ones). For each set (jargon sentences, speech clips) it averages
the WER over the passes; for the noise clips, the words invented. The
candidate passes when, on every set, its average is not worse than the
reference's by more than half a word per pass, and it invents no more words
on the noise clips than the reference (no margin: criterion « no invented
word »):

- a word the model writes right on some passes only (a near-tie, such as
  « webhook Slack ») moves a single pass by a whole word, but the average by
  far less; half a word lets such a coin toss through;
- a word the candidate always gets wrong where the reference got it right
  costs one word on every pass, twice the margin: it fails.

Prints aggregates only, never a clip's text. Exits 1 when the candidate fails.
"""

import glob
import json
import os
import statistics
import sys

import jiwer

# python -I leaves this folder off the path: score.py sits next to this file.
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from score import load, normalize  # noqa: E402

SETS = ("jargon", "speech")


def passes(results_dir, run):
    paths = sorted(glob.glob(os.path.join(results_dir, f"{run}-*.tsv")))
    if not paths:
        raise SystemExit(f"no {run}-*.tsv in {results_dir}: run noisy_runs.sh first")
    return [load(path) for path in paths]


def measure(rows):
    """Per set: (WER in %, reference words); for noise: invented words."""
    refs = {key: [] for key in SETS}
    hyps = {key: [] for key in SETS}
    invented = 0
    for name, (_, text) in rows.items():
        label = json.load(open(name + ".json", encoding="utf-8"))
        kind = label.get("kind", "jargon")
        if kind == "noise":
            invented += len(normalize(text).split())
            continue
        key = "jargon" if kind == "jargon" else "speech"
        refs[key].append(normalize(label.get("ref", "")))
        hyps[key].append(normalize(text))
    out = {}
    for key in SETS:
        if refs[key]:
            words = sum(len(ref.split()) for ref in refs[key])
            out[key] = (jiwer.wer(refs[key], hyps[key]) * 100, words)
    return out, invented


def summary(results_dir, run):
    measured = [measure(rows) for rows in passes(results_dir, run)]
    sets = {}
    for key in SETS:
        values = [m[key] for m, _ in measured if key in m]
        if values:
            sets[key] = ([wer for wer, _ in values], values[0][1])
    return sets, [invented for _, invented in measured]


def main():
    results_dir, reference, candidate = sys.argv[1:4]
    ref_sets, ref_invented = summary(results_dir, reference)
    cand_sets, cand_invented = summary(results_dir, candidate)
    print("| Set | Passes | Reference (mean, min–max) | Candidate (mean, min–max) | Margin | Verdict |")
    print("|---|---|---|---|---|---|")
    failed = False
    for key in SETS:
        if key not in ref_sets or key not in cand_sets:
            continue
        (ref, words), (cand, _) = ref_sets[key], cand_sets[key]
        margin = 100 * 0.5 / words
        ok = statistics.mean(cand) <= statistics.mean(ref) + margin
        failed |= not ok
        print(
            f"| {key} ({words} words) | {len(ref)} / {len(cand)} "
            f"| {statistics.mean(ref):.2f} % ({min(ref):.1f}–{max(ref):.1f}) "
            f"| {statistics.mean(cand):.2f} % ({min(cand):.1f}–{max(cand):.1f}) "
            f"| {margin:.2f} pt | {'not worse' if ok else 'WORSE'} |"
        )
    ok = statistics.mean(cand_invented) <= statistics.mean(ref_invented)
    failed |= not ok
    print(
        f"| noise (words invented) | {len(ref_invented)} / {len(cand_invented)} "
        f"| {statistics.mean(ref_invented):.2f} | {statistics.mean(cand_invented):.2f} "
        f"| none | {'not worse' if ok else 'WORSE'} |"
    )
    print()
    print("Verdict:", "the candidate is worse" if failed else "the candidate is not worse than the reference")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
