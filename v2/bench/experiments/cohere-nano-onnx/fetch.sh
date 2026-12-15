#!/usr/bin/env bash
# Download what cohere-nano-onnx needs, into models/ next to this script:
# Earshot's 4-bit ONNX export (encoder and decoder only, ~294 MB) and its
# mel filterbank and tokenizer, then check the model files against the
# export's manifest.json. Usage: bash fetch.sh
set -euo pipefail
cd "$(dirname "$0")"
mkdir -p models/q4 models/assets

model=https://huggingface.co/rjwittams/cohere-transcribe-2-nano-onnx-q4/resolve/main
for file in manifest.json encoder.onnx encoder.onnx.data decoder.onnx decoder.onnx.data; do
  [ -s "models/q4/$file" ] || curl -fsSL -o "models/q4/$file" "$model/$file"
done
for file in encoder.onnx encoder.onnx.data decoder.onnx decoder.onnx.data; do
  want=$(python3 -c 'import json, sys; print(json.load(open(sys.argv[1]))["files"][sys.argv[2]]["sha256"])' models/q4/manifest.json "$file")
  got=$(shasum -a 256 "models/q4/$file" | cut -d' ' -f1)
  [ "$want" = "$got" ] || { echo "$file: sha256 mismatch" >&2; exit 1; }
done

space=https://huggingface.co/spaces/rjwittams/earshot/resolve/main/assets
for file in mel_filters.bin tokenizer.json; do
  [ -s "models/assets/$file" ] || curl -fsSL -o "models/assets/$file" "$space/$file"
done
echo "models/q4 and models/assets ready"
