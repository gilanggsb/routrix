# Checks of update-helper.sh that run while the app is still up: which release,
# whether it is genuine, and whether it fits this server. Any failure here
# leaves the running app untouched.
# shellcheck shell=bash
# shellcheck disable=SC2034,SC2153,SC2154 # globals are shared with update-helper.sh

REPOSITORY=ghcr.io/gilanggsb/routrix
RELEASE_URL=https://api.github.com/repos/gilanggsb/routrix/releases/latest
# The signer every release has to carry: docs/releasing.md, "Image signature".
SIGNER_ISSUER=https://token.actions.githubusercontent.com
SIGNER_IDENTITY=https://github.com/gilanggsb/routrix/.github/workflows/release.yml@refs/heads/main
# Keep the version with release.yml and docs/releasing.md.
COSIGN_IMAGE=ghcr.io/sigstore/cosign/cosign:v3.1.6@sha256:7d08ec40d6f6fd9ced81a498c367ee6d4dd90d73218f58a791f78661bdbef769
# Free space to keep beyond the size of the data.
SPARE_KB=262144

https_get() { curl -fsS --proto '=https' --max-time 30 --max-filesize 1048576 "$@"; }

is_version() {
	local number='(0|[1-9][0-9]{0,8})'
	[[ $1 =~ ^$number\.$number\.$number$ ]]
}

version_newer() { # version_newer <a> <b>: a is strictly newer than b
	local a b i
	IFS=. read -r -a a <<<"$1"
	IFS=. read -r -a b <<<"$2"
	for i in 0 1 2; do
		[ "${a[i]}" -eq "${b[i]}" ] || { [ "${a[i]}" -gt "${b[i]}" ] && return 0 || return 1; }
	done
	return 1
}

# Settings in .env must still describe the deployment the helper was installed for.
check_settings() {
	local image project
	image=$(deploy_value ROUTRIX_IMAGE)
	[ -z "$image" ] || [ "$image" = "$REPOSITORY" ] ||
		fail "ROUTRIX_IMAGE names another repository; updates are only installed from the official image."
	project=$(deploy_value COMPOSE_PROJECT_NAME)
	[ "${project:-routrix}" = "$PROJECT" ] ||
		fail "The project name changed. Run make install-updater again."
	VOLUME=$(deploy_value ROUTRIX_DATA_VOLUME)
	VOLUME=${VOLUME:-routrix-data}
	[[ $VOLUME =~ ^[a-zA-Z0-9][a-zA-Z0-9_.-]+$ ]] || fail "ROUTRIX_DATA_VOLUME is not a volume name."
}

# Sets FROM and OLD_REF from the container that runs now.
check_running() {
	local cid mounted image
	cid=$(container_id) && [ -n "$cid" ] || fail "Routrix is not running."
	mounted=$(docker inspect -f '{{range .Mounts}}{{if eq .Destination "/data"}}{{.Name}}{{end}}{{end}}' "$cid")
	[ "$mounted" = "$VOLUME" ] ||
		fail "The running data volume differs from the one in .env. Run make up first."
	image=$(docker inspect -f '{{.Image}}' "$cid") || fail "Cannot inspect the running version."
	FROM=$(image_label "$image" org.opencontainers.image.version)
	is_version "$FROM" || {
		FROM=""
		fail "The running version is not a release, so the running version cannot be updated."
	}
	pick_old_ref "$image"
}

# The ROUTRIX_VERSION value that brings back exactly the running image: the one
# in .env when it still points there, else the image's own digest.
pick_old_ref() { # pick_old_ref <running image id>
	local previous digest
	previous=$(deploy_value ROUTRIX_VERSION)
	previous=${previous:-latest}
	if [ "$(docker image inspect -f '{{.Id}}' "$REPOSITORY:$previous" 2>/dev/null)" = "$1" ]; then
		OLD_REF=$previous
		return
	fi
	digest=$(docker image inspect -f '{{range .RepoDigests}}{{println .}}{{end}}' "$1" |
		sed -n "s|^$REPOSITORY@||p" | head -n 1)
	[ -n "$digest" ] || fail "Cannot tell how to start the running version again."
	OLD_REF=$FROM@$digest
}

# Sets TO to the latest release, which must be newer than FROM.
find_release() {
	local answer tag
	answer=$(https_get "$RELEASE_URL") || fail "Could not read the latest release from GitHub."
	tag=$(printf '%s\n' "$answer" | grep -o '"tag_name"[[:space:]]*:[[:space:]]*"[^"]*"' |
		head -n 1 | cut -d'"' -f4)
	{ [[ $tag == v* ]] && is_version "${tag#v}"; } || fail "Could not read the latest release from GitHub."
	TO=${tag#v}
	version_newer "$TO" "$FROM" || fail "No newer release than the running version."
}

bundle_revision() {
	sed -n 's/^x-bundle-revision:[[:space:]]*\([1-9][0-9]*\)$/\1/p' "$DEPLOY_DIR/compose.yaml"
}

# Sets DIGEST to what the registry serves for version TO.
resolve_digest() {
	local name=${REPOSITORY#ghcr.io/} token
	token=$(https_get "https://ghcr.io/token?scope=repository:$name:pull&service=ghcr.io" |
		sed -n 's/.*"token":"\([^"]*\)".*/\1/p') && [ -n "$token" ] ||
		fail "Could not get the image digest from the registry."
	DIGEST=$(https_get -I -H "Authorization: Bearer $token" \
		-H 'Accept: application/vnd.oci.image.index.v1+json, application/vnd.docker.distribution.manifest.list.v2+json, application/vnd.oci.image.manifest.v1+json, application/vnd.docker.distribution.manifest.v2+json' \
		"https://ghcr.io/v2/$name/manifests/$TO" |
		tr -d '\r' | awk 'tolower($1) == "docker-content-digest:" {print $2}')
	[[ $DIGEST =~ ^sha256:[0-9a-f]{64}$ ]] || fail "Could not get the image digest from the registry."
}

# cosign gets the network and nothing else: no Docker socket, no data.
verify_signature() {
	docker run --rm --cap-drop ALL --security-opt no-new-privileges "$COSIGN_IMAGE" verify \
		--certificate-oidc-issuer "$SIGNER_ISSUER" --certificate-identity "$SIGNER_IDENTITY" \
		"$REPOSITORY@$DIGEST" >/dev/null ||
		fail "The release signature could not be verified."
}

# Pulls the verified digest and checks what the signed image says about itself.
download() {
	local image=$REPOSITORY@$DIGEST revision
	docker pull "$image" >&2 || fail "Could not download the new image."
	[ "$(image_label "$image" org.opencontainers.image.version)" = "$TO" ] ||
		fail "The image labels do not match the release version."
	revision=$(bundle_revision)
	[ -n "$revision" ] && [ "$(image_label "$image" io.routrix.bundle-revision)" = "$revision" ] ||
		fail "This release needs a new deploy bundle. Download it and update by hand."
}

# Room for a backup of the data, checked before the app is stopped.
check_disk_space() {
	local data free
	if [ ! -d "$DEPLOY_DIR/backups" ]; then
		{ (umask 077 && mkdir -p "$DEPLOY_DIR/backups") && chown "$(deploy_owner)" "$DEPLOY_DIR/backups"; } ||
			fail "Cannot create the backups folder."
	fi
	data=$(docker run --rm --network none -v "$VOLUME:/data:ro" "$TOOLS_IMAGE" du -sk /data |
		awk '{print $1}')
	free=$(df -Pk "$DEPLOY_DIR/backups" | awk 'NR == 2 {print $4}')
	[[ $data =~ ^[0-9]+$ && $free =~ ^[0-9]+$ ]] || fail "Cannot check the free disk space."
	[ "$free" -ge $((data + SPARE_KB)) ] || fail "Not enough free disk space for a backup."
}
