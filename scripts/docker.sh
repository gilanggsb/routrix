#!/bin/sh
# Docker helper behind the `make docker-*` targets.
#
# Settings come from, highest first:
#   1. environment variables (including `make docker-run DOCKER_PUBLISH_PORT=8080`)
#   2. the repository's .env file
#   3. the defaults below
#
# `setup` asks for the main settings and writes them to .env. `run` calls it
# automatically when .env has no Docker settings yet and a terminal is attached.
set -eu

ROOT=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
ENV_FILE=${ROUTRIX_ENV_FILE:-$ROOT/.env}
EXAMPLE_FILE=$ROOT/.env.example
CONTAINER_UID=65532

KEYS="DOCKER DOCKERFILE DOCKER_IMAGE DOCKER_BUILD_FLAGS DOCKER_CONTAINER DOCKER_VOLUME
DOCKER_PUBLISH_IP DOCKER_PUBLISH_PORT DOCKER_ORIGIN DOCKER_NETWORK DOCKER_PASSWORD_FILE
DOCKER_RUN_FLAGS DEFAULT_DEV_PASSWORD"

default_for() {
	case $1 in
		DOCKER) echo docker ;;
		DOCKERFILE) echo Dockerfile ;;
		DOCKER_IMAGE) echo routrix:local ;;
		DOCKER_CONTAINER) echo routrix ;;
		DOCKER_VOLUME) echo ./routrix-data ;;
		DOCKER_PUBLISH_IP) echo 127.0.0.1 ;;
		DOCKER_PUBLISH_PORT) echo 20127 ;;
		DEFAULT_DEV_PASSWORD) echo routrix-password ;;
		*) echo "" ;;
	esac
}

die() { echo "docker.sh: $*" >&2; exit 1; }

# Value of KEY in the env file, or nothing. Lines are KEY=value with no quoting,
# the same way make reads them; the file is never executed.
env_file_value() {
	[ -f "$ENV_FILE" ] || return 1
	line=$(grep -E "^[[:space:]]*$1=" "$ENV_FILE" | tail -n 1)
	[ -n "$line" ] || return 1
	printf '%s\n' "${line#*=}"
}

env_file_configured() {
	[ -f "$ENV_FILE" ] && grep -qE '^[[:space:]]*DOCKER_ORIGIN=' "$ENV_FILE"
}

load_config() {
	for key in $KEYS; do
		eval "is_set=\${$key+x}"
		[ -n "$is_set" ] && continue
		if value=$(env_file_value "$key"); then
			eval "$key=\$value"
		else
			value=$(default_for "$key")
			eval "$key=\$value"
		fi
	done
	ORIGIN_EXPLICIT=$DOCKER_ORIGIN
	[ -n "$DOCKER_ORIGIN" ] || DOCKER_ORIGIN="http://$DOCKER_PUBLISH_IP:$DOCKER_PUBLISH_PORT"
	# A value that looks like a path is a host folder (bind mount); a plain name is
	# a named Docker volume.
	case $DOCKER_VOLUME in
		/*) DATA_MOUNT=$DOCKER_VOLUME; DATA_IS_DIR=1 ;;
		'~/'*) DATA_MOUNT=$HOME/${DOCKER_VOLUME#'~/'}; DATA_IS_DIR=1 ;;
		./*|../*) DATA_MOUNT=$ROOT/${DOCKER_VOLUME#./}; DATA_IS_DIR=1 ;;
		*) DATA_MOUNT=$DOCKER_VOLUME; DATA_IS_DIR=0 ;;
	esac
	case $DOCKER_PASSWORD_FILE in
		''|/*) ;;
		'~/'*) DOCKER_PASSWORD_FILE=$HOME/${DOCKER_PASSWORD_FILE#'~/'} ;;
		*) DOCKER_PASSWORD_FILE=$ROOT/${DOCKER_PASSWORD_FILE#./} ;;
	esac
}

# Write KEY=value into the env file, in place of an existing line for KEY.
set_env_value() {
	tmp=$(mktemp "$ENV_FILE.XXXXXX")
	[ -f "$ENV_FILE" ] || : > "$ENV_FILE"
	KEY=$1 VALUE=$2 awk '
		BEGIN { done = 0 }
		$0 ~ "^[[:space:]]*" ENVIRON["KEY"] "=" { if (!done) print ENVIRON["KEY"] "=" ENVIRON["VALUE"]; done = 1; next }
		{ print }
		END { if (!done) print ENVIRON["KEY"] "=" ENVIRON["VALUE"] }
	' "$ENV_FILE" > "$tmp"
	mv "$tmp" "$ENV_FILE"
}

ask() { # ask KEY "Question" default
	printf '%s [%s]: ' "$2" "$3" > /dev/tty
	IFS= read -r answer < /dev/tty || answer=""
	[ -n "$answer" ] || answer=$3
	[ "$answer" = "-" ] && answer=""
	eval "$1=\$answer"
}

cmd_setup() {
	[ -t 0 ] && [ -z "${CI:-}" ] || die "setup needs a terminal. Copy .env.example to .env and edit it instead."
	load_config
	echo "Docker settings for Routrix. Press Enter to keep the value in brackets, or type - to leave it empty."
	ask DOCKER_PUBLISH_IP "Host address to publish on" "$DOCKER_PUBLISH_IP"
	ask DOCKER_PUBLISH_PORT "Host port" "$DOCKER_PUBLISH_PORT"
	origin_default=$ORIGIN_EXPLICIT
	[ -n "$origin_default" ] || origin_default="http://$DOCKER_PUBLISH_IP:$DOCKER_PUBLISH_PORT"
	ask DOCKER_ORIGIN "Dashboard origin (https://<host> behind a TLS proxy)" "$origin_default"
	ask DOCKER_VOLUME "Data folder (./path or /path) or Docker volume name" "$DOCKER_VOLUME"
	ask DOCKER_NETWORK "Docker network (empty for the default bridge)" "$DOCKER_NETWORK"
	ask DOCKER_PASSWORD_FILE "File with the initial password (empty for the default, changed at first login)" "$DOCKER_PASSWORD_FILE"
	if [ ! -f "$ENV_FILE" ] && [ -f "$EXAMPLE_FILE" ]; then
		cp "$EXAMPLE_FILE" "$ENV_FILE"
	fi
	for key in DOCKER_PUBLISH_IP DOCKER_PUBLISH_PORT DOCKER_ORIGIN DOCKER_VOLUME DOCKER_NETWORK DOCKER_PASSWORD_FILE; do
		eval "value=\$$key"
		set_env_value "$key" "$value"
	done
	echo "Saved to ${ENV_FILE#"$ROOT"/}. Run 'make docker-setup' to change it, or edit the file."
}

# Ask once when nothing is configured yet; without a terminal (CI, scripts) the
# defaults are used and nothing is written.
maybe_setup() {
	env_file_configured && return 0
	if [ -t 0 ] && [ -z "${CI:-}" ]; then
		cmd_setup
	else
		echo "No Docker settings in ${ENV_FILE#"$ROOT"/}; using defaults."
	fi
}

cmd_config() {
	load_config
	for key in $KEYS; do
		eval "value=\$$key"
		printf '%s=%s\n' "$key" "$value"
	done
}

cmd_build() {
	load_config
	# shellcheck disable=SC2086 # extra flags are meant to be split into words
	case $DOCKERFILE in /*) dockerfile=$DOCKERFILE ;; *) dockerfile=$ROOT/$DOCKERFILE ;; esac
	"$DOCKER" build -f "$dockerfile" $DOCKER_BUILD_FLAGS -t "$DOCKER_IMAGE" "$ROOT"
}

check_data_dir() {
	[ "$DATA_IS_DIR" = 1 ] || return 0
	mkdir -p "$DATA_MOUNT" 2>/dev/null || [ -d "$DATA_MOUNT" ] ||
		die "cannot create $DATA_MOUNT. Run: sudo mkdir -p '$DATA_MOUNT' && sudo chown $CONTAINER_UID:$CONTAINER_UID '$DATA_MOUNT'"
	if [ "$(uname -s)" = Linux ] && [ "$(stat -c %u "$DATA_MOUNT")" != "$CONTAINER_UID" ]; then
		die "$DATA_MOUNT must be owned by uid $CONTAINER_UID (the container user). Run: sudo chown $CONTAINER_UID:$CONTAINER_UID '$DATA_MOUNT'"
	fi
}

ensure_network() {
	[ -n "$DOCKER_NETWORK" ] || return 0
	"$DOCKER" network inspect "$DOCKER_NETWORK" >/dev/null 2>&1 && return 0
	echo "Creating Docker network $DOCKER_NETWORK."
	"$DOCKER" network create "$DOCKER_NETWORK" >/dev/null
}

cmd_provision() {
	load_config
	check_data_dir
	cid=$("$DOCKER" create -v "$DATA_MOUNT:/data" "$DOCKER_IMAGE")
	found=""
	for name in auth.json master.key cli-token; do
		if "$DOCKER" cp "$cid:/data/$name" - >/dev/null 2>&1; then found="$found $name"; fi
	done
	"$DOCKER" rm "$cid" >/dev/null
	case $found in
		" auth.json master.key"*) echo "$DOCKER_VOLUME is already provisioned."; return 0 ;;
		"") ;;
		*) die "partial state in $DOCKER_VOLUME ($found ): run 'make docker-clean' before provisioning again." ;;
	esac
	provision() {
		"$DOCKER" run --rm -i -v "$DATA_MOUNT:/data" --entrypoint /app/provision_test_auth "$DOCKER_IMAGE" \
			/data/auth.json /dev/stdin --key-file /data/master.key --cli-token-file /data/cli-token \
			--origin "$DOCKER_ORIGIN" --session-lifetime 900
	}
	if [ -n "$DOCKER_PASSWORD_FILE" ]; then
		[ -f "$DOCKER_PASSWORD_FILE" ] || die "password file $DOCKER_PASSWORD_FILE not found"
		provision < "$DOCKER_PASSWORD_FILE"
		echo "Provisioned $DOCKER_VOLUME for $DOCKER_ORIGIN (password from $DOCKER_PASSWORD_FILE)."
	else
		printf '%s' "$DEFAULT_DEV_PASSWORD" | provision
		echo "Provisioned $DOCKER_VOLUME for $DOCKER_ORIGIN (default password: $DEFAULT_DEV_PASSWORD)."
	fi
}

cmd_run() {
	maybe_setup
	cmd_build
	cmd_provision
	ensure_network
	"$DOCKER" rm -f "$DOCKER_CONTAINER" >/dev/null 2>&1 || true
	set -- -d --name "$DOCKER_CONTAINER" --restart unless-stopped \
		-p "$DOCKER_PUBLISH_IP:$DOCKER_PUBLISH_PORT:20127" -v "$DATA_MOUNT:/data"
	[ -z "$DOCKER_NETWORK" ] || set -- "$@" --network "$DOCKER_NETWORK"
	# shellcheck disable=SC2086
	"$DOCKER" run "$@" $DOCKER_RUN_FLAGS "$DOCKER_IMAGE" >/dev/null
	echo "Routrix is starting at http://$DOCKER_PUBLISH_IP:$DOCKER_PUBLISH_PORT (dashboard origin $DOCKER_ORIGIN). Follow logs with 'make docker-logs'."
}

cmd_logs() { load_config; exec "$DOCKER" logs -f "$DOCKER_CONTAINER"; }

cmd_stop() { load_config; "$DOCKER" rm -f "$DOCKER_CONTAINER"; }

cmd_reset_password() {
	load_config
	"$DOCKER" run --rm -v "$DATA_MOUNT:/data" --entrypoint /app/reset_password "$DOCKER_IMAGE" /data/auth.json
	if "$DOCKER" container inspect "$DOCKER_CONTAINER" >/dev/null 2>&1; then
		"$DOCKER" restart "$DOCKER_CONTAINER" >/dev/null && echo "Restarted $DOCKER_CONTAINER."
	fi
}

cmd_clean() {
	load_config
	"$DOCKER" rm -f "$DOCKER_CONTAINER" >/dev/null 2>&1 || true
	if [ "$DATA_IS_DIR" = 1 ]; then
		echo "Host folder $DATA_MOUNT kept: delete it by hand to drop the data."
	else
		"$DOCKER" volume rm "$DATA_MOUNT" || true
	fi
}

case ${1:-} in
	setup) cmd_setup ;;
	config) cmd_config ;;
	build) cmd_build ;;
	provision) cmd_build && cmd_provision ;;
	run) cmd_run ;;
	logs) cmd_logs ;;
	stop) cmd_stop ;;
	reset-password) cmd_reset_password ;;
	clean) cmd_clean ;;
	*) die "usage: $0 setup|config|build|provision|run|logs|stop|reset-password|clean" ;;
esac
