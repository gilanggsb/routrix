# Routrix with Docker Compose. `make help` lists the targets.
# Every target is a plain `docker compose` or `docker` command, shown as it runs;
# README.md lists them for use without make.

DOCKER ?= docker
COMPOSE ?= $(DOCKER) compose
# Image with GNU tar for backups and restores.
TOOLS_IMAGE ?= debian:bookworm-slim
# Read from the environment or .env, as Compose does.
env_value = $(shell [ -f .env ] && sed -n 's/^[[:space:]]*$(1)=//p' .env | tail -n 1)
DATA_VOLUME := $(or $(ROUTRIX_DATA_VOLUME),$(call env_value,ROUTRIX_DATA_VOLUME),routrix-data)
BACKUP_DIR ?= backups
PROMPT_LIB := $(firstword $(wildcard lib/prompt.sh ../scripts/lib/prompt.sh))

.DEFAULT_GOAL := help
.PHONY: help setup up down status logs password reset-password backup restore update install-updater uninstall-updater

help: ## Show this help
	@awk 'BEGIN {FS = ":.*## "} /^[a-z-]+:.*## / {printf "  make %-18s %s\n", $$1, $$2}' $(MAKEFILE_LIST)

setup: ## Ask how Routrix is reached and write .env
	@./setup.sh

up: ## Start Routrix (and Caddy if enabled), and wait until it is healthy
	@if [ ! -f .env ]; then \
		if [ -t 0 ]; then ./setup.sh; else echo "No .env yet: run 'make setup' or copy .env.example to .env." >&2; exit 1; fi; \
	fi
	@if grep -qE '^COMPOSE_PROFILES=.*caddy' .env && ! grep -qE '^ROUTRIX_DOMAIN=.+' .env; then \
		echo "COMPOSE_PROFILES includes caddy but ROUTRIX_DOMAIN is empty in .env." >&2; exit 1; \
	fi
	$(COMPOSE) up -d --wait
	@echo "Routrix is running. On the first start, 'make password' shows the password to sign in with."

down: ## Stop and remove the containers; the data volume is kept
	$(COMPOSE) down

status: ## Show the containers and their health
	$(COMPOSE) ps

logs: ## Follow the logs
	$(COMPOSE) logs -f --tail=200

password: ## Show the password printed on the first start
	@line=$$($(COMPOSE) logs --no-log-prefix routrix 2>/dev/null | grep 'routrix: initial password:' | tail -n 1); \
	if [ -n "$$line" ]; then \
		echo "$${line#routrix: }"; \
		echo "Sign in with it; you will be asked to choose a new password first."; \
	else \
		echo "No generated password in the logs. It is printed once, on the first start, and is"; \
		echo "gone after 'make down'. Run 'make reset-password' to get a new one."; \
	fi

reset-password: ## Set a new random password (printed here) that must be changed at login
	$(COMPOSE) stop routrix
	$(COMPOSE) run --rm --no-deps --entrypoint /app/reset_password routrix /data/auth.json
	$(COMPOSE) up -d --wait

backup: ## Copy all Routrix data to backups/ (stops Routrix for a few seconds)
	@mkdir -p "$(BACKUP_DIR)"
	@name=routrix-$$(date +%Y%m%d-%H%M%S).tar.gz; \
	running=$$($(COMPOSE) ps -q routrix 2>/dev/null); \
	if [ -n "$$running" ]; then $(COMPOSE) stop routrix; fi; \
	status=0; \
	$(DOCKER) run --rm -e NAME="$$name" -e OWNER="$$(id -u):$$(id -g)" \
		-v $(DATA_VOLUME):/data:ro -v "$(abspath $(BACKUP_DIR))":/backup \
		$(TOOLS_IMAGE) sh -c 'umask 077 && tar -czf "/backup/$$NAME" --numeric-owner -C /data . && chown "$$OWNER" "/backup/$$NAME"' \
		|| status=$$?; \
	if [ -n "$$running" ]; then $(COMPOSE) start routrix; fi; \
	if [ $$status -ne 0 ]; then echo "Backup failed." >&2; exit $$status; fi; \
	echo "Saved $(BACKUP_DIR)/$$name. It holds the master key: keep it as safe as a password."

restore: ## Replace all Routrix data with FILE=backups/routrix-....tar.gz
	@if [ -z "$(FILE)" ]; then echo "usage: make restore FILE=backups/routrix-YYYYMMDD-HHMMSS.tar.gz" >&2; exit 1; fi
	@if [ ! -f "$(FILE)" ]; then echo "$(FILE) not found." >&2; exit 1; fi
	@printf 'This replaces ALL Routrix data with %s. Type yes to continue: ' "$(FILE)"; \
	read answer; [ "$$answer" = yes ] || { echo "Cancelled."; exit 1; }
	$(COMPOSE) stop routrix
	$(DOCKER) volume create $(DATA_VOLUME) >/dev/null
	$(DOCKER) run --rm -e NAME="$(notdir $(FILE))" \
		-v $(DATA_VOLUME):/data -v "$(abspath $(dir $(FILE)))":/backup:ro \
		$(TOOLS_IMAGE) sh -c 'find /data -mindepth 1 -delete && tar -xzf "/backup/$$NAME" --numeric-owner -C /data && chown 65532:65532 /data && chmod 700 /data'
	$(COMPOSE) up -d --wait

update: ## Back up, then move to VERSION=... (or pull the current tag) and restart
	@if [ ! -f .env ]; then echo "No .env yet: run 'make setup' first." >&2; exit 1; fi
	@if [ -n "$(VERSION)" ]; then ROUTRIX_VERSION="$(VERSION)" $(COMPOSE) pull; else $(COMPOSE) pull; fi
	@$(MAKE) --no-print-directory backup
	@if [ -n "$(VERSION)" ]; then \
		[ -n "$(PROMPT_LIB)" ] || { echo "lib/prompt.sh is missing; set ROUTRIX_VERSION=$(VERSION) in .env by hand." >&2; exit 1; }; \
		ENV_FILE=.env sh -c '. "$$1" && set_env_value ROUTRIX_VERSION "$$2"' sh "$(PROMPT_LIB)" "$(VERSION)"; \
		echo "ROUTRIX_VERSION=$(VERSION) saved in .env."; \
	fi
	$(COMPOSE) up -d --wait

install-updater: ## Let Settings install new releases (Linux with systemd; use sudo)
	@./update-install.sh install

uninstall-updater: ## Remove the update helper (use sudo)
	@./update-install.sh uninstall
