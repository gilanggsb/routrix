#!/bin/sh
# End-to-end check of the deploy bundle against a locally built image:
# first start, generated password, forced password change, backup,
# reset-password and restore. Runs in CI only, because it deletes the
# fixed-name routrix-data volume when it is done.
#
#   scripts/ci/docker-smoke.sh routrix:smoke
set -eu

[ -n "${GITHUB_ACTIONS:-}" ] || {
	echo "docker-smoke.sh runs in CI only: it deletes the routrix-data Docker volume." >&2
	exit 1
}

IMAGE=${1:?usage: docker-smoke.sh IMAGE:TAG}
ROOT=$(CDPATH='' cd -- "$(dirname -- "$0")/../.." && pwd)
WORK=$(mktemp -d)
BASE=http://127.0.0.1:20127
JAR=$WORK/cookies

fail() { echo "docker-smoke: $*" >&2; exit 1; }

cleanup() {
	status=$?
	if [ "$status" -ne 0 ]; then
		docker compose --project-directory "$WORK/routrix" logs --no-color || true
	fi
	docker compose --project-directory "$WORK/routrix" down --volumes --remove-orphans >/dev/null 2>&1 || true
	exit "$status"
}
trap cleanup EXIT

# Lay the bundle out the way the release does.
mkdir -p "$WORK/routrix/lib"
cp "$ROOT"/deploy/compose.yaml "$ROOT"/deploy/Caddyfile "$ROOT"/deploy/Makefile \
	"$ROOT"/deploy/setup.sh "$ROOT"/deploy/.env.example "$WORK/routrix/"
cp "$ROOT/scripts/lib/prompt.sh" "$WORK/routrix/lib/"
cd "$WORK/routrix"
cat > .env <<ENV
ROUTRIX_IMAGE=${IMAGE%:*}
ROUTRIX_VERSION=${IMAGE##*:}
ROUTRIX_ORIGIN=$BASE
ROUTRIX_PUBLISH_IP=127.0.0.1
ROUTRIX_PORT=20127
COMPOSE_PROFILES=
ROUTRIX_DOMAIN=
ROUTRIX_TRUSTED_PROXY=
ENV

api() { # api METHOD PATH [JSON]: prints the body, then the status code on its own line
	method=$1 path=$2
	shift 2
	set -- -sS -o "$WORK/body" -w '%{http_code}' -b "$JAR" -c "$JAR" -X "$method" \
		-H "Origin: $BASE" -H 'Sec-Fetch-Site: same-origin' -H 'Content-Type: application/json' \
		${CSRF:+-H "x-csrf-token: $CSRF"} ${1:+--data "$1"} "$BASE$path"
	code=$(curl "$@")
	cat "$WORK/body"
	printf '\n%s\n' "$code"
}

expect() { # expect CODE METHOD PATH [JSON]
	want=$1
	shift
	out=$(api "$@")
	got=$(printf '%s\n' "$out" | tail -n 1)
	[ "$got" = "$want" ] || fail "$1 $2: expected $want, got $got: $(printf '%s\n' "$out" | sed '$d')"
	printf '%s\n' "$out" | sed '$d'
}

login() { # login PASSWORD
	rm -f "$JAR"
	CSRF=""
	expect 200 POST /api/auth/login "{\"password\":\"$1\"}" >/dev/null
	CSRF=$(expect 200 GET /api/auth/csrf | jq -r .csrfToken)
	[ -n "$CSRF" ] && [ "$CSRF" != null ] || fail "no CSRF token"
}

echo "== first start"
make up
curl -fsS "$BASE/health" >/dev/null || fail "/health is not 200"
docker compose exec -T routrix /app/server --health-check || fail "--health-check failed"
first=$(make -s password | sed -n 's/^initial password: //p')
[ -n "$first" ] || fail "make password printed no password"

echo "== forced password change"
login "$first"
expect 403 GET /api/models | grep -q password_change_required || fail "dashboard not gated"
chosen=smoke-chosen-password-1
expect 200 POST /api/auth/password "{\"currentPassword\":\"$first\",\"newPassword\":\"$chosen\"}" >/dev/null
login "$chosen"
expect 200 GET /api/models >/dev/null

echo "== restart keeps the data"
make down
make up
login "$chosen"

echo "== backup"
make backup
backup=$(find backups -name 'routrix-*.tar.gz' | head -n 1)
[ -n "$backup" ] || fail "make backup wrote no file"

echo "== reset-password"
reset=$(make reset-password | sed -n 's/^New password: //p')
[ -n "$reset" ] || fail "make reset-password printed no password"
login "$reset"
expect 403 GET /api/models >/dev/null

echo "== restore"
printf 'yes\n' | make restore FILE="$backup"
login "$chosen"
expect 200 GET /api/models >/dev/null

echo "docker-smoke: all checks passed"
