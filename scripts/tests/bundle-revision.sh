#!/usr/bin/env bash
# Tests scripts/ci/bundle-revision.sh.
#
# Usage: scripts/tests/bundle-revision.sh
set -euo pipefail

root="$(cd "$(dirname "$0")/../.." && pwd)"
script="$root/scripts/ci/bundle-revision.sh"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
failed=0

# check <name> <compose content> <expected output, empty when it must fail>
check() {
  local name="$1" expected="$3" output status=0
  printf '%b' "$2" >"$tmp/compose.yaml"
  output="$("$script" "$tmp/compose.yaml" 2>/dev/null)" || status=$?
  if [ -n "$expected" ]; then
    [ "$status" -eq 0 ] && [ "$output" = "$expected" ] && return 0
  else
    [ "$status" -ne 0 ] && [ -z "$output" ] && return 0
  fi
  echo "FAIL: $name (status $status, output '$output')" >&2
  failed=1
}

check "reads the value" 'name: routrix\nx-bundle-revision: 3\n' 3
check "reads two digits" 'x-bundle-revision: 12\n' 12
check "missing" 'name: routrix\n' ""
check "empty" 'x-bundle-revision:\n' ""
check "not a number" 'x-bundle-revision: two\n' ""
check "zero" 'x-bundle-revision: 0\n' ""
check "quoted" 'x-bundle-revision: "1"\n' ""
check "trailing text" 'x-bundle-revision: 1a\n' ""
check "indented key" 'services:\n  x-bundle-revision: 1\n' ""
check "two lines" 'x-bundle-revision: 1\nx-bundle-revision: 2\n' ""

if "$script" "$tmp/none.yaml" >/dev/null 2>&1; then
  echo "FAIL: a missing file must fail" >&2
  failed=1
fi

if ! "$script" "$root/deploy/compose.yaml" >/dev/null; then
  echo "FAIL: deploy/compose.yaml has no valid revision" >&2
  failed=1
fi

[ "$failed" -eq 0 ] && echo "bundle-revision: all tests passed"
exit "$failed"
