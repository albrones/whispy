#!/bin/bash
# Records the 5 tech-jargon sentences of jargon.txt once, in your voice, next to
# their labels, outside Git: ~/.whispy/bench-jargon/jargon-0N.{wav,json}.
# Each recording stops on Ctrl-C. Needs sox (`brew install sox`) and the
# microphone permission for the terminal.
set -u
here=$(cd "$(dirname "$0")" && pwd)
out=${1:-$HOME/.whispy/bench-jargon}
mkdir -p "$out" && chmod 700 "$out"
n=0
while IFS= read -r sentence; do
  n=$((n + 1)); id=$(printf 'jargon-%02d' "$n")
  printf '\n%s — read it, then press Ctrl-C:\n  %s\n' "$id" "$sentence"
  read -r -p "Enter to start recording… " < /dev/tty
  trap 'true' INT
  rec -q -c 1 -r 16000 -b 16 "$out/$id.wav"
  trap - INT
  python3 -c 'import json,sys; print(json.dumps({"ref": sys.argv[1], "kind": "jargon", "reviewed": True}, ensure_ascii=False))' "$sentence" > "$out/$id.json"
done < "$here/jargon.txt"
printf '\n%d sentences in %s\n' "$n" "$out"
