# Shared helpers for scripts that read and write KEY=value env files and ask
# questions on the terminal. Sourced by scripts/docker.sh and by setup.sh in the
# deploy bundle; it is copied into the bundle as lib/prompt.sh.
#
# Callers set ENV_FILE before using the env file helpers. Variables used inside
# these functions start with _pl_ so they do not clobber the caller's.
# shellcheck shell=sh

# Value of KEY in $ENV_FILE, or nothing. Lines are KEY=value with no quoting,
# the same way make and docker compose read them; the file is never executed.
env_file_value() {
	[ -f "$ENV_FILE" ] || return 1
	_pl_line=$(grep -E "^[[:space:]]*$1=" "$ENV_FILE" | tail -n 1)
	[ -n "$_pl_line" ] || return 1
	printf '%s\n' "${_pl_line#*=}"
}

# Write KEY=value into $ENV_FILE: in place of an existing KEY= line, else in
# place of the first commented-out "# KEY=" line, else at the end.
set_env_value() {
	[ -f "$ENV_FILE" ] || : > "$ENV_FILE"
	if grep -qE "^[[:space:]]*$1=" "$ENV_FILE"; then
		_pl_mode=active
	elif grep -qE "^#[[:space:]]*$1=" "$ENV_FILE"; then
		_pl_mode=comment
	else
		_pl_mode=append
	fi
	_pl_tmp=$(mktemp "$ENV_FILE.XXXXXX")
	KEY=$1 VALUE=$2 MODE=$_pl_mode awk '
		BEGIN { done = 0; key = ENVIRON["KEY"]; line = key "=" ENVIRON["VALUE"] }
		ENVIRON["MODE"] == "active" && $0 ~ "^[[:space:]]*" key "=" { if (!done) print line; done = 1; next }
		ENVIRON["MODE"] == "comment" && !done && $0 ~ "^#[[:space:]]*" key "=" { print line; done = 1; next }
		{ print }
		END { if (!done) print line }
	' "$ENV_FILE" > "$_pl_tmp"
	# Rewrite in place so the file keeps its owner and permissions.
	cat "$_pl_tmp" > "$ENV_FILE"
	rm -f "$_pl_tmp"
}

# ask VAR "Question" default: read an _pl_answer from the terminal into VAR.
# Enter keeps the default; a single - leaves the value empty.
ask() {
	printf '%s [%s]: ' "$2" "$3" > /dev/tty
	IFS= read -r _pl_answer < /dev/tty || _pl_answer=""
	[ -n "$_pl_answer" ] || _pl_answer=$3
	[ "$_pl_answer" = "-" ] && _pl_answer=""
	eval "$1=\$_pl_answer"
}

# ask_yes_no "Question" default(y|n): succeeds on yes.
ask_yes_no() {
	while :; do
		printf '%s [%s]: ' "$1" "$2" > /dev/tty
		IFS= read -r _pl_answer < /dev/tty || _pl_answer=""
		[ -n "$_pl_answer" ] || _pl_answer=$2
		case $_pl_answer in
			y|Y|yes|YES|Yes) return 0 ;;
			n|N|no|NO|No) return 1 ;;
		esac
		echo "Please _pl_answer y or n." > /dev/tty
	done
}

# Succeeds when a terminal is attached and we are not in CI.
can_prompt() {
	[ -t 0 ] && [ -z "${CI:-}" ]
}
