.DEFAULT_GOAL := help

# Settings live in .env (see .env.example). Command-line values still win:
# make run ORIGIN=... or make docker-run DOCKER_PUBLISH_PORT=8080.
-include .env

STATE_DIR ?= .routrix
AUTH_CONFIG ?= $(STATE_DIR)/auth.json
KEY_FILE ?= $(STATE_DIR)/master.key
DATA_DIR ?= $(STATE_DIR)/data
PASSWORD_FILE ?= $(STATE_DIR)/password.txt
CLI_TOKEN_FILE ?= $(STATE_DIR)/cli-token
DEFAULT_DEV_PASSWORD ?= routrix-password
# Dashboard origin baked into the auth config. Use https://<your-host> for a
# server behind a TLS reverse proxy; http:// is accepted only for loopback.
ORIGIN ?= http://127.0.0.1:20127
# Port the Playwright e2e suites bind. Override when the dev server holds 20127.
ROUTRIX_E2E_PORT ?= 20127
export ROUTRIX_E2E_PORT
# Ports for make dev. Empty = first free port from 20127 (backend) / 5173 (Vite).
# Set one to force it; make dev then fails if that port is busy.
DEV_BACKEND_PORT ?=
DEV_WEB_PORT ?=

DOCKER_SH := ./scripts/docker.sh

.PHONY: help build build-web build-server provision reset-password run dev dev-backend dev-frontend \
	check test-rust test-unit test-e2e test-e2e-fixture test-e2e-production test test-all clean-local \
	docker-setup docker-config docker-build docker-provision docker-run docker-logs docker-stop docker-reset-password docker-clean

help: ## Show available Make targets
	@printf "Routrix Makefile targets:\n\n"
	@grep -E '^[a-zA-Z0-9_-]+:.*##' $(MAKEFILE_LIST) | \
		awk -F ':.*## ' '{printf "  %-22s %s\n", $$1, $$2}'

build: build-web build-server ## Build static frontend and Rust server binary

build-web: ## Build SvelteKit static bundle into frontend/web/build
	npm --prefix frontend/web run build

build-server: ## Compile Rust server binary
	cargo build -p server

provision: ## Provision local auth config and master key under $(STATE_DIR)
	@mkdir -p "$(STATE_DIR)" "$(DATA_DIR)"
	@chmod 700 "$(STATE_DIR)"
	@if [ -f "$(AUTH_CONFIG)" ] && [ -f "$(KEY_FILE)" ]; then \
		echo "Local auth config and master key already provisioned in $(STATE_DIR)."; \
	elif [ -f "$(AUTH_CONFIG)" ] || [ -f "$(KEY_FILE)" ] || [ -f "$(CLI_TOKEN_FILE)" ]; then \
		echo "Partial local state in $(STATE_DIR): remove or run 'make clean-local' before re-provisioning." >&2; \
		exit 1; \
	else \
		created_pw_file=0; \
		if [ ! -f "$(PASSWORD_FILE)" ]; then \
			trap 'rm -f "$(PASSWORD_FILE)"' EXIT; \
			trap 'exit 130' HUP INT TERM; \
			printf '%s' "$(DEFAULT_DEV_PASSWORD)" > "$(PASSWORD_FILE)"; \
			chmod 600 "$(PASSWORD_FILE)"; \
			created_pw_file=1; \
		fi; \
		cargo run -p server --bin provision_test_auth -- "$(AUTH_CONFIG)" "$(PASSWORD_FILE)" --key-file "$(KEY_FILE)" --cli-token-file "$(CLI_TOKEN_FILE)" --origin "$(ORIGIN)" --session-lifetime 900 || exit $$?; \
		if [ "$$created_pw_file" = 1 ]; then \
			echo "Provisioned $(AUTH_CONFIG), $(KEY_FILE) and $(CLI_TOKEN_FILE) (default password: $(DEFAULT_DEV_PASSWORD))."; \
		else \
			echo "Provisioned $(AUTH_CONFIG), $(KEY_FILE) and $(CLI_TOKEN_FILE) (password from $(PASSWORD_FILE))."; \
		fi; \
	fi

reset-password: ## Reset local login password in $(AUTH_CONFIG) to the default password
	@cargo run -p server --bin reset_password -- --default "$(AUTH_CONFIG)"

run: build-web provision ## Build frontend and run Rust server serving UI + API on http://127.0.0.1:20127
	@mkdir -p "$(DATA_DIR)"
	@echo "Starting Routrix at http://127.0.0.1:20127 (default password on new install: $(DEFAULT_DEV_PASSWORD); reset with 'make reset-password')"
	cargo run -p server -- --auth-config "$(AUTH_CONFIG)" --data-dir "$(DATA_DIR)" --key-file "$(KEY_FILE)"

dev-backend: provision ## Run Rust backend only on http://127.0.0.1:20127
	@mkdir -p "$(DATA_DIR)"
	@echo "Starting Routrix backend at http://127.0.0.1:20127 (default password on new install: $(DEFAULT_DEV_PASSWORD); reset with 'make reset-password')"
	cargo run -p server -- --auth-config "$(AUTH_CONFIG)" --data-dir "$(DATA_DIR)" --key-file "$(KEY_FILE)"

dev-frontend: ## Run the Vite HMR dev server on port 5173, all interfaces (proxies API to :20127)
	npm --prefix frontend/web run dev

dev: build-server provision ## Run Rust backend and Vite HMR together; picks free ports (from :20127 and :5173)
	@mkdir -p "$(DATA_DIR)"
	@sh -c ' \
		set -e; \
		back=$$(./scripts/dev-free-port.sh backend 20127 "$(DEV_BACKEND_PORT)"); \
		web=$$(./scripts/dev-free-port.sh "web (Vite)" 5173 "$(DEV_WEB_PORT)"); \
		echo "Starting Routrix backend (http://127.0.0.1:$$back) and Vite HMR frontend (http://127.0.0.1:$$web)..."; \
		echo "Default password on new install: $(DEFAULT_DEV_PASSWORD) (reset with '"'"'make reset-password'"'"')"; \
		ROUTRIX_ORIGIN="http://127.0.0.1:$$back" ./target/debug/server --bind "127.0.0.1:$$back" --auth-config "$(AUTH_CONFIG)" --data-dir "$(DATA_DIR)" --key-file "$(KEY_FILE)" & \
		BACK_PID=$$!; \
		trap "kill $$BACK_PID 2>/dev/null || true" EXIT INT TERM; \
		ROUTRIX_DEV_BACKEND_PORT="$$back" ROUTRIX_DEV_WEB_PORT="$$web" npm --prefix frontend/web run dev \
	'

check: ## Run cargo fmt --check, cargo check and the Svelte typecheck
	cargo fmt --check
	cargo check --workspace --offline --locked
	npm --prefix frontend/web run check

test-rust: ## Run all Rust tests (default and e2e-fixture feature)
	cargo fmt --check
	cargo test --workspace --offline --locked
	cargo test --workspace --features server/e2e-fixture --offline --locked

test-unit: ## Run frontend typecheck and Node unit tests
	npm --prefix frontend/web run check
	npm --prefix frontend/web run test:unit

# The suites share a port and target/release/server, so they never run side by side here.
test-e2e: ## Run all Playwright E2E suites sequentially on port $(ROUTRIX_E2E_PORT)
	$(MAKE) test-e2e-fixture
	$(MAKE) test-e2e-production

# Each suite builds the dashboard itself, so these need no build-web.
test-e2e-fixture: ## Run the Playwright suite against the fixture server
	npm --prefix frontend/web run test:e2e

test-e2e-production: ## Run the production-auth and dashboard Playwright suites
	npm --prefix frontend/web run test:e2e:production-auth
	npm --prefix frontend/web run test:e2e:dashboard

test: test-rust test-unit test-e2e ## Run full test suite (Rust + unit + E2E)

test-all: test ## Alias for test

clean-local: ## Remove local provisioned runtime state ($(STATE_DIR))
	rm -rf "$(STATE_DIR)"

docker-setup: ## Ask for Docker settings (origin, port, data folder, network) and save them to .env
	@$(DOCKER_SH) setup

docker-config: ## Show the Docker settings in effect
	@$(DOCKER_SH) config

docker-build: ## Build the Docker image
	@$(DOCKER_SH) build

docker-provision: ## Build, then create auth.json and master.key in the data folder if missing
	@$(DOCKER_SH) provision

docker-run: ## Build, provision and (re)start the container; asks for settings on first use
	@$(DOCKER_SH) run

docker-logs: ## Follow the container logs
	@$(DOCKER_SH) logs

docker-stop: ## Stop and remove the container; the data is kept
	@$(DOCKER_SH) stop

docker-reset-password: ## Reset the dashboard password in the data folder to a new random one
	@$(DOCKER_SH) reset-password

docker-clean: ## Remove the container; a named volume is DELETED, a host folder is kept
	@$(DOCKER_SH) clean
