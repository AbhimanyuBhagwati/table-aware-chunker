#!/bin/bash
# Download everything the programs need. Safe to run again: finished files are kept.
set -eo pipefail
cd "$(dirname "$0")"
get() { [ -s "$2" ] || { mkdir -p "$(dirname "$2")"; echo "get $2"; curl -fL --retry 5 --progress-bar -o "$2.part" "$1"; mv "$2.part" "$2"; }; }
model() { for f in config.json tokenizer.json model.safetensors; do get "https://huggingface.co/$1/resolve/main/$f" "models/$(basename "$1")/$f"; done; }
python3 -m venv envs/py; envs/py/bin/pip install -q numpy matplotlib
envs/py/bin/python experiments/fetch_filings.py   # 55 annual reports, 271 MB
model BAAI/bge-small-en-v1.5
