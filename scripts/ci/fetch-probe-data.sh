#!/usr/bin/env bash
set -euo pipefail

EXPECTED_SHA256="b0c1e55c6c35c8679cc2ce88d5804b407b60af3dc7d1fd2934269705dc89eb47"
TARGET_DIR="${1:-${PROBE_DATA_DIR:-.routrix/probe-reference}}"

sha256_file() {
  if command -v sha256sum >/dev/null 2>&1; then
    sha256sum "$1" | awk '{print $1}'
  else
    shasum -a 256 "$1" | awk '{print $1}'
  fi
}

mkdir -p "$TARGET_DIR"

if [[ -f "$TARGET_DIR/unified_bank.json" && -f "$TARGET_DIR/shared_detector.bin" ]]; then
  ACTUAL="$(sha256_file "$TARGET_DIR/shared_detector.bin")"
  if [[ "$ACTUAL" == "$EXPECTED_SHA256" ]]; then
    echo "Probe reference data already cached and verified ($EXPECTED_SHA256)."
    exit 0
  fi
fi

TMP_DIR="$(mktemp -d)"
trap 'rm -rf "$TMP_DIR"' EXIT

fetch_from() {
  local base="$1"
  echo "Fetching probe reference data from $base..."
  curl -fsSL --max-time 20 "${base}bundle.json" -o "$TMP_DIR/bundle.json"
  local parts
  parts="$(python3 -c '
import json, sys
b = json.load(open(sys.argv[1]))
f = b["files"]["shared_detector.bin"]
if f["sha256"].lower() != sys.argv[2]:
    sys.exit("bundle sha256 mismatch: " + f["sha256"] + " != " + sys.argv[2])
for p in f["parts"]:
    print(p)
' "$TMP_DIR/bundle.json" "$EXPECTED_SHA256")"

  : > "$TMP_DIR/detector.zst"
  while IFS= read -r part; do
    [[ -z "$part" ]] && continue
    curl -fsSL --max-time 120 "${base}chunks/${part}" >> "$TMP_DIR/detector.zst"
  done <<< "$parts"

  zstd -d -q "$TMP_DIR/detector.zst" -o "$TMP_DIR/shared_detector.bin"
  local actual
  actual="$(sha256_file "$TMP_DIR/shared_detector.bin")"
  if [[ "$actual" != "$EXPECTED_SHA256" ]]; then
    echo "ERROR: decompressed sha256 $actual != $EXPECTED_SHA256" >&2
    return 1
  fi

  chmod 600 "$TMP_DIR/bundle.json" "$TMP_DIR/shared_detector.bin"
  mv "$TMP_DIR/shared_detector.bin" "$TARGET_DIR/shared_detector.bin"
  mv "$TMP_DIR/bundle.json" "$TARGET_DIR/unified_bank.json"
  echo "Probe reference data verified and cached in $TARGET_DIR."
}

if ! fetch_from "https://lm.ikale.io/data/"; then
  echo "Primary source failed, trying mirror..." >&2
  fetch_from "https://cdn.jsdmirror.com/npm/lmfpd-data@latest/"
fi
