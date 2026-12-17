.DEFAULT_GOAL := help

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

# Docker. The container always listens on 20127; DOCKER_PUBLISH_IP and
# DOCKER_PUBLISH_PORT choose where the host exposes it. DOCKER_ORIGIN must be
# the address the browser uses: it follows the publish address by default, or
# set https://<your-host> when a TLS reverse proxy sits in front.
DOCKER ?= docker
DOCKERFILE ?= Dockerfile
DOCKER_IMAGE ?= routrix:local
DOCKER_BUILD_FLAGS ?=
DOCKER_CONTAINER ?= routrix
# Host folder bind-mounted at /data (auth.json, master.key, db/). The image runs
# as uid 65532, so create it first: mkdir -p routrix-data && sudo chown
# 65532:65532 routrix-data. A plain name (e.g. routrix-data) uses a named volume.
DOCKER_VOLUME ?= $(CURDIR)/routrix-data
DOCKER_PUBLISH_IP ?= 127.0.0.1
DOCKER_PUBLISH_PORT ?= 20127
DOCKER_ORIGIN ?= http://$(DOCKER_PUBLISH_IP):$(DOCKER_PUBLISH_PORT)
# Optional host file with the initial dashboard password. Empty means the
# default password, which must be changed at first login.
DOCKER_PASSWORD_FILE ?=
DOCKER_RUN_FLAGS ?=

.PHONY: help build build-web build-server provision reset-password run dev dev-backend dev-frontend \
	check test-rust test-unit test-e2e test test-all clean-local \
	docker-build docker-provision docker-run docker-logs docker-stop docker-reset-password docker-clean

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
	@cargo run -p server --bin reset_password -- "$(AUTH_CONFIG)"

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

dev: build-server provision ## Run Rust backend (:20127) and Vite HMR frontend (:5173) together
	@mkdir -p "$(DATA_DIR)"
	@echo "Starting Routrix backend (http://127.0.0.1:20127) and Vite HMR frontend (http://127.0.0.1:5173)..."
	@echo "Default password on new install: $(DEFAULT_DEV_PASSWORD) (reset with 'make reset-password')"
	@sh -c ' \
		./target/debug/server --auth-config "$(AUTH_CONFIG)" --data-dir "$(DATA_DIR)" --key-file "$(KEY_FILE)" & \
		BACK_PID=$$!; \
		trap "kill $$BACK_PID 2>/dev/null || true" EXIT INT TERM; \
		npm --prefix frontend/web run dev \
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

test-e2e: build-web ## Run all Playwright E2E suites sequentially on port 20127
	npm --prefix frontend/web run test:e2e
	npm --prefix frontend/web run test:e2e:production-auth
	npm --prefix frontend/web run test:e2e:dashboard

test: test-rust test-unit test-e2e ## Run full test suite (Rust + unit + E2E)

test-all: test ## Alias for test

clean-local: ## Remove local provisioned runtime state ($(STATE_DIR))
	rm -rf "$(STATE_DIR)"

docker-build: ## Build the Docker image $(DOCKER_IMAGE)
	$(DOCKER) build -f "$(DOCKERFILE)" $(DOCKER_BUILD_FLAGS) -t "$(DOCKER_IMAGE)" .

docker-provision: docker-build ## Provision auth config and master key in Docker volume $(DOCKER_VOLUME)
	@case "$(DOCKER_VOLUME)" in /*) \
		mkdir -p "$(DOCKER_VOLUME)" 2>/dev/null || [ -d "$(DOCKER_VOLUME)" ] || { \
			echo "Cannot create $(DOCKER_VOLUME). Run: sudo mkdir -p '$(DOCKER_VOLUME)' && sudo chown 65532:65532 '$(DOCKER_VOLUME)'" >&2; exit 1; }; \
		if [ "$$(uname -s)" = Linux ] && [ "$$(stat -c %u "$(DOCKER_VOLUME)")" != 65532 ]; then \
			echo "$(DOCKER_VOLUME) must be owned by uid 65532 (the container user). Run: sudo chown 65532:65532 '$(DOCKER_VOLUME)'" >&2; exit 1; \
		fi ;; \
	esac
	@cid=$$($(DOCKER) create -v "$(DOCKER_VOLUME):/data" "$(DOCKER_IMAGE)") || exit $$?; \
	found=""; \
	for name in auth.json master.key cli-token; do \
		if $(DOCKER) cp "$$cid:/data/$$name" - >/dev/null 2>&1; then found="$$found $$name"; fi; \
	done; \
	$(DOCKER) rm "$$cid" >/dev/null; \
	case "$$found" in \
		" auth.json master.key"*) \
			echo "Docker volume $(DOCKER_VOLUME) is already provisioned."; exit 0 ;; \
		"") ;; \
		*) echo "Partial state in Docker volume $(DOCKER_VOLUME) ($$found ): run 'make docker-clean' before re-provisioning." >&2; exit 1 ;; \
	esac; \
	provision() { \
		$(DOCKER) run --rm -i -v "$(DOCKER_VOLUME):/data" --entrypoint /app/provision_test_auth "$(DOCKER_IMAGE)" \
			/data/auth.json /dev/stdin --key-file /data/master.key --cli-token-file /data/cli-token \
			--origin "$(DOCKER_ORIGIN)" --session-lifetime 900; \
	}; \
	if [ -n "$(DOCKER_PASSWORD_FILE)" ]; then \
		provision < "$(DOCKER_PASSWORD_FILE)" || exit $$?; \
		echo "Provisioned Docker volume $(DOCKER_VOLUME) for $(DOCKER_ORIGIN) (password from $(DOCKER_PASSWORD_FILE))."; \
	else \
		printf '%s' "$(DEFAULT_DEV_PASSWORD)" | provision || exit $$?; \
		echo "Provisioned Docker volume $(DOCKER_VOLUME) for $(DOCKER_ORIGIN) (default password: $(DEFAULT_DEV_PASSWORD))."; \
	fi

docker-run: docker-provision ## Build, provision and (re)start the container in the background
	@$(DOCKER) rm -f "$(DOCKER_CONTAINER)" >/dev/null 2>&1 || true
	$(DOCKER) run -d --name "$(DOCKER_CONTAINER)" --restart unless-stopped \
		-p "$(DOCKER_PUBLISH_IP):$(DOCKER_PUBLISH_PORT):20127" \
		-v "$(DOCKER_VOLUME):/data" $(DOCKER_RUN_FLAGS) "$(DOCKER_IMAGE)"
	@echo "Routrix is starting at http://$(DOCKER_PUBLISH_IP):$(DOCKER_PUBLISH_PORT) (dashboard origin $(DOCKER_ORIGIN)). Follow logs with 'make docker-logs'."

docker-logs: ## Follow logs of container $(DOCKER_CONTAINER)
	$(DOCKER) logs -f "$(DOCKER_CONTAINER)"

docker-stop: ## Stop and remove container $(DOCKER_CONTAINER); the data volume is kept
	$(DOCKER) rm -f "$(DOCKER_CONTAINER)"

docker-reset-password: ## Reset the dashboard password in volume $(DOCKER_VOLUME) to the default
	$(DOCKER) run --rm -v "$(DOCKER_VOLUME):/data" --entrypoint /app/reset_password "$(DOCKER_IMAGE)" /data/auth.json
	@if $(DOCKER) container inspect "$(DOCKER_CONTAINER)" >/dev/null 2>&1; then \
		$(DOCKER) restart "$(DOCKER_CONTAINER)" >/dev/null && echo "Restarted $(DOCKER_CONTAINER)."; \
	fi

docker-clean: ## Remove container $(DOCKER_CONTAINER) and DELETE volume $(DOCKER_VOLUME) with all its data
	-$(DOCKER) rm -f "$(DOCKER_CONTAINER)"
	@case "$(DOCKER_VOLUME)" in \
		/*) echo "Bind mount $(DOCKER_VOLUME) kept: delete it by hand to drop the data." ;; \
		*) $(DOCKER) volume rm "$(DOCKER_VOLUME)" || true ;; \
	esac
