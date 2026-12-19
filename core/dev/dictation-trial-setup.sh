#!/usr/bin/env bash
# The recordings core/dev/dictation-trial.py hears (research note 65): the test half of DisfluencySpeech (amaai-lab on
# Hugging Face, Apache-2.0; 250 recordings, 71 MB), made into 16 kHz mono WAVs with their transcripts beside them.
# Downloaded once; a Python of its own (uv) reads the Parquet file. Needs uv and ffmpeg.
set -euo pipefail
CACHE="$HOME/.cache/demido-voice-trial"
SET="$CACHE/disfluency-speech"
mkdir -p "$SET/wav"
[ -f "$SET/test-0000.parquet" ] || curl -sfL -o "$SET/test-0000.parquet" \
  "https://huggingface.co/datasets/amaai-lab/DisfluencySpeech/resolve/refs%2Fconvert%2Fparquet/default/test/0000.parquet"
[ -x "$CACHE/venv/bin/python" ] || uv venv -q --python 3.14 "$CACHE/venv"
VIRTUAL_ENV="$CACHE/venv" uv pip install -q pyarrow
"$CACHE/venv/bin/python" -I - "$SET" <<'PY'
import json, os, subprocess, sys
import pyarrow.parquet as pq
SET = sys.argv[1]
meta = []
for i, r in enumerate(pq.read_table(f"{SET}/test-0000.parquet").to_pylist()):
    raw, wav = f"{SET}/wav/{i:03d}.src", f"{SET}/wav/{i:03d}.wav"
    if not os.path.exists(wav):
        open(raw, "wb").write(r["audio"]["bytes"])
        subprocess.run(["ffmpeg", "-loglevel", "error", "-y", "-i", raw, "-ac", "1", "-ar", "16000", "-sample_fmt", "s16", wav], check=True)
        os.remove(raw)
    meta.append({k: r[k] for k in ("transcript_annotated", "transcript_a", "transcript_b", "transcript_c")} | {"wav": f"{i:03d}.wav"})
json.dump(meta, open(f"{SET}/test.json", "w"), indent=1)
print(len(meta), "recordings in", SET)
PY
