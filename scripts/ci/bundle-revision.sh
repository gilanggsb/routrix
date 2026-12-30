#!/usr/bin/env bash
# Prints the deploy bundle revision of a compose file: its top-level
# "x-bundle-revision: N" line. The release workflow puts it on the image as the
# label io.routrix.bundle-revision. See docs/releasing.md for when to bump it.
#
# Usage: scripts/ci/bundle-revision.sh deploy/compose.yaml
set -euo pipefail

file="${1:?usage: bundle-revision.sh <compose file>}"

value="$(sed -n 's/^x-bundle-revision:[[:space:]]*//p' "$file")"
if ! [[ "$value" =~ ^[1-9][0-9]*$ ]]; then
  echo "bundle-revision: $file needs exactly one 'x-bundle-revision: N' line, N a positive integer (got '$value')" >&2
  exit 1
fi
echo "$value"
