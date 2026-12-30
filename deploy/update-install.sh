#!/usr/bin/env bash
# Installs or removes the update helper for the deployment in this folder. Run as
# root: sudo make install-updater / sudo make uninstall-updater.
#
# DESTDIR prefixes every system path (packaging and tests).
set -euo pipefail

HERE=$(cd "$(dirname "$0")" && pwd -P)
die() { echo "update-install.sh: $*" >&2; exit 1; }

if [ -f "$HERE/lib/prompt.sh" ]; then
	PROMPT_LIB=$HERE/lib/prompt.sh
else
	PROMPT_LIB=$HERE/../scripts/lib/prompt.sh
fi
[ -f "$PROMPT_LIB" ] || die "lib/prompt.sh is missing; download the whole bundle again"
# shellcheck source=scripts/lib/prompt.sh
. "$PROMPT_LIB"

ENV_FILE=$HERE/.env
EXTRA_FILE=compose.updater.yaml

value() { env_file_value "$1" || true; }

# Sets PROJECT and the paths of this deployment's helper.
load_deployment() {
	[ "$(id -u)" = 0 ] || die "run it as root, for example with sudo"
	[ -f "$ENV_FILE" ] || die "no .env yet: run 'make setup' first"
	PROJECT=$(value COMPOSE_PROJECT_NAME)
	PROJECT=${PROJECT:-routrix}
	[[ $PROJECT =~ ^[a-z0-9][a-z0-9_-]*$ ]] || die "COMPOSE_PROJECT_NAME '$PROJECT' is not a project name"
	UNIT=$PROJECT-updater
	LIBEXEC=${DESTDIR:-}/usr/local/libexec/$UNIT
	BASE_DIR=${DESTDIR:-}/var/lib/$UNIT
	UNIT_DIR=${DESTDIR:-}/etc/systemd/system
	SEPARATOR=$(value COMPOSE_PATH_SEPARATOR)
	SEPARATOR=${SEPARATOR:-:}
}

check_requirements() {
	local tool image
	for tool in docker curl flock systemctl df awk sed readlink mktemp; do
		command -v "$tool" >/dev/null 2>&1 || die "$tool is missing; install it first"
	done
	docker compose version >/dev/null 2>&1 || die "'docker compose' does not work for root"
	image=$(value ROUTRIX_IMAGE)
	[ -z "$image" ] || [ "$image" = ghcr.io/gilanggsb/routrix ] ||
		die "ROUTRIX_IMAGE names another repository; the helper only installs official releases"
}

# A marker means an interrupted update that the installed helper has to finish.
refuse_unfinished_update() {
	[ ! -f "$BASE_DIR/private/marker" ] ||
		die "an update is unfinished; run 'systemctl start $UNIT.service' first"
}

# Keeps an update from running while files change.
take_lock() {
	mkdir -p "$BASE_DIR/private"
	chmod 700 "$BASE_DIR/private"
	exec 9>"$BASE_DIR/private/lock"
	flock -n 9 || die "an update is running; try again when it has finished"
}

# What Compose loads without COMPOSE_FILE: compose.yaml and the first override
# file that exists, in Compose's own order.
default_compose_files() {
	local files=compose.yaml override
	for override in compose.override.yml compose.override.yaml \
		docker-compose.override.yml docker-compose.override.yaml; do
		if [ -f "$HERE/$override" ]; then
			files=$files$SEPARATOR$override
			break
		fi
	done
	printf '%s\n' "$files"
}

install_files() {
	local file
	mkdir -p "$LIBEXEC" "$UNIT_DIR" "$BASE_DIR/request" "$BASE_DIR/status"
	chmod 755 "$LIBEXEC" "$BASE_DIR" "$BASE_DIR/status"
	for file in update-helper.sh update-lib.sh update-release.sh; do
		cp "$HERE/$file" "$LIBEXEC/$file"
		chmod 755 "$LIBEXEC/$file"
	done
	cp "$PROMPT_LIB" "$LIBEXEC/prompt.sh"
	chmod 644 "$LIBEXEC/prompt.sh"
	# The app runs as 65532 and may only write here.
	chown 65532:65532 "$BASE_DIR/request"
	chmod 700 "$BASE_DIR/request"
	for file in service path; do
		sed -e "s|@PROJECT@|$PROJECT|g" -e "s|@UNIT@|$UNIT|g" \
			-e "s|@LIBEXEC@|$LIBEXEC|g" -e "s|@BASE_DIR@|$BASE_DIR|g" \
			"$HERE/update-helper.$file" >"$UNIT_DIR/$UNIT.$file"
		chmod 644 "$UNIT_DIR/$UNIT.$file"
	done
}

write_config() { # write_config <1 when this install added the COMPOSE_FILE line>
	printf 'DEPLOY_DIR=%s\nPROJECT=%s\nBASE_DIR=%s\nADDED_COMPOSE_FILE=%s\n' \
		"$HERE" "$PROJECT" "$BASE_DIR" "$1" >"$LIBEXEC/config"
}

# Changes .env through a copy, which keeps the owner and mode.
edit_env() { # edit_env <command that edits $ENV_FILE>
	local real=$ENV_FILE
	ENV_FILE=$(mktemp "$real.XXXXXX")
	cp -p "$real" "$ENV_FILE"
	"$@"
	if cmp -s "$ENV_FILE" "$real"; then
		rm -f "$ENV_FILE"
	else
		mv -f "$ENV_FILE" "$real"
		CHANGED=1
	fi
	ENV_FILE=$real
}

remove_env_value() {
	local rest
	grep -qE "^[[:space:]]*$1=" "$ENV_FILE" || return 0
	rest=$(mktemp "$ENV_FILE.XXXXXX")
	grep -vE "^[[:space:]]*$1=" "$ENV_FILE" >"$rest" || [ $? = 1 ]
	cat "$rest" >"$ENV_FILE"
	rm -f "$rest"
}

add_settings() {
	local files
	files=$(value COMPOSE_FILE)
	[ -n "$files" ] || files=$(default_compose_files)
	case "$SEPARATOR$files$SEPARATOR" in
		*"$SEPARATOR$EXTRA_FILE$SEPARATOR"*) ;;
		*) files=$files$SEPARATOR$EXTRA_FILE ;;
	esac
	set_env_value COMPOSE_FILE "$files"
	set_env_value ROUTRIX_UPDATER_HOST_DIR "$BASE_DIR"
}

remove_settings() { # remove_settings <1 when install added the COMPOSE_FILE line>
	local files
	files=$(value COMPOSE_FILE)
	files=$SEPARATOR$files$SEPARATOR
	files=${files//"$SEPARATOR$EXTRA_FILE$SEPARATOR"/$SEPARATOR}
	files=${files#"$SEPARATOR"}
	files=${files%"$SEPARATOR"}
	if [ -z "$files" ] || { [ "$1" = 1 ] && [ "$files" = "$(default_compose_files)" ]; }; then
		remove_env_value COMPOSE_FILE
	elif [ -n "$(value COMPOSE_FILE)" ]; then
		set_env_value COMPOSE_FILE "$files"
	fi
	remove_env_value ROUTRIX_UPDATER_HOST_DIR
}

# Recreates a running app so that it gets or loses the updater folders.
apply_to_app() {
	local running
	running=$(cd "$HERE" && docker compose ps -q routrix)
	if [ -n "$running" ]; then
		(cd "$HERE" && docker compose up -d --wait routrix)
	else
		echo "Routrix is not running; the change applies at the next 'make up'."
	fi
}

added_by_install() { ENV_FILE=$LIBEXEC/config env_file_value ADDED_COMPOSE_FILE || true; }

install_updater() {
	local added
	check_requirements
	[ -f "$HERE/$EXTRA_FILE" ] || die "$EXTRA_FILE is missing; download the whole bundle again"
	refuse_unfinished_update
	take_lock
	added=$(added_by_install)
	if [ -z "$added" ]; then
		added=0
		[ -n "$(value COMPOSE_FILE)" ] || added=1
	fi
	install_files
	write_config "$added"
	[ -f "$BASE_DIR/status/status.json" ] || printf '%s\n' \
		'{"state":"idle","step":null,"from":null,"to":null,"message":"No update has run yet.","updatedAt":0}' \
		>"$BASE_DIR/status/status.json"
	chmod 644 "$BASE_DIR/status/status.json"
	edit_env add_settings
	systemctl daemon-reload
	systemctl enable "$UNIT.service"
	systemctl enable --now "$UNIT.path"
	apply_to_app
	echo "Installed $UNIT. Its log: journalctl -u $UNIT"
}

uninstall_updater() {
	refuse_unfinished_update
	[ ! -d "$BASE_DIR" ] || take_lock
	if [ -f "$UNIT_DIR/$UNIT.path" ]; then
		systemctl disable --now "$UNIT.path"
		systemctl disable "$UNIT.service"
	fi
	rm -f "$UNIT_DIR/$UNIT.path" "$UNIT_DIR/$UNIT.service"
	systemctl daemon-reload
	CHANGED=0
	edit_env remove_settings "$(added_by_install)"
	[ "$CHANGED" = 0 ] || apply_to_app
	rm -rf "$LIBEXEC" "$BASE_DIR"
	echo "Removed $UNIT. Backups are kept."
}

CHANGED=0
case ${1:-} in
	install) load_deployment && install_updater ;;
	uninstall) load_deployment && uninstall_updater ;;
	*) die "usage: update-install.sh install|uninstall" ;;
esac
