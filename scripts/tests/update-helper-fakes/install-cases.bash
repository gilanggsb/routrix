# Install, uninstall and Makefile cases of scripts/tests/update-helper.sh.
# shellcheck shell=bash
# shellcheck disable=SC2154 # set by new_case in update-helper.sh
# shellcheck disable=SC2016 # commands in single quotes are evaluated later

round_trip() { # round_trip <name> <COMPOSE_FILE before or -> <COMPOSE_FILE while installed> [override files]
  local override
  new_case "$1"
  [ "$2" = - ] || echo "COMPOSE_FILE=$2" >>"$deploy/.env"
  for override in ${4:-}; do : >"$deploy/$override"; done
  cp "$deploy/.env" "$dir/env.before"
  install_ok
  [ "$(env_value COMPOSE_FILE)" = "$3" ] || fail "COMPOSE_FILE: $(env_value COMPOSE_FILE)"
  [ "$(env_value ROUTRIX_UPDATER_HOST_DIR)" = "$base" ] || fail "no host dir in .env"
  cp "$deploy/.env" "$dir/env.installed"
  install_ok
  cmp -s "$deploy/.env" "$dir/env.installed" || fail "second install changed .env"
  [ "$(file_mode "$deploy/.env")" = "-rw-r-----" ] || fail ".env mode changed"
  installer uninstall || fail "uninstall failed: $(cat "$dir/install.out")"
  cmp -s "$deploy/.env" "$dir/env.before" || fail "uninstall left: $(cat "$deploy/.env")"
  [ ! -e "$base" ] || fail "state folder left"
  [ ! -e "$dest/usr/local/libexec/$unit" ] || fail "helper left"
  [ -z "$(ls "$dest/etc/systemd/system")" ] || fail "units left"
  installer uninstall || fail "second uninstall failed: $(cat "$dir/install.out")"
  cmp -s "$deploy/.env" "$dir/env.before" || fail "second uninstall changed .env"
}

round_trip "install without COMPOSE_FILE" - compose.yaml:compose.updater.yaml
round_trip "install with an override file" - \
  compose.yaml:compose.override.yaml:compose.updater.yaml compose.override.yaml
round_trip "install with a docker-compose override file" - \
  compose.yaml:docker-compose.override.yml:compose.updater.yaml docker-compose.override.yml
# Compose loads only the first override file it finds.
round_trip "install with two override files" - \
  compose.yaml:compose.override.yml:compose.updater.yaml "compose.override.yaml compose.override.yml"
round_trip "install keeps COMPOSE_FILE" compose.yaml:extra.yaml compose.yaml:extra.yaml:compose.updater.yaml
round_trip "install keeps a plain COMPOSE_FILE" compose.yaml compose.yaml:compose.updater.yaml

new_case "install"
installer install || fail "install failed: $(cat "$dir/install.out")"
expect_log "chown 65532:65532 $base/request"
expect_log "systemctl daemon-reload"
expect_log "systemctl enable --now $unit.path"
expect_log "systemctl enable $unit.service"
expect_log "compose up -d --wait"
[ "$(file_mode "$base/request")" = "drwx------" ] || fail "request folder mode"
[ "$(file_mode "$base/private")" = "drwx------" ] || fail "private folder mode"
[ "$(file_mode "$base/status")" = "drwxr-xr-x" ] || fail "status folder mode"
expect_status idle null ""
[ -x "$dest/usr/local/libexec/$unit/update-helper.sh" ] || fail "helper is not executable"
grep -qF "PathExists=$base/request/request" "$dest/etc/systemd/system/$unit.path" || fail "path unit"
grep -qF "ExecStart=$dest/usr/local/libexec/$unit/update-helper.sh" "$dest/etc/systemd/system/$unit.service" ||
  fail "service unit"
! grep -q '@[A-Z]*@' "$dest/etc/systemd/system/$unit".* || fail "placeholder left in a unit"
touch "$base/private/marker"
! installer uninstall || fail "uninstalled with an unfinished update"
! installer install || fail "reinstalled with an unfinished update"
[ -e "$base/private/marker" ] || fail "marker removed"

new_case "uninstall without an install"
printf '\n\n' >>"$deploy/.env"
cp "$deploy/.env" "$dir/env.before"
installer uninstall || fail "uninstall failed: $(cat "$dir/install.out")"
cmp -s "$deploy/.env" "$dir/env.before" || fail ".env changed"
expect_no_log "compose up"

new_case "setup follows the subnet"
grep -qF 'HOST_GATEWAY=$(current ROUTRIX_SUBNET_PREFIX 172.31.240).1' "$root/deploy/setup.sh" ||
  fail "setup.sh hardcodes the gateway"

new_case "install needs root"
! FAKE_UID=1000 installer install || fail "installed without root"
[ ! -e "$base" ] || fail "wrote files without root"

new_case "install needs .env"
rm "$deploy/.env"
! installer install || fail "installed without .env"

new_case "install refuses another image"
echo ROUTRIX_IMAGE=example.com/other >>"$deploy/.env"
! installer install || fail "installed for another repository"

new_case "make uses the configured volume" routrix-test routrix-test-data
cp "$root/deploy/Makefile" "$deploy/"
for target in backup restore; do
  output="$(make -n -C "$deploy" "$target" FILE=.env 2>&1)"
  case "$output" in *"-v routrix-test-data:/data"*) ;; *) fail "$target ignores ROUTRIX_DATA_VOLUME" ;; esac
done
sed -i.bak '/^ROUTRIX_DATA_VOLUME=/d' "$deploy/.env"
case "$(make -n -C "$deploy" backup)" in *"-v routrix-data:/data"*) ;; *) fail "default volume changed" ;; esac
