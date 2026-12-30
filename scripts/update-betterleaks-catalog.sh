#!/usr/bin/env bash
# Vendor the Betterleaks catalog into apps/server/assets/privacy/.
#
# Usage:
#   scripts/update-betterleaks-catalog.sh <7-40 hex commit>   fetch from github.com/betterleaks/betterleaks
#   scripts/update-betterleaks-catalog.sh <local-repo-dir>  copy from a local checkout (read only)
#
# Nothing from the source is executed. Update the pinned counts in
# apps/server/src/features/privacy/catalog/tests.rs afterwards.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
DEST="$ROOT/apps/server/assets/privacy"
RAW="https://raw.githubusercontent.com/betterleaks/betterleaks"

if [ "$#" -ne 1 ]; then
  echo "usage: $0 <7-40 hex commit | local-repo-dir>" >&2
  exit 2
fi
SRC="$1"

TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT

if [[ "$SRC" =~ ^[0-9a-f]{7,40}$ ]]; then
  for pair in "config/betterleaks.toml:betterleaks.toml" "LICENSE:LICENSE-betterleaks"; do
    curl --fail --silent --show-error --location --proto '=https' --max-time 60 \
      --output "$TMP/${pair#*:}" "$RAW/$SRC/${pair%%:*}"
  done
elif [ -d "$SRC" ]; then
  cp "$SRC/config/betterleaks.toml" "$TMP/betterleaks.toml"
  cp "$SRC/LICENSE" "$TMP/LICENSE-betterleaks"
else
  echo "error: '$SRC' is not a lowercase hex commit (7-40 chars) or a directory" >&2
  exit 2
fi

# Sanity check before replacing the vendored files.
RULES="$(grep -c '^\[\[rules\]\]' "$TMP/betterleaks.toml" || true)"
if [ "$RULES" -lt 1 ]; then
  echo "error: no rules found in downloaded catalog" >&2
  exit 1
fi
FILTERS="$(grep -c '^filter = ' "$TMP/betterleaks.toml" || true)"

mkdir -p "$DEST"
cp "$TMP/betterleaks.toml" "$DEST/betterleaks.toml"
cp "$TMP/LICENSE-betterleaks" "$DEST/LICENSE-betterleaks"

# The first `filter =` is the global one, not a rule filter.
echo "rules: $RULES"
echo "filters: $FILTERS (1 global + $((FILTERS - 1)) rule filters)"
