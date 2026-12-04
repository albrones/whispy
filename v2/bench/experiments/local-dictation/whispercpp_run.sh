#!/bin/bash
# usage: whispercpp_run.sh <model.bin> <clips.txt> > whispercpp.tsv  (stderr: server log + time -l)
# whisper.cpp's own server on 127.0.0.1, model loaded once; one request per clip, timed by curl.
set -eu
model=$1; listing=$2; port=8178
/usr/bin/time -l whisper-server -m "$model" -l fr --host 127.0.0.1 --port $port -nt >&2 2>&1 &
pid=$!
until curl -s -o /dev/null "http://127.0.0.1:$port/"; do sleep 0.2; done
req(){ curl -s -w '\t%{time_total}' -F file=@"$1" -F response_format=json -F temperature=0 "http://127.0.0.1:$port/inference"; }
req "$(head -1 "$listing")" > /dev/null
while read -r f; do
  out=$(req "$f"); secs=${out##*$'\t'}; body=${out%$'\t'*}
  printf '%s\t%ss\t%s\n' "$f" "$secs" "$(printf '%s' "$body" | python3 -c 'import json,sys; print(json.dumps(json.load(sys.stdin)["text"].strip(), ensure_ascii=False))')"
done < "$listing"
kill -INT $(pgrep -P $pid) 2>/dev/null || kill $pid; wait $pid || true
