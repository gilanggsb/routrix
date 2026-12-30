#!/usr/bin/env bash
# Tests the update helper (deploy/update-*.sh) with fake docker, curl, systemctl
# and friends on PATH. Everything happens in a temp dir: no root, no network, no
# Docker daemon.
#
# Usage: scripts/tests/update-helper.sh
set -uo pipefail

root="$(cd "$(dirname "$0")/../.." && pwd)"
tmp="$(cd "$(mktemp -d)" && pwd -P)"
trap 'rm -rf "$tmp"' EXIT
export FAKES="$root/scripts/tests/update-helper-fakes"
failed=0
case_name=""

repo=ghcr.io/gilanggsb/routrix
old_digest=sha256:$(printf '1%.0s' {1..64})
new_digest=sha256:$(printf '2%.0s' {1..64})

fail() {
  echo "FAIL: $case_name: $*" >&2
  failed=1
}

# The copied scripts run through `bash`: macOS can take seconds to assess each
# newly created executable.

# --- one fresh deployment per case ---------------------------------------

new_case() { # new_case <name> [project] [volume]
  case_name="$1"
  project="${2:-routrix}"
  volume="${3:-routrix-data}"
  dir="$tmp/$(printf '%s' "$1" | tr -c 'a-z0-9' '-')"
  export FAKE="$dir/fake"
  deploy="$dir/deploy"
  dest="$dir/root"
  unit="$project-updater"
  base="$dest/var/lib/$unit"
  mkdir -p "$FAKE/volumes/$volume" "$deploy/lib" "$dest/etc/systemd/system"
  cp "$root"/deploy/compose.yaml "$root"/deploy/compose.updater.yaml "$root"/deploy/update-*.sh \
    "$root"/deploy/update-helper.service "$root"/deploy/update-helper.path "$deploy/"
  cp "$root/scripts/lib/prompt.sh" "$deploy/lib/"
  printf 'ROUTRIX_VERSION=1.0.0\nROUTRIX_ORIGIN=http://127.0.0.1:20127\n' >"$deploy/.env"
  [ "$project" = routrix ] || echo "COMPOSE_PROJECT_NAME=$project" >>"$deploy/.env"
  [ "$volume" = routrix-data ] || echo "ROUTRIX_DATA_VOLUME=$volume" >>"$deploy/.env"
  chmod 640 "$deploy/.env"
  echo old-data >"$FAKE/volumes/$volume/db"
  # What the fakes report.
  echo "$volume" >"$FAKE/mounted-volume"
  echo v1.1.0 >"$FAKE/latest-tag"
  echo "$new_digest" >"$FAKE/registry-digest"
  echo "1.0.0 1 $old_digest" >"$FAKE/image-old"
  echo "1.1.0 1 $new_digest" >"$FAKE/image-new"
  echo old >"$FAKE/container-image"
  echo running >"$FAKE/container-state"
  : >"$FAKE/log"
}

installer() { # installer <install|uninstall>
  PATH="$FAKES:$PATH" DESTDIR="$dest" bash "$deploy/update-install.sh" "$1" >"$dir/install.out" 2>&1
}

install_ok() {
  installer install || fail "install failed: $(cat "$dir/install.out")"
  : >"$FAKE/log"
}

run_helper() {
  local lib="$dest/usr/local/libexec/$unit"
  PATH="$FAKES:$PATH" bash "$lib/update-helper.sh" "$lib/config" >"$dir/helper.out" 2>&1
  helper_status=$?
}

request() { touch "$base/request/request"; }

update() {
  request
  run_helper
}

# --- assertions ----------------------------------------------------------

status_field() { sed -n "s/.*\"$1\":\"\{0,1\}\([^\",}]*\).*/\1/p" "$base/status/status.json"; }

expect_status() { # expect_status <state> <step> <message part>
  local got
  got="$(cat "$base/status/status.json" 2>/dev/null)"
  [ "$(status_field state)" = "$1" ] || fail "state is not $1: $got / $(tail -n 5 "$dir/helper.out")"
  [ "$(status_field step)" = "$2" ] || fail "step is not $2: $got"
  case "$got" in *"$3"*) ;; *) fail "message lacks '$3': $got" ;; esac
}

logged() { grep -qF -- "$1" "$FAKE/log"; }
expect_log() { logged "$1" || fail "expected call: $1"; }
expect_no_log() { ! logged "$1" || fail "unexpected call: $1"; }

env_value() { sed -n "s/^$1=//p" "$deploy/.env"; }
data() { cat "$FAKE/volumes/$volume/db"; }
# shellcheck disable=SC2012 # ls is the portable way to read a mode
file_mode() { ls -ld "$1" | cut -c1-10; }
backup_count() { find "$deploy/backups" -name '*.tar.gz' 2>/dev/null | wc -l | tr -d ' '; }

# A failure before "stop" must leave the running app and its settings alone.
expect_untouched() {
  expect_no_log "compose stop"
  expect_no_log "compose up"
  [ "$(cat "$FAKE/container-state")" = running ] || fail "app is not running"
  [ "$(env_value ROUTRIX_VERSION)" = 1.0.0 ] || fail ".env changed"
  [ "$(data)" = old-data ] || fail "data changed"
  [ "$(backup_count)" = 0 ] || fail "a backup was made"
  [ ! -e "$base/private/marker" ] || fail "marker left behind"
}

# shellcheck source=scripts/tests/update-helper-fakes/cases.bash
. "$FAKES/cases.bash"

[ "$failed" -eq 0 ] && echo "update-helper: all tests passed"
exit "$failed"
