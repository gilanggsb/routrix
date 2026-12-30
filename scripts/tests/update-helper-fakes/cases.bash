# Test cases of scripts/tests/update-helper.sh, which defines the helpers.
# shellcheck shell=bash
# shellcheck disable=SC2154 # set by new_case in update-helper.sh
# shellcheck disable=SC2012,SC2016 # commands in single quotes are evaluated later

# Runs the helper so that the fake docker can signal it.
run_killable() {
  local lib="$dest/usr/local/libexec/$unit"
  # shellcheck disable=SC2016 # expanded by the inner shell
  PATH="$FAKES:$PATH" bash -c 'echo $$ >"$FAKE/helper-pid"; exec bash "$0" "$@"' \
    "$lib/update-helper.sh" "$lib/config" >"$dir/helper.out" 2>&1
  helper_status=$?
}

interrupted_update() { # interrupted_update <command> <signal>
  echo "$1 $2" >"$FAKE/kill-on"
  request
  run_killable 2>/dev/null
  [ -e "$base/private/marker" ] || fail "no marker after the interruption: $(cat "$dir/helper.out")"
  : >"$FAKE/log"
}

expect_rolled_back() {
  expect_status rolled_back rollback "previous version"
  [ "$(data)" = old-data ] || fail "data was not restored: $(data)"
  [ "$(cat "$FAKE/container-image")" = old ] || fail "old image is not running"
  [ "$(cat "$FAKE/container-state")" = running ] || fail "app is not running"
  [ "$(env_value ROUTRIX_VERSION)" = 1.0.0 ] || fail ".env not restored: $(env_value ROUTRIX_VERSION)"
  [ "$(backup_count)" = 1 ] || fail "backup is gone"
  [ ! -e "$base/private/marker" ] || fail "marker left behind"
}

expect_succeeded() {
  expect_status succeeded null "Updated"
  [ "$(env_value ROUTRIX_VERSION)" = "1.1.0@$new_digest" ] || fail "not pinned: $(env_value ROUTRIX_VERSION)"
  [ "$(cat "$FAKE/container-image")" = new ] || fail "new image is not running"
  [ ! -e "$base/private/marker" ] || fail "marker left behind"
}

# --- success -------------------------------------------------------------

new_case "successful update"
install_ok
update
expect_succeeded
[ "$helper_status" = 0 ] || fail "exit $helper_status"
[ "$(data)" = new-data ] || fail "new version did not start"
[ ! -e "$base/request/request" ] || fail "request left"
[ "$(backup_count)" = 1 ] || fail "no backup"
backup="$(find "$deploy/backups" -name '*.tar.gz')"
[ "$(file_mode "$backup")" = "-rw-------" ] || fail "backup mode $(file_mode "$backup")"
# make backup, run by the folder's owner, must still be able to write there.
expect_log "chown $(ls -ldn "$deploy" | awk '{print $3 ":" $4}') $deploy/backups"
[ "$(tar -xzOf "$backup" ./db)" = old-data ] || fail "backup lacks the old data"
[ "$(file_mode "$deploy/.env")" = "-rw-r-----" ] || fail ".env mode $(file_mode "$deploy/.env")"
[ "$(file_mode "$base/status/status.json")" = "-rw-r--r--" ] || fail "status is not world-readable"
[ "$(status_field from)" = 1.0.0 ] && [ "$(status_field to)" = 1.1.0 ] || fail "from/to wrong"
expect_log "pull $repo@$new_digest"
expect_log "--certificate-oidc-issuer https://token.actions.githubusercontent.com --certificate-identity https://github.com/gilanggsb/routrix/.github/workflows/release.yml@refs/heads/main $repo@$new_digest"
cosign_call="$(grep 'sigstore/cosign/cosign' "$FAKE/log")"
case "$cosign_call" in
  *cosign:v3.1.6@sha256:7d08ec40d6f6fd9ced81a498c367ee6d4dd90d73218f58a791f78661bdbef769*) ;;
  *) fail "cosign image is not pinned: $cosign_call" ;;
esac
case "$cosign_call" in *" -v "* | *docker.sock*) fail "cosign got a mount: $cosign_call" ;; esac
order="$(grep -oE '^docker pull |compose stop|tar -czf|compose up' "$FAKE/log" | tr '\n' ,)"
[ "$order" = "docker pull ,compose stop,tar -czf,compose up," ] || fail "wrong order: $order"

new_case "second deployment" routrix-test routrix-test-data
install_ok
for file in routrix-test-updater.service routrix-test-updater.path; do
  [ -f "$dest/etc/systemd/system/$file" ] || fail "no unit $file"
done
update
expect_succeeded
expect_log "-v routrix-test-data:/data:ro"
expect_log "compose stop routrix project=routrix-test"
expect_no_log "-v routrix-data:"
expect_no_log "project=routrix "

# --- failures before the app is stopped ----------------------------------

pre_stop() { # pre_stop <name> <step> <message part> <setup command>
  new_case "$1"
  install_ok
  eval "$4"
  update
  expect_status failed "$2" "$3"
  expect_untouched
  [ ! -e "$base/request/request" ] || fail "request left"
  [ "$helper_status" = 0 ] || fail "exit $helper_status"
}

pre_stop "bad signature" verify "signature" 'touch "$FAKE/cosign-fails"'
expect_no_log "pull $repo"
pre_stop "downgrade" check "No newer" 'echo v0.9.0 >"$FAKE/latest-tag"'
expect_no_log cosign
pre_stop "same version" check "No newer" 'echo v1.0.0 >"$FAKE/latest-tag"'
pre_stop "odd tag" check "latest release" 'echo "v1.1.0-rc1" >"$FAKE/latest-tag"'
pre_stop "github down" check "latest release" 'touch "$FAKE/github-down"'
pre_stop "registry down" verify "digest" 'touch "$FAKE/registry-down"'
pre_stop "bad digest" verify "digest" 'echo "sha256:abc" >"$FAKE/registry-digest"'
pre_stop "pull fails" download "download" 'touch "$FAKE/pull-fails"'
pre_stop "version label mismatch" download "labels" 'echo "1.0.5 1 $new_digest" >"$FAKE/image-new"'
pre_stop "bundle revision mismatch" download "new deploy bundle" 'echo "1.1.0 2 $new_digest" >"$FAKE/image-new"'
pre_stop "disk full" download "disk space" 'echo 1000 >"$FAKE/df-kb"'
pre_stop "large data" download "disk space" 'echo 20000000 >"$FAKE/du-kb"'
pre_stop "other image repository" check "ROUTRIX_IMAGE" 'echo ROUTRIX_IMAGE=example.com/evil >>"$deploy/.env"'
pre_stop "other mounted volume" check "data volume" 'echo another >"$FAKE/mounted-volume"'
pre_stop "project changed" check "install-updater" 'echo COMPOSE_PROJECT_NAME=other >>"$deploy/.env"'
pre_stop "local build" check "running version" 'echo "dev 1 $old_digest" >"$FAKE/image-old"'

new_case "app not running"
install_ok
echo stopped >"$FAKE/container-state"
update
expect_status failed check "not running"
expect_no_log "compose up"

# --- request handling ----------------------------------------------------

new_case "cooldown"
install_ok
date +%s >"$base/private/last-attempt"
update
expect_status failed check "10 minutes"
expect_no_log curl
expect_untouched
[ ! -e "$base/request/request" ] || fail "request left"
echo "$(($(date +%s) - 601))" >"$base/private/last-attempt"
update
expect_succeeded

new_case "lock held"
install_ok
touch "$FAKE/lock-held"
update
expect_status idle null ""
expect_untouched
[ ! -e "$base/request/request" ] || fail "request left: the path unit would loop"

new_case "no request"
install_ok
run_helper
expect_status idle null ""
expect_untouched
[ "$helper_status" = 0 ] || fail "exit $helper_status"

new_case "request during the run"
install_ok
echo "$base/request/request" >"$FAKE/request-during-up"
update
expect_succeeded
[ ! -e "$base/request/request" ] || fail "duplicate request left"

malicious() { # malicious <name> <command that creates the request>
  new_case "$1"
  install_ok
  mkdir -p "$dir/victim"
  echo keep >"$dir/victim/file"
  eval "$2"
  # The helper must never open the request: a FIFO would block it for good.
  run_helper &
  local helper=$! waited=0
  while kill -0 "$helper" 2>/dev/null; do
    sleep 0.2
    waited=$((waited + 1))
    if [ "$waited" -gt 100 ]; then
      kill -9 "$helper"
      fail "helper hangs"
    fi
  done
  wait "$helper"
  expect_status succeeded null "Updated"
  [ ! -e "$base/request/request" ] && [ ! -L "$base/request/request" ] || fail "request left"
  [ "$(cat "$dir/victim/file")" = keep ] || fail "symlink or content was followed"
}

malicious "request is a symlink to a file" 'ln -s "$dir/victim/file" "$base/request/request"'
malicious "request is a symlink to a folder" 'ln -s "$dir/victim" "$base/request/request"'
malicious "request is a folder" 'mkdir "$base/request/request"; ln -s "$dir/victim" "$base/request/request/link"'
malicious "request is a FIFO" 'mkfifo "$base/request/request"'

# --- backup, health check and rollback -----------------------------------

new_case "backup fails"
install_ok
touch "$FAKE/backup-fails"
update
expect_status failed backup "Backup failed"
[ "$(cat "$FAKE/container-image") $(cat "$FAKE/container-state")" = "old running" ] || fail "old version not started"
[ "$(data)" = old-data ] || fail "data changed"
expect_no_log "tar -xzf"
[ "$(env_value ROUTRIX_VERSION)" = 1.0.0 ] || fail ".env changed"
[ -z "$(find "$deploy/backups" -type f)" ] || fail "partial backup left"
[ ! -e "$base/private/marker" ] || fail "marker left behind"

new_case "stop fails"
install_ok
touch "$FAKE/stop-fails"
update
expect_status failed backup "could not be stopped"
[ "$(data)" = old-data ] || fail "data changed"
[ "$(backup_count)" = 0 ] || fail "backup of a running app"

new_case ".env cannot be written"
install_ok
cp "$deploy/.env" "$dir/env.before"
# A full disk: the rewrite of .env comes out short.
touch "$FAKE/disk-full-on-env"
update
expect_status failed start "Cannot save"
cmp -s "$deploy/.env" "$dir/env.before" || fail ".env damaged: $(cat "$deploy/.env")"
[ "$(cat "$FAKE/container-image") $(cat "$FAKE/container-state")" = "old running" ] || fail "old version not started"

new_case "new version is unhealthy"
install_ok
touch "$FAKE/unhealthy-new"
update
expect_rolled_back

new_case "rollback from latest"
install_ok
sed -i.bak 's/^ROUTRIX_VERSION=.*/ROUTRIX_VERSION=latest/' "$deploy/.env"
# A newer image is already tagged latest on this host, without running.
echo new >"$FAKE/latest-local"
touch "$FAKE/unhealthy-new"
update
expect_status rolled_back rollback "previous version"
[ "$(env_value ROUTRIX_VERSION)" = "1.0.0@$old_digest" ] || fail "old image not pinned: $(env_value ROUTRIX_VERSION)"
[ "$(cat "$FAKE/container-image") $(data)" = "old old-data" ] || fail "old version and data not restored"

new_case "rollback fails"
install_ok
touch "$FAKE/unhealthy-new" "$FAKE/unhealthy-old"
update
expect_status failed rollback "Rollback failed"
[ "$(backup_count)" = 1 ] || fail "backup is gone"
[ ! -e "$base/private/marker" ] || fail "marker must not trigger a second restore"
[ "$helper_status" = 0 ] || fail "exit $helper_status"

new_case "restore fails"
install_ok
touch "$FAKE/unhealthy-new" "$FAKE/restore-fails"
update
expect_status failed rollback "Rollback failed"
[ "$(cat "$FAKE/container-state")" = stopped ] || fail "app started on unrestored data"
[ "$(env_value ROUTRIX_VERSION)" = 1.0.0 ] || fail ".env not restored"
[ "$(backup_count)" = 1 ] || fail "backup is gone"

new_case "docker goes away during the update"
install_ok
touch "$FAKE/daemon-dies-on-up"
update
[ "$helper_status" != 0 ] || fail "exit 0: systemd would not retry"
[ -e "$base/private/marker" ] || fail "marker dropped"
rm "$FAKE/daemon-down"
run_helper
expect_rolled_back

# --- interrupted runs ----------------------------------------------------

new_case "power loss after the new version started"
install_ok
interrupted_update up:new KILL
run_helper
expect_succeeded

new_case "power loss and unhealthy new version"
install_ok
touch "$FAKE/unhealthy-new"
interrupted_update up:new KILL
run_helper
expect_rolled_back

new_case "SIGTERM during the health check"
install_ok
touch "$FAKE/unhealthy-new"
interrupted_update up:new TERM
[ "$helper_status" = 143 ] || fail "exit $helper_status"
expect_status failed start "interrupted"
run_helper
expect_rolled_back

new_case "power loss during the backup"
install_ok
interrupted_update backup KILL
run_helper
expect_status failed backup "interrupted"
[ "$(cat "$FAKE/container-image") $(cat "$FAKE/container-state") $(data)" = "old running old-data" ] ||
  fail "old version not restarted"
expect_no_log "tar -xzf"
[ "$(env_value ROUTRIX_VERSION)" = 1.0.0 ] || fail ".env changed"
[ -z "$(find "$deploy/backups" -type f)" ] || fail "partial backup left"
[ ! -e "$base/private/marker" ] || fail "marker left behind"

new_case "power loss during the restore"
install_ok
touch "$FAKE/unhealthy-new"
interrupted_update restore KILL
run_helper
expect_rolled_back

new_case "power loss after the restore"
install_ok
touch "$FAKE/unhealthy-new"
interrupted_update up:old KILL
echo written-after-rollback >"$FAKE/volumes/$volume/db"
run_helper
expect_status rolled_back rollback "previous version"
[ "$(data)" = written-after-rollback ] || fail "restored a second time"

new_case "stale running status"
install_ok
printf '{"state":"running","step":"download","from":null,"to":null,"message":"x","updatedAt":1}\n' >"$base/status/status.json"
run_helper
expect_status failed null "interrupted"
expect_untouched

# shellcheck source=scripts/tests/update-helper-fakes/install-cases.bash
. "$FAKES/install-cases.bash"
