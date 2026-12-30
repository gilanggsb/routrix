#!/usr/bin/env bash
# Installs the latest signed Routrix release when the app asks for it. Runs as
# root, started by systemd: when the app creates request/request, and at boot to
# finish an interrupted run. `make install-updater` installs a copy of it.
#
# The app is not trusted: the request's content is never read, and the helper
# alone decides what to install.
#
# Usage: update-helper.sh <config file>
set -uo pipefail

PATH=$PATH:/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin
# .env decides these, not the caller's environment.
unset ROUTRIX_VERSION ROUTRIX_IMAGE ROUTRIX_DATA_VOLUME COMPOSE_FILE COMPOSE_PROJECT_NAME COMPOSE_PROFILES

SELF=$(cd "$(dirname "$0")" && pwd)
# shellcheck source=scripts/lib/prompt.sh
. "$SELF/prompt.sh" || exit 1
# shellcheck source=deploy/update-lib.sh
. "$SELF/update-lib.sh" || exit 1
# shellcheck source=deploy/update-release.sh
. "$SELF/update-release.sh" || exit 1

CONFIG=${1:?usage: update-helper.sh <config file>}
DEPLOY_DIR=$(value_in "$CONFIG" DEPLOY_DIR)
PROJECT=$(value_in "$CONFIG" PROJECT)
BASE_DIR=$(value_in "$CONFIG" BASE_DIR)
[ -n "$DEPLOY_DIR" ] && [ -n "$PROJECT" ] && [ -n "$BASE_DIR" ] || {
	log "incomplete config $CONFIG"
	exit 1
}

# Image with GNU tar for backups and restores, as in the Makefile.
TOOLS_IMAGE=debian:bookworm-slim
COOLDOWN_SECS=600
MARKER=$BASE_DIR/private/marker
STEP="" FROM="" TO="" VOLUME="" OLD_REF="" NEW_REF="" BACKUP="" DIGEST="" PHASE=""

# Stopping the service or shutting down: keep the marker for the next start.
on_signal() {
	trap - TERM INT HUP
	if [ -f "$MARKER" ]; then
		status failed "$STEP" "The update was interrupted. It is finished at the next start of the update service."
	else
		status failed "$STEP" "The update was interrupted before Routrix was stopped."
	fi
	exit 143
}

check_tools() {
	local tool
	for tool in docker curl flock df awk sed readlink mktemp; do
		command -v "$tool" >/dev/null 2>&1 || {
			status failed "" "A required program is missing on the server. See the service log."
			log "missing program: $tool"
			exit 0
		}
	done
}

check_cooldown() {
	local now last
	now=$(date +%s)
	last=$(cat "$BASE_DIR/private/last-attempt" 2>/dev/null)
	if [[ $last =~ ^[0-9]+$ ]] && [ "$last" -le "$now" ] && [ $((now - last)) -lt "$COOLDOWN_SECS" ]; then
		STEP=check
		fail "Wait 10 minutes between update attempts."
	fi
	echo "$now" >"$BASE_DIR/private/last-attempt"
}

prepare_update() {
	step check "Checking for a newer release."
	check_settings
	check_running
	find_release
	step verify "Verifying the release signature."
	resolve_digest
	verify_signature
	step download "Downloading the new version."
	download
	check_disk_space
}

# The app stays stopped from here until the new version starts, so that a
# rollback loses nothing.
install_update() {
	NEW_REF=$TO@$DIGEST
	BACKUP=routrix-$(date +%Y%m%d-%H%M%S)-update-$FROM.tar.gz
	step backup "Stopping Routrix and backing up its data."
	save_marker backup || fail "Cannot write the recovery marker."
	compose stop routrix || restart_unchanged "Routrix could not be stopped for the backup."
	backup_data || restart_unchanged "Backup failed."

	step start "Starting the new version."
	save_marker start || restart_unchanged "Cannot write the recovery marker."
	pin_version "$NEW_REF" || restart_unchanged "Cannot save the new version in .env."
	start_version "$NEW_REF" "$TO" || rollback
	succeed
}

succeed() {
	clear_marker
	status succeeded "" "Updated to the new version."
}

# The data was not touched: start the old container's version again.
restart_unchanged() { # restart_unchanged <what went wrong>
	remove_partial_backup
	start_version "$OLD_REF" "$FROM" || give_up "$1 Routrix could not be started again. See the service log."
	clear_marker
	fail "$1 Routrix was restarted unchanged."
}

# Restores the previous image reference and the data together.
rollback() {
	step rollback "The new version failed. Restoring the previous version."
	save_marker restore || give_up "Rollback failed: cannot write the recovery marker."
	compose stop routrix || rollback_failed
	pin_version "$OLD_REF" || rollback_failed
	restore_data || rollback_failed
	save_marker restored || rollback_failed
	start_previous
}

start_previous() {
	STEP=rollback
	start_version "$OLD_REF" "$FROM" || rollback_failed
	clear_marker
	status rolled_back rollback "The update failed, so the previous version and its data were restored."
	exit 0
}

rollback_failed() {
	give_up "Rollback failed. The backup is kept in the backups folder; see the service log and use make restore."
}

# Stops trying, so that a later boot does not restore over a repair made by
# hand. While Docker itself is away, the marker stays and systemd retries.
give_up() {
	docker info >/dev/null 2>&1 || {
		log "Docker is not reachable; retrying later"
		exit 1
	}
	log "gave up with backup $BACKUP of version $FROM"
	mv -f "$MARKER" "$BASE_DIR/private/failed-update" 2>/dev/null
	status failed "$STEP" "$1"
	exit 0
}

# Finishes a run that a crash, signal or reboot cut off.
recover() {
	docker info >/dev/null 2>&1 || {
		log "Docker is not reachable; retrying later"
		exit 1
	}
	load_marker
	log "recovering an interrupted update (phase $PHASE, $FROM to $TO)"
	case $PHASE in
		backup)
			STEP=backup
			restart_unchanged "The update was interrupted."
			;;
		start)
			STEP=start
			# Without the pin the new version never ran.
			[ "$(deploy_value ROUTRIX_VERSION)" = "$NEW_REF" ] || restart_unchanged "The update was interrupted."
			start_version "$NEW_REF" "$TO" || rollback
			succeed
			;;
		restore) rollback ;;
		restored) start_previous ;;
		*) give_up "An interrupted update cannot be recovered. See the service log." ;;
	esac
}

# Nothing to do, for example at boot. A "running" status is then left over.
idle() {
	local current=$BASE_DIR/status/status.json
	if [ ! -f "$current" ]; then
		status idle "" "No update has run yet."
	elif grep -q '"state":"running"' "$current"; then
		status failed "" "The update was interrupted before Routrix was stopped."
	fi
}

main() {
	mkdir -p "$BASE_DIR/private" && chmod 700 "$BASE_DIR/private" || exit 1
	exec 9>"$BASE_DIR/private/lock"
	# Whatever happens, no request stays behind: the path unit would start this
	# again and again. It also drops requests made while this run was busy.
	trap remove_request EXIT
	check_tools
	flock -n 9 || {
		log "another run holds the lock"
		exit 0
	}
	trap on_signal TERM INT HUP
	if [ -f "$MARKER" ]; then
		recover
	elif request_present; then
		remove_request
		check_cooldown
		prepare_update
		install_update
	else
		idle
	fi
}

main
