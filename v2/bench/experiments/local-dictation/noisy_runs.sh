#!/usr/bin/env bash
# The noisy passes that judge a change of engine or runtime "on average"
# (issue #89): one plain pass, then RUNS passes with an inaudible noise added
# (banc --pipeline --noise), over the labelled clips and the jargon
# sentences together. A near-tie in the model can flip one word on a single
# pass (« webhook Slack » / « webhookslack »): the average over the passes
# is what judge.py compares.
#
# usage: ./noisy_runs.sh <banc binary> <run name> <clips.txt>
#   writes results/<run>-plain.tsv and results/<run>-s1.tsv ... -s<RUNS>.tsv
#   (transcripts of the user's voice: keep them out of Git)
# then:  python -I judge.py results <reference run> <candidate run>
set -euo pipefail

RUNS=10
# 1e-5 of full scale, about -100 dBFS: far below any microphone's own noise,
# yet enough to tip the model's near-ties one way or the other.
NOISE=0.00001

[ "$#" -eq 3 ] || { echo "usage: $0 <banc binary> <run name> <clips.txt>" >&2; exit 2; }
BANC="$(cd "$(dirname "$1")" && pwd)/$(basename "$1")" RUN="$2"
CLIPS="$(cd "$(dirname "$3")" && pwd)/$(basename "$3")"
cd "$(dirname "$0")"
mkdir -p results
"$BANC" --pipeline $(cat "$CLIPS") > "results/$RUN-plain.tsv"
for seed in $(seq 1 "$RUNS"); do
    "$BANC" --pipeline --noise "$NOISE" --seed "$seed" $(cat "$CLIPS") > "results/$RUN-s$seed.tsv"
done
