# Status, settings and Compose helpers of update-helper.sh, which sources this.
# Installed next to it, outside the deploy folder. Runs as root.
# shellcheck shell=bash
# shellcheck disable=SC2034,SC2154 # globals are shared with update-helper.sh

log() { echo "routrix-updater: $*" >&2; }

# value_in <env file> <KEY>: the value, or nothing. The file is never executed.
value_in() { ENV_FILE=$1 env_file_value "$2" || true; }

deploy_value() { value_in "$DEPLOY_DIR/.env" "$1"; }

compose() { (cd "$DEPLOY_DIR" && docker compose -p "$PROJECT" "$@"); }

# status <state> <step or ""> <message>. The app can read this file: only fixed
# text and checked version numbers go into it.
status() {
	local step=null from=null to=null tmp
	[ -z "$2" ] || step="\"$2\""
	[ -z "$FROM" ] || from="\"$FROM\""
	[ -z "$TO" ] || to="\"$TO\""
	log "$1 ${2:-}: $3"
	tmp=$(mktemp "$BASE_DIR/status/.status.XXXXXX") || return 1
	printf '{"state":"%s","step":%s,"from":%s,"to":%s,"message":"%s","updatedAt":%s}\n' \
		"$1" "$step" "$from" "$to" "$3" "$(date +%s)" >"$tmp" &&
		chmod 644 "$tmp" && mv -f "$tmp" "$BASE_DIR/status/status.json"
}

# Set the current step and report it.
step() {
	STEP=$1
	status running "$STEP" "$2"
}

# Ends the run before anything was changed, or after it was put back.
fail() {
	status failed "$STEP" "$1"
	exit 0
}

# Removes the request whatever it is, without opening or following it: the app
# that creates it is not trusted.
remove_request() {
	local request=$BASE_DIR/request/request
	if [ -e "$request" ] || [ -L "$request" ]; then
		rm -rf -- "$request" || log "cannot remove $request"
	fi
}

request_present() { [ -e "$BASE_DIR/request/request" ] || [ -L "$BASE_DIR/request/request" ]; }

# Saves what recovery needs: a later run reads it after a crash or reboot.
save_marker() { # save_marker <phase>
	local tmp=$MARKER.tmp
	printf 'PHASE=%s\nFROM=%s\nTO=%s\nVOLUME=%s\nOLD_REF=%s\nNEW_REF=%s\nBACKUP=%s\n' \
		"$1" "$FROM" "$TO" "$VOLUME" "$OLD_REF" "$NEW_REF" "$BACKUP" >"$tmp" &&
		mv -f "$tmp" "$MARKER" && sync
}

load_marker() {
	PHASE=$(value_in "$MARKER" PHASE)
	FROM=$(value_in "$MARKER" FROM)
	TO=$(value_in "$MARKER" TO)
	VOLUME=$(value_in "$MARKER" VOLUME)
	OLD_REF=$(value_in "$MARKER" OLD_REF)
	NEW_REF=$(value_in "$MARKER" NEW_REF)
	BACKUP=$(value_in "$MARKER" BACKUP)
}

clear_marker() { rm -f "$MARKER" && sync; }

# Writes ROUTRIX_VERSION to .env through a copy, so that a power loss never
# leaves half a file. The copy keeps the owner and mode.
pin_version() {
	local env tmp
	env=$(readlink -f "$DEPLOY_DIR/.env") && tmp=$(mktemp "$env.XXXXXX") || return 1
	# set_env_value does not report a short write, for example on a full disk.
	if cp -p "$env" "$tmp" && ENV_FILE=$tmp set_env_value ROUTRIX_VERSION "$1" &&
		[ "$(value_in "$tmp" ROUTRIX_VERSION)" = "$1" ] &&
		[ "$(wc -l <"$tmp")" -ge "$(wc -l <"$env")" ] && mv -f "$tmp" "$env"; then
		sync
	else
		rm -f "$tmp"
		return 1
	fi
}

container_id() { compose ps -q routrix; }

image_label() { # image_label <image> <label>
	docker image inspect -f "{{ index .Config.Labels \"$2\" }}" "$1"
}

running_version() {
	local cid image
	cid=$(container_id) && [ -n "$cid" ] || return 1
	image=$(docker inspect -f '{{.Image}}' "$cid") || return 1
	image_label "$image" org.opencontainers.image.version
}

# Starts a version, waits for its health check and confirms what runs.
start_version() { # start_version <ROUTRIX_VERSION value> <X.Y.Z>
	ROUTRIX_VERSION=$1 compose up -d --wait --wait-timeout 180 --no-deps --pull never routrix &&
		[ "$(running_version)" = "$2" ]
}

# The user and group that own the deploy folder, and so its backups.
deploy_owner() {
	# shellcheck disable=SC2012 # ls is the portable way to read the owner
	ls -ldn "$DEPLOY_DIR" | awk '{print $3 ":" $4}'
}

# Writes $BACKUP and reads it back. The app has to be stopped.
backup_data() {
	local owner
	owner=$(deploy_owner)
	# shellcheck disable=SC2016 # expanded inside the container
	docker run --rm --network none -e NAME="$BACKUP" -e OWNER="$owner" \
		-v "$VOLUME:/data:ro" -v "$DEPLOY_DIR/backups:/backup" "$TOOLS_IMAGE" \
		sh -c 'umask 077 && tar -czf "/backup/$NAME.partial" --numeric-owner -C /data . && tar -tzf "/backup/$NAME.partial" >/dev/null && chown "$OWNER" "/backup/$NAME.partial" && mv "/backup/$NAME.partial" "/backup/$NAME"' &&
		[ -f "$DEPLOY_DIR/backups/$BACKUP" ] && sync
}

# Only the unfinished file of this run; complete backups are never removed.
remove_partial_backup() { rm -f "$DEPLOY_DIR/backups/$BACKUP.partial"; }

# Replaces the data volume with $BACKUP. The archive is read first, so that a
# damaged one does not cost the current data.
restore_data() {
	[ -f "$DEPLOY_DIR/backups/$BACKUP" ] || return 1
	# shellcheck disable=SC2016 # expanded inside the container
	docker run --rm --network none -e NAME="$BACKUP" \
		-v "$VOLUME:/data" -v "$DEPLOY_DIR/backups:/backup:ro" "$TOOLS_IMAGE" \
		sh -c 'tar -tzf "/backup/$NAME" >/dev/null && find /data -mindepth 1 -delete && tar -xzf "/backup/$NAME" --numeric-owner -C /data && chown 65532:65532 /data && chmod 700 /data' &&
		sync
}
