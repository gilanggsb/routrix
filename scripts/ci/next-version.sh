#!/usr/bin/env bash
# Prints the release tag for the commit at HEAD, for example v0.2.0.
#
# Usage: scripts/ci/next-version.sh patch|minor|major
#
# - When HEAD already carries a release tag (vX.Y.Z), prints that tag, so a re-run
#   of a failed release publishes the same version instead of skipping one.
# - Otherwise bumps the newest vX.Y.Z tag in the repository by the given part.
# - With no release tag yet, the first release is v0.1.0 (v1.0.0 for major).
#
# Needs the tags fetched (actions/checkout with fetch-depth: 0).
set -euo pipefail

bump="${1:-patch}"
case "$bump" in
  patch | minor | major) ;;
  *)
    echo "next-version: unknown bump '$bump' (use patch, minor or major)" >&2
    exit 2
    ;;
esac

release_tags() {
  grep -E '^v(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$' || true
}

current="$(git tag --points-at HEAD | release_tags | sort -V | tail -n 1)"
if [ -n "$current" ]; then
  echo "$current"
  exit 0
fi

latest="$(git tag --list 'v*' | release_tags | sort -V | tail -n 1)"
if [ -z "$latest" ]; then
  if [ "$bump" = major ]; then
    echo "v1.0.0"
  else
    echo "v0.1.0"
  fi
  exit 0
fi

IFS=. read -r major minor patch <<<"${latest#v}"
case "$bump" in
  major) major=$((major + 1)) minor=0 patch=0 ;;
  minor) minor=$((minor + 1)) patch=0 ;;
  patch) patch=$((patch + 1)) ;;
esac
echo "v${major}.${minor}.${patch}"
