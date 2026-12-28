#!/bin/sh
# Print the port a dev server should use.
# Usage: dev-free-port.sh <label> <default-port> [forced-port]
#   forced-port set: use it, or exit 1 with a message if it is busy.
#   forced-port empty: first free port from <default-port> upward.
# Without lsof the check is skipped: forced ports pass, auto uses <default-port>.
set -eu

label=${1:?label}
start=${2:?default port}
forced=${3-}

is_busy() {
	lsof -nP -iTCP:"$1" -sTCP:LISTEN >/dev/null 2>&1
}

if [ -n "$forced" ]; then
	case $forced in
	*[!0-9]*) echo "$label port '$forced' is not a number." >&2; exit 1 ;;
	esac
	if command -v lsof >/dev/null 2>&1 && is_busy "$forced"; then
		echo "$label port $forced is already in use. Free it or pick another port." >&2
		exit 1
	fi
	echo "$forced"
	exit 0
fi

if ! command -v lsof >/dev/null 2>&1; then
	echo "lsof not found: using the default $label port $start without checking." >&2
	echo "$start"
	exit 0
fi

port=$start
while [ "$port" -le 65535 ]; do
	if ! is_busy "$port"; then
		echo "$port"
		exit 0
	fi
	port=$((port + 1))
done
echo "No free $label port from $start to 65535." >&2
exit 1
