# Prefer Docker Compose v2 plugin; fall back to docker-compose standalone (Homebrew).
ifeq ($(shell docker compose version >/dev/null 2>&1 && echo yes),yes)
DOCKER_COMPOSE = docker compose
else
DOCKER_COMPOSE = docker-compose
endif

COMPOSE = $(DOCKER_COMPOSE) -f deploy/docker-compose.yml
COMPOSE_LOCAL = $(DOCKER_COMPOSE) -f deploy/docker-compose.local.yml
BOOTSTRAP_EMAIL = admin@localhost
BOOTSTRAP_PASSWORD = changeme
# Match host user so bind-mounted /repos files stay owned by the operator.
export COPPICE_UID ?= $(shell id -u)
export COPPICE_GID ?= $(shell id -g)

.PHONY: compose-up compose-down compose-local-up compose-local-down server server-dev tools test test-unit test-smoke test-pg-reset clippy clean migrate bootstrap web-install web-test web-dev web-build website-install website-dev website-build desktop desktop-test desktop-dist-dir desktop-smoke gen-icons e2e-smoke e2e-smoke-m03 e2e-smoke-m04 e2e-smoke-m05 e2e-smoke-m06 e2e-smoke-m06-knowledge e2e-smoke-m09 e2e-smoke-m10 screenshot screenshot-stack screenshot-docs screenshot-articles screenshot-qa screenshot-down screenshot-check marketing-video docs-media benchmark-m06-knowledge-retrieval release-tar

# Bound rustc parallelism so `make test` fits in 16 GB. Override for low-mem:
#   make test CARGO_BUILD_JOBS=2 NEXTEST_PROFILE=low-mem
# Agents (COPPICE_MCP_TOKEN in the environment) default to low-mem unless the
# caller already set the variable on the command line or in the environment.
ifeq ($(origin CARGO_BUILD_JOBS),undefined)
ifdef COPPICE_MCP_TOKEN
CARGO_BUILD_JOBS := 2
else
CARGO_BUILD_JOBS := 4
endif
endif
ifeq ($(origin NEXTEST_PROFILE),undefined)
ifdef COPPICE_MCP_TOKEN
NEXTEST_PROFILE := low-mem
else
NEXTEST_PROFILE := default
endif
endif

CARGO_TEST = CARGO_BUILD_JOBS=$(CARGO_BUILD_JOBS) cargo test --features embedded-test-db
WITH_TEST_LOCK = ./scripts/with-test-lock.sh

# Create /tmp/smoke-repo inside the server container as COPPICE_UID (matches API process).
define SMOKE_REPO_SETUP
	$(COMPOSE) exec -T server sh -c 'rm -rf /tmp/smoke-repo && mkdir -p /tmp/smoke-repo && chown $(COPPICE_UID):$(COPPICE_GID) /tmp/smoke-repo'
	$(COMPOSE) exec -T -u $(COPPICE_UID):$(COPPICE_GID) server sh -c 'cd /tmp/smoke-repo && git init -b main && git config user.email smoke@coppice.local && git config user.name smoke && echo hi > README.md && git add . && git commit -m init'
endef

define SMOKE_REPO_SETUP_IF_MISSING
	$(COMPOSE) exec -T server sh -c 'if [ ! -d /tmp/smoke-repo/.git ]; then mkdir -p /tmp/smoke-repo && chown $(COPPICE_UID):$(COPPICE_GID) /tmp/smoke-repo; fi'
	$(COMPOSE) exec -T -u $(COPPICE_UID):$(COPPICE_GID) server sh -c 'if [ ! -d /tmp/smoke-repo/.git ]; then cd /tmp/smoke-repo && git init -b main && git config user.email smoke@coppice.local && git config user.name smoke && echo hi > README.md && git add . && git commit -m init; fi'
endef

compose-up:
	@test -f deploy/config/config.toml || cp deploy/config/config.example.toml deploy/config/config.toml
	$(COMPOSE) up -d --build

compose-down:
	$(COMPOSE) down

compose-local-up:
	$(COMPOSE_LOCAL) up -d

compose-local-down:
	$(COMPOSE_LOCAL) down

server:
	cargo run -p coppice-server --features mock-provider

server-dev:
	@command -v cargo-watch >/dev/null 2>&1 || { \
		echo "cargo-watch is required for API hot reload. Install with: cargo install cargo-watch"; \
		exit 1; \
	}
	cargo watch -q -c -x 'run -p coppice-server --features mock-provider'

migrate:
	cargo run -p coppice-cli -- migrate

bootstrap:
	cargo run -p coppice-cli -- bootstrap admin --email $(BOOTSTRAP_EMAIL) --password $(BOOTSTRAP_PASSWORD)

# Cargo dev tools: nextest (parallel tests), cargo-watch (server-dev).
tools:
	cargo install --locked cargo-nextest cargo-watch

# Full suite in parallel via cargo-nextest (one process and database per test, ~2.5 min warm).
# Falls back to the serial cargo test runner when nextest is not installed.
# Machine-wide lock serializes against test-smoke / web-test (see scripts/with-test-lock.sh).
test:
	@$(WITH_TEST_LOCK) bash -c '\
		if cargo nextest --version >/dev/null 2>&1; then \
			CARGO_BUILD_JOBS=$(CARGO_BUILD_JOBS) cargo nextest run --features embedded-test-db --workspace --profile $(NEXTEST_PROFILE) --build-jobs $(CARGO_BUILD_JOBS); \
		else \
			echo "cargo-nextest not found; running serially (install: https://nexte.st)"; \
			$(CARGO_TEST) --workspace -- --test-threads 1; \
		fi'

# Unit tests only — isolated databases allow default parallelism (~5–15s warm).
# Not wrapped by the test lock (lib-only; agents use this while iterating).
test-unit:
	$(CARGO_TEST) --workspace --lib -q

# Smoke integration — lib + health + comments + tickets (~target <60s warm).
test-smoke:
	@$(WITH_TEST_LOCK) bash -c '\
		if cargo nextest --version >/dev/null 2>&1; then \
			CARGO_BUILD_JOBS=$(CARGO_BUILD_JOBS) cargo nextest run --features embedded-test-db --workspace --lib --profile $(NEXTEST_PROFILE) --build-jobs $(CARGO_BUILD_JOBS) && \
			CARGO_BUILD_JOBS=$(CARGO_BUILD_JOBS) cargo nextest run --features embedded-test-db -p coppice-server --test it -E "test(/^(health|integration_comments|integration_tickets)::/)" --profile $(NEXTEST_PROFILE) --build-jobs $(CARGO_BUILD_JOBS); \
		else \
			$(CARGO_TEST) --workspace --lib -q -- --test-threads 1 && \
			$(CARGO_TEST) -p coppice-server --test it -q -- health:: integration_comments:: integration_tickets::; \
		fi'

# Drop session file so the next test run starts a fresh embedded Postgres (old process may linger).
test-pg-reset:
	rm -f $(HOME)/.cache/coppice/test-pg/session.json

clippy:
	cargo clippy --workspace -- -D warnings
	cargo clippy --workspace --features mock-provider -- -D warnings

clean:
	cargo clean

web-install:
	cd web && yarn install --frozen-lockfile

web-test:
	@$(WITH_TEST_LOCK) bash -c 'cd web && yarn install --frozen-lockfile && yarn test'

web-dev:
	cd web && yarn install && yarn dev

web-build:
	cd web && yarn install --frozen-lockfile && yarn build

# Electron shell — requires Path A or B (web on :5001) already running.
desktop:
	cd desktop && yarn install && yarn start

desktop-test:
	cd desktop && yarn install --frozen-lockfile && yarn test

# Rebuild desktop, web, and website icons from assets/brand/coppice-logo.svg.
gen-icons:
	cd scripts && npm ci && node gen-icons.mjs

# POSTGRES_DIR=<dir with bin/lib/share> skips the pinned download (e.g. a pg-embed cache).
DESKTOP_PG_DIR = $(abspath $(or $(POSTGRES_DIR),desktop/.cache/postgres-host))

# Release binary without mock-provider: assemble-resources rejects a binary that still contains it.
desktop-dist-dir:
	cargo build --release --locked -p coppice-server
	cd web && yarn install --frozen-lockfile && yarn build
	cd desktop && yarn install --frozen-lockfile
ifndef POSTGRES_DIR
	cd desktop && node scripts/fetch-postgres.mjs --out $(DESKTOP_PG_DIR)
endif
	cd desktop && node scripts/assemble-resources.mjs --server-bin ../target/release/coppice-server --web-dist ../web/dist --postgres $(DESKTOP_PG_DIR)
	cd desktop && yarn dist:dir

# Resolved when the recipe runs so `make desktop-dist-dir desktop-smoke` works in one go.
desktop-smoke:
	@resources=$$(ls -d desktop/dist/linux*-unpacked/resources desktop/dist/mac*/Coppice.app/Contents/Resources 2>/dev/null | head -n 1); \
	test -n "$$resources" || { echo "no packaged build under desktop/dist; run make desktop-dist-dir" >&2; exit 1; }; \
	cd desktop && node scripts/headless-smoke.mjs --resources "$(CURDIR)/$$resources"

e2e-smoke:
	$(MAKE) compose-up
	node e2e/smoke/m02-board.mjs

e2e-smoke-m03:
	$(MAKE) compose-up
	MOCK_AGENT_RESPONSE=done WORKFLOW_AUTO_START_RUNS=false $(COMPOSE) up -d --force-recreate --no-deps server
	$(SMOKE_REPO_SETUP)
	node e2e/smoke/m03-agent-run.mjs

e2e-smoke-m04:
	$(MAKE) compose-up
	MOCK_AGENT_RESPONSE=done WORKFLOW_AUTO_START_RUNS=false $(COMPOSE) up -d --force-recreate --no-deps server
	$(SMOKE_REPO_SETUP)
	node e2e/smoke/m04-live-console.mjs

e2e-smoke-m05:
	$(MAKE) compose-up
	$(SMOKE_REPO_SETUP)
	node e2e/smoke/m05-workflow.mjs

e2e-smoke-m06:
	$(MAKE) compose-up
	WORKFLOW_AUTO_START_RUNS=false MOCK_AGENT_RESPONSE=pm/split_pending $(COMPOSE) up -d --force-recreate --no-deps server
	$(SMOKE_REPO_SETUP_IF_MISSING)
	node e2e/smoke/m06-context.mjs

e2e-smoke-m06-knowledge:
	$(MAKE) compose-up
	MOCK_AGENT_RESPONSE= $(COMPOSE) up -d --force-recreate --no-deps server
	$(SMOKE_REPO_SETUP_IF_MISSING)
	node e2e/smoke/m06-knowledge.mjs

e2e-smoke-m09:
	$(MAKE) compose-up
	MOCK_AGENT_RESPONSE=backend_engineer/chat_turn $(COMPOSE) up -d --force-recreate --no-deps server
	node e2e/smoke/m09-chat.mjs

e2e-smoke-m10:
	$(MAKE) compose-up
	MOCK_AGENT_RESPONSE=mcp/m10_smoke WORKFLOW_AUTO_START_RUNS=false $(COMPOSE) up -d --force-recreate --no-deps server
	$(SMOKE_REPO_SETUP_IF_MISSING)
	node e2e/smoke/m10-plugins.mjs
	# Builder happy path needs agent-keyed fixtures (plan vs build job types).
	MOCK_AGENT_RESPONSE= WORKFLOW_AUTO_START_RUNS=false $(COMPOSE) up -d --force-recreate --no-deps server
	node e2e/smoke/m10-plugin-builder.mjs

# Marketing stills, GIF, and the docs guide stills. Not part of CI.
# Own Compose project (coppice-screenshot) so the seed does not touch a dev
# database. Overlay forces auth.desktop_mode and disables auto-start so the
# shot matches the Electron app (no login, no account email, no Sign out).
# Each run creates a private directory, renders the merged Compose config,
# then mounts that directory's config and empty repos folder. It does not
# mount the operator's home checkouts, SSH directory, or deploy/config/config.toml.
# Postgres, the API, and the web UI are published on 127.0.0.1 only.
# Homepage and README hero (mp4, webm, gif) from the Remotion tour.
marketing-video:
	cd web && yarn install --frozen-lockfile
	cd website && npm ci
	cd website/remotion && npm ci
	cd website/remotion && npm run marketing

# Dark-theme docs screenshots and looping clips from Remotion + the real web UI.
docs-media:
	cd web && yarn install --frozen-lockfile
	cd website/remotion && npm ci
	cd website/remotion && npm run docs-media
	cd website/remotion && npm run docs-media-qa

screenshot:
	DOCKER_COMPOSE="$(DOCKER_COMPOSE)" ./e2e/screenshot/run.sh up

# Same project and private directory as `make screenshot`, without the hero or docs captures.
screenshot-stack:
	DOCKER_COMPOSE="$(DOCKER_COMPOSE)" ./e2e/screenshot/run.sh stack

# Docs stills only. The screenshot stack from `make screenshot` must still be up.
screenshot-docs:
	DOCKER_COMPOSE="$(DOCKER_COMPOSE)" ./e2e/screenshot/run.sh docs

# Article stills on the stack from `make screenshot`. Does not start a second project.
screenshot-articles:
	DOCKER_COMPOSE="$(DOCKER_COMPOSE)" ./e2e/screenshot/run.sh articles

# QA evidence still for the homepage How it works step. The screenshot stack must be up.
screenshot-qa:
	DOCKER_COMPOSE="$(DOCKER_COMPOSE)" ./e2e/screenshot/run.sh qa

# Stop the screenshot stack and delete its private directory.
screenshot-down:
	DOCKER_COMPOSE="$(DOCKER_COMPOSE)" ./e2e/screenshot/run.sh down

# Prepare-script tests, then `docker compose config` when the CLI exists.
screenshot-check:
	node --test e2e/screenshot/prepare-capture.test.mjs
	node e2e/screenshot/check-compose.mjs

benchmark-m06-knowledge-retrieval:
	$(MAKE) compose-up
	COPPICE_RETRIEVAL_BENCHMARK_DATABASE_URL=postgres://coppice:coppice@127.0.0.1:$${COPPICE_PG_PORT:-5432}/coppice \
		cargo test -p coppice-server --features embedded-test-db --test it knowledge_retrieval_capacity_p95_benchmark -- --ignored --nocapture --test-threads 1

website-install:
	cd website && npm install

website-dev:
	cd website && npm run dev

website-build:
	cd website && npm run build

release-tar: web-build
	cargo build --release -p coppice-server -p coppice-cli
	mkdir -p dist/release/web
	cp target/release/coppice-server dist/release/
	cp target/release/coppice dist/release/coppice-cli
	cp -r web/dist dist/release/web/dist
	cp config.example.toml dist/release/config.example.toml
	cp -r deploy/systemd dist/release/systemd
	tar -czf dist/coppice-$$(uname -s | tr A-Z a-z)-$$(uname -m).tar.gz -C dist/release .
