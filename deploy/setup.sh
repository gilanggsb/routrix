#!/bin/sh
# Asks how Routrix will be reached and writes the answers to .env next to
# compose.yaml. Run it again to change them; existing values are the defaults.
set -eu

HERE=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd)
ENV_FILE=$HERE/.env
EXAMPLE_FILE=$HERE/.env.example

die() { echo "setup.sh: $*" >&2; exit 1; }

if [ -f "$HERE/lib/prompt.sh" ]; then
	# shellcheck source=scripts/lib/prompt.sh
	. "$HERE/lib/prompt.sh"
elif [ -f "$HERE/../scripts/lib/prompt.sh" ]; then
	# shellcheck source=scripts/lib/prompt.sh
	. "$HERE/../scripts/lib/prompt.sh"
else
	die "lib/prompt.sh is missing; download the whole bundle again"
fi

can_prompt || die "setup needs a terminal. Copy .env.example to .env and edit it instead."

current() { # current KEY default
	if value=$(env_file_value "$1"); then printf '%s\n' "$value"; else printf '%s\n' "$2"; fi
}

if [ ! -f "$ENV_FILE" ]; then
	[ -f "$EXAMPLE_FILE" ] || die ".env.example is missing; download the whole bundle again"
	cp "$EXAMPLE_FILE" "$ENV_FILE"
fi

# Address of the compose network's gateway: what Routrix sees for connections
# that a proxy on this host makes to the published loopback port.
HOST_GATEWAY=$(current ROUTRIX_SUBNET_PREFIX 172.31.240).1

port=$(current ROUTRIX_PORT 20127)
domain=$(current ROUTRIX_DOMAIN "")
origin=$(current ROUTRIX_ORIGIN "")
profiles=$(current COMPOSE_PROFILES "")

case $profiles in
	*caddy*) choice_default=2 ;;
	*) case $origin in https://*) choice_default=3 ;; *) choice_default=1 ;; esac ;;
esac

cat <<'TEXT'
Routrix setup. Press Enter to keep the value in brackets.

How will you open the dashboard?
  1) Only on this machine, at http://127.0.0.1 (or through an SSH tunnel)
  2) At a domain, with HTTPS from the Caddy server in this bundle
  3) At a domain, through a reverse proxy I already run (nginx, Traefik, ...)
TEXT
choice=""
while :; do
	ask choice "Choice" "$choice_default"
	case $choice in 1|2|3) break ;; esac
	echo "Please answer 1, 2 or 3."
done

publish_ip=127.0.0.1
trusted=""
case $choice in
	1)
		ask port "Port on this machine" "$port"
		origin="http://127.0.0.1:$port"
		profiles=""
		domain=""
		;;
	2)
		while :; do
			ask domain "Domain (its DNS record must point at this server)" "$domain"
			case $domain in
				''|*/*|*:*|*' '*) echo "Enter a bare domain such as routrix.example.com." ;;
				*) break ;;
			esac
		done
		origin="https://$domain"
		profiles=caddy
		;;
	3)
		case $origin in https://*) ;; *) origin="" ;; esac
		while :; do
			ask origin "Dashboard address (https://your-domain)" "$origin"
			case $origin in
				https://*) origin=${origin%/}; break ;;
				*) echo "It has to start with https://, since the browser reaches it over the internet." ;;
			esac
		done
		ask port "Port for the proxy to connect to" "$port"
		if ask_yes_no "Does the proxy run on this machine?" y; then
			trusted=$HOST_GATEWAY
		else
			publish_ip=0.0.0.0
			ask trusted "The proxy's IP address (as Routrix sees it)" "$(current ROUTRIX_TRUSTED_PROXY "")"
			echo "Port $port is now open to every address: allow only the proxy in your firewall."
		fi
		profiles=""
		domain=""
		;;
esac

set_env_value ROUTRIX_ORIGIN "$origin"
set_env_value ROUTRIX_PUBLISH_IP "$publish_ip"
set_env_value ROUTRIX_PORT "$port"
set_env_value COMPOSE_PROFILES "$profiles"
set_env_value ROUTRIX_DOMAIN "$domain"
set_env_value ROUTRIX_TRUSTED_PROXY "$trusted"

echo
echo "Saved to .env (dashboard: $origin)."
volume=$(current ROUTRIX_DATA_VOLUME routrix-data)
if [ "$choice" = 2 ]; then
	echo "Open ports 80 and 443 in the server's firewall so Caddy can get a certificate."
fi
if command -v docker >/dev/null 2>&1 && docker volume inspect "$volume" >/dev/null 2>&1; then
	echo "Note: the volume $volume already holds data. Routrix switches it to this dashboard"
	echo "address at the next start; everyone signs in again."
fi
echo "Start Routrix with: make up   (or: docker compose up -d)"
