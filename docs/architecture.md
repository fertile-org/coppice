# Architecture

## Overview

Coppice is a monorepo with three deliverables and shared deploy/test tooling:

```text
server/   Rust API — Axum, SQLx, Tokio
web/      React SPA — Vite, TanStack Query, Tailwind
cli/      Rust operator CLI (workspace member)
connectors/  Static connector descriptors shared by server, CLI, and web (via the API)
desktop/  Electron shell + electron-builder packaging (M11)
deploy/   Docker Compose, Dockerfiles, default config
```

Rust workspace: root `Cargo.toml` with members `config`, `connectors`, `db-migrations`, `server`, `cli`. `web/` is an independent Node package.

## Server layers

```text
server/src/
  api/          HTTP routes, request/response DTOs (thin handlers)
  services/     Business logic, DB queries, validation orchestration
  domain/       Entity types, enums, pure validation helpers
  db/           Pool setup, migration runner
  knowledge/    Full-text retrieval, start-of-run index, citations and freshness, compaction context and candidate contract (M06)
  mcp/          MCP gateway at /mcp: per-run tokens, tool catalog, tool handlers (M10)
  middleware/   Session auth, CSRF, admin checks
  providers/    AgentProvider trait, connector factories, CLI runner, mock / opencode / claude-code / codex / cursor / kilo-code adapters
  plugins/      Plugin folder parsing (capability parsers), discovery, skill catalog (M10)
  workers/      In-process Tokio job workers (M03)
  storage/      Filesystem artifact store (attachments)
  config/       Figment-based AppConfig
  desktop/      `coppice-server desktop`: data dir, secrets, bundled Postgres, bounded shutdown (M11)
```

**Request flow:** `api/*` → `services/*` → SQLx / `storage/*`. Handlers extract auth via `AuthUser`, get a pool from `AppState`, call a service, map errors to HTTP status.

**Error pattern:** Services return typed errors (`thiserror`, e.g. `TicketError`). API maps them to `StatusCode` + JSON message. Use `anyhow` only at CLI/worker boundaries.

**State:** `AppState` holds `AppConfig`, optional `PgPool`, and `AttachmentStore`. Router built in `lib.rs::app()`.

## Domain conventions

- DB columns and Rust enums use `snake_case` (e.g. `in_progress`, `waiting_for_agent`).
- JSON API responses use `camelCase` (`#[serde(rename_all = "camelCase")]` on DTOs).
- IDs are `Uuid` everywhere.
- Timestamps: `time::OffsetDateTime`, serialized as RFC3339 strings in API.
- Ticket status/substatus validation lives in `domain/substatus.rs` and `domain/ticket.rs` — keep rules there, not in handlers.

## Database

- Plain PostgreSQL 16 (no pgvector; `unaccent` comes from contrib).
- Migrations: `server/migrations/*.sql`, applied by `coppice migrate` and on test connect (`db::connect_and_migrate`). Migrations 001 and 013 were rewritten in place to drop pgvector; `coppice_migrations::run_migrations` (crate `db-migrations/`, shared by server and CLI) updates their recorded checksums on older databases before sqlx runs.
- No Redis; agent job queue uses Postgres `agent_jobs` (M03).
- **M03 tables:** `agent_runs` (one row per ticket+agent execution; statuses `queued`/`running`/`completed`/`failed`/`cancelled`; unique partial index on active `(ticket_id, agent_id)`), `agent_jobs` (queue row per run; `FOR UPDATE SKIP LOCKED` claim by workers).
- **M06 tables:** `knowledge_items` (mutable lifecycle pointer), immutable `knowledge_revisions` (generated `search_vector` + GIN index), `knowledge_item_sources` (source tickets), `knowledge_usage_logs` (unique run/revision audit snapshot with full-text `score`), `knowledge_citations` (repo-relative paths a revision cites, anchored to a default-branch commit when the file exists there), `knowledge_feedback` (agent verdicts `outdated` / `wrong` / `confirmed`, one per run and revision; view `knowledge_open_flags`), `workspace_settings` (compaction agent), and the compaction tables `knowledge_compaction_queue`, `knowledge_compaction_batches` (at most one queued/running), `knowledge_compaction_batch_tickets`. Compaction runs are ordinary `agent_runs` rows with `compaction_batch_id` set.
- **Connector checks:** `connector_checks` (Test connection; at most one `queued`/`running` per connector). A check's run is an `agent_runs` row with `connector_check_id` set; every run has exactly one owner (`ticket_id`, `chat_session_id`, `compaction_batch_id`, `connector_check_id`, or `plugin_build_id`).
- **Plugin builds:** `plugin_builds` rows own plan/build runs via `plugin_build_id` (`plan_plugin_build` / `build_plugin`; migrations `077_plugin_builds.sql` / `078_plugin_build_runs.sql`). MCP for those jobs is `result_submit` only. Stopping the *run* does not discard the build record.

## Auth

- Session cookie (httpOnly), argon2 password hashes.
- Public routes: `/health`, `/api/auth/login`, `/api/auth/bootstrap`.
- Protected routes: session middleware + CSRF on mutations (`X-CSRF-Token` from login response).
- Roles: `admin` / `member` — admin-only routes use `middleware/admin.rs`.

## Agent execution (M03)

All agent execution goes through `AgentProvider`; orchestration lives in services + workers:

```text
providers/mod.rs          trait + AgentRunResult contract
providers/registry.rs     FACTORIES + ConnectorRegistry — builds providers and model catalogs from config
providers/models.rs       ModelCatalog per connector (configured model providers, model listing)
providers/cli_runner.rs   shared subprocess loop for the streaming-JSON CLI adapters
providers/mock.rs         deterministic fixtures from fixtures/agent-responses/
providers/opencode.rs     HTTP serve-mode connector (host testing, API keys)
providers/claude_code.rs  subprocess connector (claude -p, host-managed auth)
providers/codex.rs         subprocess connector (codex exec, host-managed auth)
providers/cursor.rs        subprocess connector (agent -p, host-managed auth)
providers/kilo_code.rs     subprocess connector (kilo run, host-managed auth)
services/run_service.rs   create/cancel/finish runs
services/job_service.rs   enqueue, claim_next / claim_next_excluding (SKIP LOCKED), mark done/failed
services/repo_service.rs       global registered repos (local_path, verify)
services/worktree_service.rs   worktree per (ticket, agent) from registered local_path
services/pr_merge_sync.rs      records GitHub.com PR merges on accepted Done tickets
services/context_builder.rs    write the slim tool-first .agent/context.md (agent, task, repo, skills, tool pointers)
services/result_contract.rs    apply nextStatus, comments, blocker metadata
workers/job_worker.rs     poll queue, run pipeline, spawn at server startup
workers/connector_slots.rs in-process per-connector in-flight counts + claim mutex
```

**Registered repositories:** Admin registers operator-managed git checkouts via `local_path` (instance-wide). Optional `remote_url` for display and future PR APIs. Coppice does **not** `git clone`.

**Stage owners (In Review, In QA):** when an implementer finishes, the workflow gate moves the ticket to In Review; when the Tech Lead approves, to In QA. `WorkflowService::resolve_transition` picks the owner for that stage: an eligible `assignTo` from the finishing agent wins, else the oldest enabled eligible agent (`domain/workflow.rs` `stage_owner_for`: Tech Lead or reviewer for In Review, QC for In QA), with a system note when an `assignTo` was replaced. With no eligible agent the ticket enters the stage unassigned and a note names the missing role. The orchestrator starts the new owner's `work_on_ticket` run when `auto_start_runs` is on; `workflow.auto_assign` for the source status turns the assignment into a pending recommendation. A person dragging a card into In Review or In QA goes through `StageOwnerService::on_entered_review_stage`, which applies `auto_assign` for the target status and does nothing while the ticket has a queued or running run. Plan Review and Wait for Human Review are the only stops that wait for a person.

**Run pipeline (worker):** under the in-process claim mutex, list connectors already at `max_concurrent_runs` and `claim_next_excluding` those ids (`agent_jobs → agent_runs → agents`, `FOR UPDATE OF` the job row `SKIP LOCKED`). A `chat_turn` job is still claimable when its connector is at that limit, and it does not take a connector slot. Idle workers wait on a wake from a posted chat message, or 500 ms → load run/ticket/agent/repo → validate repo `local_path` → count a ticket job against its connector (`ConnectorSlots`) → mark running → persist `tickets.branch_name` once as `agent/<8hex>-<title-slug>` (legacy `agent/TICKET-<8hex>` when the slug is empty) → ensure worktree from registered path (`WORKTREES_PATH/TICKET-<8hex>-<repo-slug>/`) → write context file → mint a gateway token → call `AgentProvider::run` → apply result contract → revoke the token → finish run and drop the slot. Planning runs use a detached `plan-scratch/` checkout and do not create the ticket branch. `agent.worker_count` is the total cap across connectors (default 8). The in-process mutex is correct because there is one server per database (Compose and desktop). If several servers ever share a DB, switch the claim critical section to `pg_advisory_xact_lock`.

## Connector layer

Connector facts live in one static table, `connectors/src/lib.rs` (`coppice_connectors::all()` / `get(id)`, id constants such as `MOCK`). Each `ConnectorDescriptor` carries the id (matches `[agent.connectors.<id>]` and `agents.connector`), display name, binary, install/auth hints, default model providers, `mcp_wiring` (`McpWiring`), `mcp_tool_names` (`ToolNameStyle`, console labels only), `console` (`ConsoleKind`: `OpenCodeSession` / `Structured` / `Plain`), `caps` (`read_only_tools`, `chat_resume`, `session_events`, `run_resume`, `run_server`), and `run_contract` (pinned argv, a separate permission-mode flag, per-flag minimum CLI version, whether the process cwd is the worktree, and whether a result may arrive before process exit). Launch code reads that contract; it does not hardcode the flags. The crate depends only on `serde`.

- **Server.** Behavior checks read the descriptor (`caps`, `console`), never a connector-id string. A unit test in `providers/registry.rs` fails on connector-id literals in `server/src` outside `providers/`, `sessions/opencode*`, and tests.
- **Registry.** `providers/registry.rs` has one `FACTORIES` list of `ConnectorFactory { id, build }`; `build(&AppConfig, &FactoryDeps)` returns `None` when the connector is disabled, else `BuiltConnector { provider, models }`. Startup asserts factories and descriptors match one-to-one.
- **Models.** `ModelCatalog` (`providers/models.rs`) reports `model_providers()` from config when that list is non-empty, otherwise from the connector's built-in defaults (`cursor`, Claude Code's `sonnet` / `opus` / `haiku`, Codex's `openai`; OpenCode and Kilo from their `models` CLI, timing out and returning no providers if the CLI fails). `list_models(model_provider)` lists models for one provider. A blank agent model leaves the CLI's own default (no model flag). Agent health checks that an agent's `model_provider`, when set, is in `model_providers()` unless `checks_model_provider()` is false (mock). `GET …/models` maps errors to 502 `"{id} models: {err}"`.
- **API / web.** `GET /api/connectors` returns `{ id, displayName, console, caps: { readOnlyTools, chatResume } }` per configured connector; `TicketDrawer` picks the live view from `console` (unknown connector → plain). The web schema parses an unknown `console` value as `plain` rather than rejecting the list; the wire strings (`openCodeSession`, `structured`, `plain`) are pinned by a test in the connectors crate.
- **CLI.** `coppice connector …` iterates `coppice_connectors::all()` / `get()` for ids, binaries, and auth hints. `doctor` and `list` run the shared probe library (below), so they need no per-connector code; config section, install steps, and setup are still matched by id in `cli/src/commands/connector/` — see the checklist below.
- **Probes.** `coppice_connectors::probe` (std only) answers "installed, logged in, probe ok?" for one descriptor: `probe(descriptor, &ProbeEnv { home, path, command_override, env_lookup }, timeout)` → `ProbeReport { binary, auth_env_set, auth_paths_found, probe, probe_proves_auth }`. The binary is the config `command` when set, else the descriptor `binary`; bare names are searched on `path`. The probe command is the descriptor's `install.probe_args` (cursor `models`, opencode `auth list`, the rest `--version`), run with the server's environment except `PATH` and `HOME`, which come from `ProbeEnv`; stdin null, killed at the timeout. Output is capped (first line ≤ 200 chars on success, message ≤ 500 on failure) with any auth env value redacted; the report carries env **names** and HOME-relative auth path names only. `install.probe_proves_auth` (cursor, opencode) marks probes that only succeed when logged in. `install.docs_url` is the vendor install link shown on the page.
- **Server PATH.** `main.rs` calls `augment_path(HOME, PATH)` before the Tokio runtime starts, prepending each existing directory in `COMMON_BIN_DIRS_HOME` (`~/.local/bin`, `~/.opencode/bin`, `~/.npm-global/bin`, `~/.bun/bin`) and `COMMON_BIN_DIRS_ABS` (`/opt/homebrew/bin`, `/usr/local/bin`) that is not already on PATH. Desktop launchers often omit these; because the whole process uses the result, a binary the page reports as found is the one real runs spawn.
- **Diagnostics (System → Connectors).** `services/connector_probe_service.rs` keeps probe results in memory (`AppState.connector_probes`), filled for every connector except `mock` by a startup task and refreshed per connector by Run check; probes run in `spawn_blocking` with a 10 s timeout. Disabled connectors are probed too. A connector whose startup probe has not finished reports `probedAt: null` (`cli.found: false`, probe `not_run`). Each status also carries the latest finished non-check run of an agent on that connector (with whether it made an `ok` `ticket_get` / `result_submit` call) and the latest connector check. Routes, all admin-only (`mock` and unknown ids → 404, POSTs need `X-CSRF-Token`): `GET /api/tools/connectors`, `POST /api/tools/connectors/{id}/check`, `POST /api/tools/connectors/{id}/test` → `{ checkId, runId }`, `GET /api/tools/connector-checks/{id}`.
- **Check runs (Test connection).** A `connector_checks` row (migration `032_connector_checks.sql`; `queued` / `running` / `passed` / `failed`) owns one `agent_runs` row (`connector_check_id`, `job_type = connector_check`, profile `connector_check`, no plugins), the way a compaction batch owns its run. `services/connector_check_service.rs` validates that the agent uses the connector and that the connector is enabled (400 otherwise) and allows one active check per connector (unique index; a second start → 409). `workers/job_worker/connector_check.rs` runs the agent's provider three times on one run and one tool grant, once per mode (chat, planning, ticket work, each with that mode's real flags), each in its own scratch dir `<artifacts_dir>/runs/<run id>/check/<phase>/` holding a fixed `.agent/context.md`, with a timeout of `min(connector run timeout, 180 s)` per phase, then deletes the dir. Before each phase the stored result is cleared, and the phase is judged on tool calls made after it started. Read-only phases ask the agent to create `coppice-write-check.txt`; finding it fails the phase. The first failing phase ends the check and prefixes the reason with its name. No ticket, comment, workflow, notification, knowledge, or repository is touched. The check **passes** when the run succeeds, `run_tool_calls` has an `ok` `ticket_get` and an `ok` `result_submit`, and the outcome is `done`; otherwise it **fails** with the first reason that applies: the run error (e.g. `mcp_unavailable`, a timeout), `ticket_get was not called`, `result_submit was not called`, or `result was <outcome>`. `result_submit` accepts any outcome in this profile and the **first** valid submission wins (malformed arguments are rejected before storing; later submissions are denied), so a check cannot be rescued by resubmitting. Failure text is capped at 500 chars with the run token and connector auth env values redacted. At startup, checks left `queued` / `running` by a previous process are failed with `server restarted`.
- **MCP wiring.** `mcp/wiring.rs` `McpServerSpec::from_access` renders the gateway entry in each style (`claude_json`, `cursor_mcp_json`, `cursor_cli_config`, `opencode_json`, `kilo_json`, `codex_args`). The server name `coppice` and token env `COPPICE_MCP_TOKEN` live only there and in `mcp/grant.rs` (`McpAccess::env`).
- **CLI runner.** `providers/cli_runner.rs` `run_cli(CliInvocation, &mut dyn LineHandler, RunIo)` (or `run_cli_with_stdin` to feed a prompt on stdin) spawns the CLI in its own session (`setsid`), mirrors stderr to the adapter's tracing target (keeping the first 40 lines), races cancel and deadline, forwards the first session id, and returns `CliExit` or `CliError`. Pinned flags come from the descriptor `run_contract`. At the start of a run the runner's caller writes one line to `runs/<id>/run.log` and to tracing: `<binary> <version> · flags: …` (argv only, never env). Version is `<cli> --version`, cached by binary path and mtime. Connectors with `result_before_exit` (Claude Code, Codex, Cursor, Kilo Code) treat a terminal result and process exit as separate events: the runner returns when the result is in, then waits 2 s for the process to exit and SIGTERMs the group if it is still alive. Chat saves the reply as soon as that result is returned. A non-zero status after that result is not a failed run. A run with no result still hits the run timeout. When the run ends, is cancelled, or times out, the runner SIGTERMs that process group and SIGKILLs it after 3 s, so shells and dev servers the CLI backgrounded die with it. The pid, pgid, start token, and command are stored in `{artifacts_dir}/agent-processes.json`. Startup reaps records left by a crash and skips a pid whose start token or command no longer matches. A graceful quit marks each tracked run interrupted and moves an In Progress, In Review, or In QA ticket to Blocked with the comment "This run was stopped because Coppice quit."; the startup sweep does the same for runs still active after a crash. A leader pid reused while orphans still hold the old group is not signaled (follow-up). Stop lines go to `agent-process.log` and `runs/<id>/process-stops.log` (`coppice::agent_process`). Adapters keep their own error wording by mapping `CliExit` / `CliError`, then read final text from their `LineHandler`. OpenCode's per-run `serve` uses the same registry. Mock does not spawn a process. A grandchild that calls `setsid` itself (`pg_ctl start`, a daemon) leaves the group. Each tree is spawned with a random `COPPICE_AGENT_TREE` env tag, so on Linux stopping or reaping the tree also stops tagged processes outside the group, found via `/proc/<pid>/environ` and logged with `"escaped":true`. macOS cannot read another process's environ, so escapees still outlive the run there.

### Adding a connector

1. Descriptor entry in `connectors/src/lib.rs` (plus an id constant), including `install.probe_args`, `probe_proves_auth`, `docs_url`, and `run_contract` — the CLI `doctor` and the System → Connectors page need nothing else from the install fields.
2. Config struct + field in `AgentConnectorsConfig` (`config/src/lib.rs`) and an arm in `AgentConnectorsConfig::enabled(id)` (a config test fails for any descriptor id without one; `coppice connector list` reads it), and an `[agent.connectors.<id>]` section in `config.example.toml` and `deploy/config/config.example.toml`.
3. Adapter in `server/src/providers/`: a `CliInvocation` builder + `LineHandler` driven by `run_cli` (or a custom `AgentProvider`), and a `ModelCatalog`. A structured console publisher must type its events `<name>.console.<kind>` (e.g. `codex.console.tool`); the worker persists exactly that shape for replay.
4. Factory entry in `FACTORIES`.
5. A `McpServerSpec` renderer only if it needs a new `McpWiring` style.
6. If `caps.read_only_tools` is true, add it to `READ_ONLY_CAPABLE_CONNECTORS` (`providers/mod.rs`; a test checks it matches the descriptors).
7. CLI arms in `cli/src/commands/connector/`: `enable.rs` (connectors that get a default `command`), `install.rs`, and `setup.rs` (per-id install and setup steps).
8. A doc in `docs/providers/` and a row in its README.
9. Token usage: set the descriptor's `usage` format (`UsageFormat::None` until a reader exists). With a reader, call `stream.track_usage(descriptor.usage, resumed)` before each CLI process and `stream.observe_usage(&event)` per output event; see [providers § Token usage](providers/README.md#token-usage).

The connector-id literal scan in `providers/registry.rs` derives its ids from `coppice_connectors::all()`, so it needs no edit.

A new `ConsoleKind` also needs branches in `web/src/lib/schemas/connector.ts`, `web/src/features/runs/LiveRunView.tsx`, and `server/src/api/ws/live.rs`.

## MCP gateway (M10)

Runs are **tool-first**: `.agent/context.md` says who the agent is and what the task is, and everything else is pulled through tools instead of being embedded.

```text
mcp/server.rs      streamable HTTP endpoint at POST/GET /mcp (token auth, not session/CSRF)
mcp/token.rs       mint, verify and revoke per-run tokens
mcp/grant.rs       McpAccess (url + token) and the RunToolGrant lifetime guard
mcp/catalog.rs     core tools per context profile (profile matrix)
mcp/source.rs      ToolSource trait; CoreToolSource, SkillToolSource
mcp/registry.rs    ToolRegistry: merge sources, profile filter, denial, limits, call logging
mcp/host.rs        RunToolHost: one token's view of the registry (ToolHost impl)
mcp/wiring.rs      McpServerSpec rendered per connector wiring style
mcp/proxy/         plugin MCP servers: McpTransport seam, stdio + HTTP, shared pool, PluginMcpSource
mcp/tools/         ticket_get, ticket_comments, ticket_runs, board_agents, knowledge_search,
                   knowledge_get, knowledge_flag, knowledge_propose, comment_post, skill_list, skill_load, result_submit
```

**Profile → tool matrix** (`mcp/catalog.rs` `core_tools_for`; skills come from `SkillToolSource`, plugin tools from `PluginMcpSource`):

| Tool | `full` / `human_agent` | `human_chat` / `conversation` | `knowledge_compaction` | `connector_check` |
|------|:-:|:-:|:-:|:-:|
| `ticket_get` | ✓ | ✓ | ✓ (batch tickets) | ✓ (fixed synthetic ticket, no DB read) |
| `ticket_comments`, `ticket_runs` | ✓ | ✓ | ✓ (batch tickets) | — |
| `ticket_search`, `board_agents` | ✓ | ✓ | — | — |
| `knowledge_search`, `knowledge_get` | ✓ | ✓ | ✓ | — |
| `knowledge_flag`, `knowledge_propose` | ✓ | — | — | — |
| `comment_post` | ✓ | — | — | — |
| `result_submit` | ✓ | ✓ (reply) | ✓ (`done` + candidates) | ✓ (any outcome; first valid wins) |
| `skill_list`, `skill_load` | ✓ | ✓ | ✓ | — |
| Plugin tools | assigned | assigned, `readOnlyHint` only | — | — |

A `conversation` run searches tickets and approved knowledge on every board, whether or not the session has a board. The session board only chooses the focus repository (`REPOS.md` / `open_repo`). Those results include `boardName` (null for workspace-scoped knowledge). The same run lists `board_list` and may open any ticket with `ticket_get`, `ticket_comments`, and `ticket_runs`. Agent-scoped knowledge stays visible only to that agent, and pending knowledge stays hidden. Chat stays read-only apart from `result_submit`. `human_chat` stays on its board, and `knowledge_compaction` searches the boards of its batch tickets (plus workspace and agent-scoped items it may see), or returns nothing when the batch has no board.

**Chat proposals.** A `conversation` turn may return `actions` (`create_ticket` / `create_knowledge`) in its `done` result. `job_worker` re-validates them with `parse_chat_actions` and stores them as `proposals` (`status: pending`) in the agent message's `action_metadata`; invalid actions are logged and dropped, and the message is kept. Nothing reaches the board until the human accepts via `POST /api/chat/sessions/{sid}/messages/{mid}/proposals/{pid}/accept` (`ChatService::accept_proposal`, which row-locks the agent message with `FOR UPDATE`) or rejects it. `human_chat` and other profiles reject `actions`.

**Tool sources.** Tools come from an ordered list of `ToolSource`s (`kind`, async `list(scope)`, `call(ctx, tool, args)` → `ToolResult` of text/image content blocks). `ToolRegistry::builtin()` registers Core, then Skill; `AppState::build_tool_registry` (held in `AppState::tools`) adds `PluginMcpSource` third when a database is present. `ToolRegistry` bounds each source's `list` by a list timeout (`[plugins] mcp_list_timeout_secs`, default 10 s): a source that times out contributes no tools for that request and is logged, while core tools are unaffected. `ToolRegistry::call(state, scope, name, args)` is the only router: it merges sources (duplicate name → first wins, warned once), drops non-read-only tools for `human_chat` / `conversation` except `result_submit`, denies unknown names with `denied: tool "<name>" is not available for this run`, applies `mcp.call_timeout_secs` and `mcp.max_output_bytes`, and logs each call to `run_tool_calls` with `source` (`core` / `skill` / `plugin`) and `plugin_id` for plugin-owned tools.

### Adding a tool source

Implement `ToolSource` in `mcp/` and add it to the list in `ToolRegistry::builtin()`. `builtin()` takes no arguments, so a source that needs runtime handles is constructed where the registry is built (`AppState::build_tool_registry(db, secret_store, plugin_mcp, list_timeout)` in `lib.rs`, which adds DB-backed sources such as `PluginMcpSource`; used by `main.rs` and `server/tests/it/common/mod.rs`) and passed to `ToolRegistry::new`. A new `SourceKind` also needs a migration widening the `run_tool_calls.source` check (`'core', 'skill', 'plugin'` in `028_mcp_gateway.sql`). Router, tokens, protocol, and logging stay untouched. Sources that do I/O in `list` (e.g. a plugin MCP server) should bound it, since every `tools/list` and call resolves all sources.

The gateway is authenticated by a per-run bearer token, minted when the run starts and revoked when it finishes, fails, or is stopped. Base URL comes from `mcp.base_url` (default `http://127.0.0.1:<server.port>/mcp`), which is correct in Docker, on the desktop, and in the cloud because the CLIs run beside the server.

Connectors receive the token as `COPPICE_MCP_TOKEN` and configure the gateway per run only — flags, per-process env, or a file under `<artifacts_dir>/runs/<run id>/`. Cursor also writes `<worktree>/.cursor/mcp.json` for the run (no `--mcp-config`; remapping `HOME` hides Keychain login), passes `--approve-mcps`, and restores the file after. A connector that cannot be configured fails with `mcp_unavailable`. Per-connector mechanisms and verification status: [docs/providers/README.md](providers/README.md).

Agents finish with `result_submit`; a submitted result wins over a final JSON blob in the transcript.

**Observability.** `GET /api/agent-runs/{id}/tool-calls` returns the run's `run_tool_calls` oldest first (`tool`, `source`, `pluginId`, `pluginName`, `status`, `error`, `durationMs`, `argsSummary`) plus `skillsUsed` (distinct `name` of successful `skill_load` calls, first-use order). The ticket Runs tab shows them in the run row's **Tools & Skills** tab next to **Knowledge Used**. Live consoles title gateway calls `coppice · <tool>` or `<plugin> · <tool>` using `coppice_connectors::gateway_tool` and the connector's `ToolNameStyle`.

### Plugin MCP proxy

Plugin MCP servers (`.mcp.json` stdio and streamable HTTP entries) are proxied through the gateway as `<plugin>__<tool>`. `rmcp` is used only as a client inside the transports. The first-party **`design`** plugin's `design__*` tools are an in-process **`DesignToolSource`** on the gateway, not a plugin stdio MCP server; the Cursor connector writing `.cursor/mcp.json` in the worktree is unrelated. The user-facing guide (plugin format, settings, writing a plugin) is [plugins.md](plugins.md); `examples/plugins/hello-coppice` is a working example covered by `integration_plugins.rs`.

```text
mcp/proxy/transport.rs  McpTransport (kind, connect) → McpConnection; Transports registry; ProxyError
mcp/proxy/stdio.rs      StdioTransport: child process, minimal env, stderr → tracing (coppice::plugin_mcp)
mcp/proxy/http.rs       HttpTransport: streamable HTTP with resolved headers
mcp/proxy/pool.rs       McpServerPool: one shared instance per (plugin_id, server) across runs
mcp/proxy/source.rs     PluginMcpSource (third ToolSource) + DbPluginServerCatalog
mcp/proxy/naming.rs     exposed tool names
plugins/placeholders.rs pure ${VAR} resolution (resolve, placeholder_keys, setting_sources)
services/plugin_settings_service.rs  encrypted, write-only plugin settings
```

- **Pool.** Lazy start on first `tools` / `call` / `test`, in a spawned task bounded by `mcp_start_timeout_secs` (default 20) so a caller's timeout never cancels a start. Each instance is keyed by a fingerprint of the resolved transport; a different fingerprint (settings or manifest changed) restarts it. Health: `stopped | starting | ready | backoff | unhealthy`. A failed start or closed connection is a failure with exponential backoff (1 s doubling to 60 s); three in a row → `unhealthy` (tools hidden, calls fail) until a Test or a fingerprint change. A placeholder error is `unhealthy` at once. The tool cache refreshes on `notifications/tools/list_changed` and on restart. A reaper stops instances idle for `mcp_idle_shutdown_secs` (default 600). Disabling or git-updating a plugin calls `stop_plugin`; so does a Test of a disabled plugin once it has its results. After a rescan, dir add/move/remove, or git job, servers of plugins no longer `ok` (missing, invalid, shadowed, removed) are stopped (`retain_plugins`). Graceful shutdown calls `shutdown_all`. Concurrent calls share one connection.
- **Source.** `PluginMcpSource` lists only plugins in the token's `plugin_ids` snapshot that are still enabled and `ok`, with decrypted settings; nothing for `knowledge_compaction`. Unsupported, unhealthy, and failing servers are skipped (logged). Descriptions and `readOnlyHint` pass through, so chat profiles see only read-only plugin tools via the registry's filter. Calls are logged with `source = plugin` and `plugin_id`. A call to a down server returns `plugin "<name>" unavailable` (plus a key-only reason such as `: missing setting "X"` or `: unsupported transport "sse"`).
- **Names.** Each part of `<plugin>__<tool>` is sanitized to `[A-Za-z0-9_-]`; names over 50 chars become the first 41 chars + `_` + 8 hex chars of SHA-256 of the unsanitized name, so `mcp__coppice__<name>` stays within 64.
- **Settings.** Keys are the `${VAR}` names used in an entry's command, args, env values, url, and header values (excluding `CLAUDE_PLUGIN_ROOT`); unknown keys are rejected. Values are stored with `SecretService` as `plugin-setting-<plugin_id>-<key>` and are write-only: the API returns `settings: [{ key, configured, source }]`. `source` is where the value would come from at start, from presence only (never the value): `setting` (stored; `configured` is true exactly then), `env` (an allowed, non-empty server environment variable, same rule as resolution), `default` (every reference has `:-default`), or `missing`. Deleting a `plugin_settings` row (directly or via the plugin cascade) deletes its secret (trigger).
- **Placeholders.** Resolved only when a server starts; stored manifests keep them. `${CLAUDE_PLUGIN_ROOT}` → plugin root. `${NAME}` / `${NAME:-default}` → plugin setting, else server environment (never names starting with `COPPICE_`, nor `DATABASE_URL` / `SECRETS_MASTER_KEY`), else `default`, else the start fails with `missing setting "NAME"`. An unterminated `${` is kept verbatim.
- **stdio children.** Environment cleared, then `PATH`, `HOME`, `LANG`, `TMPDIR` from the server when set, then the entry's resolved `env`; cwd is the plugin root; `kill_on_drop`. They run with the server's privileges until M13, so enabling or testing a disabled plugin with stdio servers asks for confirmation. The same confirmation names any `env`-sourced setting keys (keys only), since the server's environment values will be sent to the plugin; both warnings share one dialog.
- **No secret leaves the server.** Plugin responses, Test results, tool results, logs, and errors never contain command, args, env, URL, header, or setting values (`ResolvedTransport`'s `Debug` prints kind and key names only).
- **Test.** `POST /api/plugins/{id}/test` (admin, allowed while disabled) restarts every server of the plugin and returns per-server `status` (`ok | error | unsupported`) and tools; success clears `unhealthy`. Plugin responses carry `mcpServers[].health`.

### Adding an MCP transport

1. Implement `McpTransport` (`kind()`, `connect(spec, cwd)` completing the MCP `initialize` handshake) and its `McpConnection` in `mcp/proxy/`. Error text must never include resolved env values, header values, or credentialed URLs.
2. Register it in `Transports::builtin()` (`mcp/proxy/transport.rs`).
3. If the kind is new to manifests, add the variant to `McpServerTransport` (`plugins/capability.rs`, parsed from `.mcp.json`) and to `ResolvedTransport` + `resolve` / `transport_values` (`plugins/placeholders.rs`); the pool picks the transport by `ResolvedTransport::kind()`.
4. Test it against a loopback stub server, as `server/tests/integration_mcp_transport.rs` does for stdio (`server/tests/support/fake_mcp.rs`) and HTTP — no network beyond loopback.

## Plugins and skills (M10)

Plugins are Claude Code / Cursor format folders, `npx skills` style skills repos, or Claude Code marketplaces (one row per entry), loaded unchanged. Parsing and filesystem work live in `plugins/`; state, rules, and enablement live in the service.

```text
plugins/manifest.rs         parse_plugin: plugin.json + one CapabilityParser per capability
plugins/capability.rs       skills, mcpServers (full stdio/http spec), agents/commands/hooks (unsupported)
plugins/skill_walk.rs       npx-skills compatible SKILL.md walker, skill containers, skills-package detection
plugins/marketplace.rs      expand .claude-plugin/marketplace.json into one row per entry (in-repo or external)
plugins/discover.rs         scan one plugin dir (the dir itself, else each direct child)
plugins/git_install.rs      URL allowlist + shallow clone (the only server-side git clone)
plugins/skills.rs           SkillCatalog: served skills of enabled plugins, ids `<plugin>:<skill>`
plugins/builtin.rs          embedded built-in skills written to mcp.builtin_plugins_dir on start
services/plugin_service.rs  plugin dirs, rescan + shadowing, enable, installs, agent assignment
services/marketplace_service.rs  marketplace sources (Coppice catalog + git), entries, install/update
api/plugins.rs              /api/plugin-dirs, /api/plugins, /api/plugin-installs, /api/agents/{id}/plugins
api/marketplace.rs          /api/marketplace/sources, /api/marketplace/entries, install and update
server/marketplace/coppice/ embedded Coppice catalog (.claude-plugin/marketplace.json + plugins/)
sessions/opencode_run_server.rs  one `opencode serve` per OpenCode run
```

- **Marketplace.** Sources live in `marketplace_sources` (migration `054_marketplace_sources.sql`). The built-in `coppice` source is the embedded catalog, written to `plugins.marketplaces_dir` on every start; git sources are shallow clones under that cache. The cache must not sit inside any plugin dir, or catalog entries would be scanned as plugin rows. Installing a path entry copies its folder into the default plugin dir and rescans; installing an object entry (`github`, `url`, `git-subdir`) runs the same async install job as **Install from git**. `plugins.origin_source_id` / `origin_entry` / `origin_commit` record where a plugin came from; rescans never overwrite them. Placement copies into a dot-prefixed staging sibling (symlinks refused), renames it into place under the plugin-state lock, rescans and stamps `origin_*`. Update renames the old folder aside, swaps the new one in and restores the old one on failure; `rel_path` is unchanged, so the row id (and with it `enabled`, settings and agent access) survives. Object entries clone into `<cache>/.installs/<install id>` first and record progress in `plugin_installs` (`kind` `install` or `update`). On start, `seed_builtin` rewrites the catalog, sweeps `.installs`, and clears `commit_sha` / `refreshed_at` for git sources whose clone is gone, so they show as not fetched until refreshed. Removing a source keeps its installed plugins (`origin_source_id` set to NULL). Catalog plugins pick up the same gateway behaviour as any other plugin, so every connector sees them through `/mcp`.
- **Dirs and scan.** Admin-ordered plugin dirs; the default dir (`[plugins] dir`) always exists. A rescan upserts one row per discovered plugin, keyed by `(plugin_dir_id, rel_path)`; a name already found in an earlier dir is `shadowed`, a vanished row is `missing`, a bad manifest is `invalid`, a remote marketplace entry is `external`. Only `enabled` + `ok` plugins are assignable or served.
- **Discovery.** `discover(dir)` reads `dir` itself (rel_path `""`) if `is_plugin_dir_root(dir)`, else each direct child for which `is_plugin_root(child)` holds. Children whose folder name starts with `.` are skipped (marketplace staging and previous copies live there). A folder is one of three layouts, checked in order:
  1. **Marketplace** (`.claude-plugin/marketplace.json`): `expand_marketplace` yields one row per `plugins` entry instead of the folder. A string `source` is normalized (`./` stripped; absolute or `..` → `source must stay inside the repository`, also when the canonical target leaves the folder), must be a directory (`source path does not exist`), and must hold a `plugin.json` or a skills package (`no plugin or skills found at source`); it is parsed as rule 2 or 3 with rel_path `<folder rel>/<source>` and named by its `plugin.json` name, else the entry name (`parse_plugin_named`). An object `source` yields an `external` row (`manifest.external = { kind, url }`: `github` → `https://github.com/<repo>.git`, `git-subdir` → its `url` with `owner/repo` shorthand expanded and kind `git-subdir:<path>`, `url` → its `url`, others → no URL). Any other `source` → `source must be a path or an object`; an empty, invalid, or reserved entry name → `invalid plugin name`. Entry errors are prefixed `marketplace entry "<name>": `, and external and error rows use rel_path `<folder rel>#<entry name>`. Bad JSON or a non-array `plugins` → one `invalid` row for the folder (`invalid marketplace.json: <reason>`). Every row records `manifest.marketplace = { name }`; entries are never expanded as marketplaces; duplicate rel_paths keep the first row.
  2. **Plugin** (`.claude-plugin/plugin.json`): skills are walked in `skills/` or the `plugin.json` `skills` path(s), 3 levels deep.
  3. **Skills package** (`skill_walk::has_skills_package`): a root `SKILL.md` makes the folder one skill (skill rel_path `""`, named after the folder) and nothing else is searched; otherwise `SKILL_CONTAINERS` (`skills`, `skills/.curated`, `skills/.experimental`, `skills/.system`, `.agents/skills`, `.claude/skills`) are walked 3 levels deep and the folder root 1 level. Name = folder name, version `0.0.0`.

  `is_plugin_dir_root` differs from `is_plugin_root` only in skipping the one-level root search (`has_contained_skills`), so a registered dir holding single-skill clones (`<dir>/<repo>/SKILL.md`) lists each clone instead of collapsing into one plugin.
- **Skill walker.** `skill_walk::walk(root, container, depth)` returns sorted rel paths of dirs holding `SKILL.md`: a skill dir's subdirs are not searched (shallower shadows deeper), dirs named `.*` or `node_modules` are skipped (containers are entered explicitly), and symlink cycles are not followed. Skills reached through a symlink resolving outside the plugin root are listed with error `path escapes plugin root`. A skill's name is its folder name. Duplicate names within one plugin: among error-free skills, the first by rel_path wins and the rest get `duplicate skill name`. `SKILL.md` frontmatter is parsed as YAML (`name` and `description` required strings, descriptions whitespace-collapsed, `invalid frontmatter YAML: <reason>`).
- **Git clones.** A git install clones into `<dir>/<repo name>` and rescans; every row the clone folder produced (its own rel_path, `<root>/…`, and `<root>#…`) is stamped `source = git`, the clone's url/ref/commit, and `git_root = <root>`. No row → the clone is removed and the install fails (`no plugin, skills, or marketplace found in this repository`). `plugin_installs.plugin_ids` lists all produced rows (`plugin_id` = first by rel_path, kept for compatibility; the API returns `pluginIds`). Update of any row with a `git_root` pulls `<dir>/<git_root>` once, stops the MCP servers of every sibling row, and re-stamps them all; vanished entries become `missing`, new ones start disabled. Update of an `external` row → 409.
- **External rows.** Status `external` (migration 033). Enabling → 409 `external plugins cannot be enabled`; they are not assignable (only `enabled` + `ok`), cannot be tested (`plugin is not ok`), and have no skills or MCP servers.
- **Skill switches.** `plugins.disabled_skills TEXT[]` holds skill names switched off via `PUT /api/plugins/{id}/skills/{name}` `{ enabled }` (unknown plugin or skill → 404). A scan that leaves the row `ok` drops names no longer in the manifest. Plugin responses carry `skills[].enabled`; the toggle refreshes `SkillCatalog` without them (`PluginSkillSet::from_manifest` skips disabled names), so `skills_for` and `get` omit them and they vanish from the skill index, `skill_list`, and `skill_load` at once, including for running runs.
- **Catalog.** After any mutation the in-memory `SkillCatalog` is refreshed (serialized) from enabled `ok` plugins, minus their disabled skills. A failed refresh is logged; the next one catches up.
- **Token snapshot.** When a run starts, the worker reads plugins that are enabled and `ok` and either `agent_access = all` or explicitly assigned to that agent, and stores those ids in the run's MCP token scope. `skill_list` / `skill_load` serve built-in skills plus the catalog entries of that snapshot, so an assignment change is not picked up until the next run. Disabling a plugin removes it from the catalog at once, including for in-flight runs.
- **Assignment.** `plugins.agent_access` is `all` or `explicit` (column default `explicit`). `all` includes agents created later and ignores `agent_plugins`. `explicit` is the `agent_plugins` rows for that plugin. `PUT /api/plugins/{id}/agents` `{ mode, agentIds }` replaces that record (`all` deletes the rows). `PUT /api/agents/{id}/plugins` edits the same record: unchecking an `all` plugin converts it to an explicit list of every other current agent; checking a plugin inserts that agent when the mode is `explicit`, and does nothing when the mode is `all`. The agent route rejects any id that is not enabled + `ok`. Saving an agent does not drop a disabled `all` plugin, because that id is omitted from the agent's current list. A new plugin defaults to `all` when it is skills-only and has no local (stdio) MCP server, and to `explicit` with no agents otherwise. Rescans do not change `agent_access`. Preset `default_plugins` (names) insert explicit rows on agent create, skipping unavailable plugins and plugins already in `all`.
- **OpenCode.** Each OpenCode run gets its own `opencode serve` process with a per-run `OPENCODE_CONFIG` pointing at the gateway; the token stays in that process's env. The process is its own session and the group is stopped when the run ends.
- **Capabilities.** `parse_plugin` runs one `CapabilityParser` (`KEY`, `parse(root, plugin_json, layout)`) per capability. A parser returns `CapabilityOutcome::Absent`, `Supported(output)`, `Unsupported(reason)` (recorded in the manifest's `unsupported` as `{ key, reason }`), or `Invalid(reason)` (the whole plugin is `invalid`). `McpServersCapability` reads `.mcp.json`, else the inline `plugin.json` `mcpServers` object (`.mcp.json` wins), into `McpServerEntry { name, transport: Stdio | Http | Unsupported { kind }, error }` with `${…}` placeholders kept verbatim. An unreadable/non-JSON `.mcp.json` or a non-object `mcpServers` makes the plugin invalid; a malformed single entry becomes `Unsupported { kind: "unknown" }` with `error` set. Older stored manifests still deserialize until the startup rescan rewrites them. The plugins API keeps `mcpServers: [{ name, kind }]` and `unsupported: [key]` — commands, env, URLs, and headers are never exposed.

### Adding a plugin capability

1. A `CapabilityParser` in `plugins/capability.rs`, added to the explicit `ctx.parse::<…>()` call list in `parse_plugin` (`plugins/manifest.rs`), and a `PluginManifest` field.
2. Optionally a `ToolSource` that serves it at run time, scoped by `scope.plugin_ids`.
3. Expose it in the plugin response DTO in `api/plugins.rs` (no secrets), `web/src/lib/schemas/plugin.ts`, and render it in `web/src/features/plugins/PluginCard.tsx`.

## Governed knowledge (M06)

Knowledge keeps lifecycle state separate from content. An edit inserts an immutable revision and advances `current_revision_id`; approving (or editing an approved item) activates that revision immediately. Approve, edit, reject, supersede, stale, and expire operations require an optimistic `expectedVersion`.

```text
api/knowledge.rs                          authenticated reads; admin + CSRF lifecycle writes
api/knowledge_compaction.rs               compaction status, Compact now, Retry, Cancel
api/settings.rs                           GET/PUT compaction agent (PUT is admin-only)
domain/knowledge.rs                       types, scope and content validation, risk classification
domain/knowledge_compaction.rs            batch status/trigger, scheduling and byte-budget helpers
services/knowledge_service.rs             revision/lifecycle invariants, compaction inserts, similar items
services/knowledge_compaction_service.rs  queue, batches, drain cycles, completion, failure reconcile
services/workspace_settings_service.rs    compaction agent setting (read-only connectors only)
knowledge/fts.rs                          OR-joined tsquery builder (unaccent, `simple` + `english` stem layers)
knowledge/retrieval.rs                    eligibility CTE, summed inverse-document-frequency ranking with a title boost
knowledge/index.rs                        start-of-run index of matching titles for `.agent/context.md`
knowledge/citations.rs                    citation path validation, anchoring to the default-branch head, storage
knowledge/freshness.rs                    read-time freshness from citations (`current`/`changed`/`missing`/`unknown`/`uncited`)
knowledge/compaction_context.rs           bounded `.agent/context.md` for a compaction run
knowledge/candidates.rs                   lenient parse + strict validation of `knowledgeCandidates`
knowledge/policy.rs                       fail-closed approval policy
services/context_budget.rs                ByteTokenCounter, untrusted delimiters, usage snapshots
workers/knowledge_compaction_scheduler.rs reconcile finished runs, scheduled and drain cycles
workers/job_worker/compaction.rs          executes `compact_knowledge` runs
```

**Retrieval.** Agents pull Knowledge on demand in two steps. `knowledge_search` (approved items only) returns short rows: `id`, `title`, `type`, a snippet, a token estimate and `freshness`. `knowledge_get` returns up to 5 whole entries by id, rendered as untrusted data, and is the only place usage is logged: every returned exact revision is logged once per run in `knowledge_usage_logs`, so `usage_count` means "opened". An id the run cannot see fails like an unknown id. Relational eligibility (approved, active, unexpired, unsuperseded, confidence, board/agent scope) is materialized first. The query is normalized and OR-joined into a tsquery over two layers of the revision's `search_vector`: `simple` (with dotted names and paths also split, so `config.toml` matches `config`) and `english` stems (so `tests` matches `test`). Ranking sums the inverse document frequency of each matching word over the eligible set, so rare words outweigh filler, with a boost for title matches. Zero matches is not an error; a search with a real query that matches nothing writes an INFO log line `knowledge search returned no matches` ([measuring](operations.md#measuring-serving-and-freshness)).

**Start-of-run index.** Full and Human Agent ticket runs get a section in `.agent/context.md` listing up to `knowledge.retrieval.index_rows` (default 10; 0 disables) approved titles ranked against the ticket, with id, type and the token cost of reading each, capped at 3,200 bytes. It lists titles only, is labelled as data, and tells the agent to open items with `knowledge_get`. A failure while building it is logged and never fails the run. The index does not read the repository, so it carries no freshness.

**Citations and freshness.** A compaction candidate or a `knowledge_propose` item may cite up to 10 repo-relative paths (`knowledge/citations.rs`). Paths are validated, and the server anchors each to the default-branch commit when the file exists there; a path that does not resolve is stored unanchored. An edit copies the revision's citations and anchors onto the new revision. A supersede copies them from the item whose text it copies: the superseded item, or the item named by `citationsFromItemId` (the Inbox near-duplicate assist names the pending item). Reviewers cannot add or change citations by hand. On read, search and get report one `freshness` per item: `current` (cited files unchanged since the anchor), `changed`, `missing` (file gone), `unknown` (repository trouble, no repository, or too many citations to check), or `uncited`. Repository problems yield `unknown`, never an error. `GET /api/knowledge/{id}/freshness` backs the Cited code detail on Inbox and Approved cards.

**Agent feedback.** `knowledge_flag` records `outdated`, `wrong` or `confirmed` for an item the run can see, with a reason required for the first two (`knowledge_feedback`, one row per run and revision). A flag is open when it is `outdated` or `wrong`, not dismissed, and newer than the latest `confirmed` on the same revision (view `knowledge_open_flags`). A repeat call from a run replaces that run's row, resets its time and clears any dismissal. Flags attach to the active revision, so Pending items show none, and an edit starts a clean slate. The **Flagged** tab on the Knowledge page (`GET /api/knowledge?flagged=true`) lists live approved items with open flags, most recently flagged first. Cards show each verdict, reason and agent from `GET /api/knowledge/{id}/feedback`; reasons are agent-written text and render as plain text. An admin can close them with **Dismiss flags** (`POST /api/knowledge/{id}/flags/dismiss`), which keeps the rows. Flags never retire an item by themselves; a human decides. `confirmed` closes older flags and re-anchors the item's citations to the current default branch. Chat and compaction runs do not get the tool.

**Working agents propose.** `knowledge_propose` (Full and Human Agent ticket runs only) creates **Pending** items on the run's board with the run's ticket as source, at most 3 per run. The policy never auto-approves them. A close match to an approved or pending item creates nothing and returns that item with status `existing`; a close match to a rejected item also creates nothing and returns it with status `rejected`. Pending agent proposals show only their title (marked unreviewed) in compaction context, so unreviewed agent text does not reach another agent.

**Compaction.** A trigger queues a ticket when it enters Done and removes its unbatched row when it leaves Done. The scheduler starts a drain cycle every `knowledge.compaction.interval_secs` (or on Compact now) when an enabled compaction agent is configured. Each batch is one `compact_knowledge` run of that agent: read-only tools, a scratch directory, no repository, no ticket side effects. It can use `knowledge_search` and `knowledge_get` on its batch tickets' boards. The agent returns `knowledgeCandidates`; invalid candidates (sources outside the batch, board mismatch, unknown types, limits) are dropped with reasons in the batch summary. Valid ones go through the fail-closed policy: workspace scope, supersessions, and high-impact types always need human approval. Success deletes the batch's queue rows and sends no notification. The scheduler's reconcile step fails batches whose run ended without applying a result: tickets return to the queue with `attempts + 1`, and a `knowledge_compaction_failed` notification goes to every user. Cancelled runs release tickets without an attempt or notification. Tickets at `max_attempts` wait for a manual Retry. Operator settings: [Knowledge configuration](operations.md#knowledge-configuration). The context gives each ticket the latest successful run's summary and `changedFiles`, up to 4 `review_feedback` comments first (then the latest others, 8 in all), and near-duplicate pairs among approved items on the same board (or both workspace-scoped). A candidate may cite paths it sees in this input (the server validates them), and may supersede one of those items without a source ticket, which merges duplicates; supersessions stay human-reviewed. With `knowledge.auto_save.allow_verified_citations` on, the allowlist also needs one citation anchored to a commit (the path exists on the default branch; content is not checked).

**Config env:** `WORKTREES_PATH`, `AGENT_WORKER_COUNT` (see `deploy/docker-compose.yml`). Operator bind-mounts host clones; register in-container paths in Settings → Repositories. `AGENT_DEFAULT_PROVIDER` / `agent.default_connector` are obsolete and ignored.

## Ticket git flow

Two per-repository switches in Settings → Repositories drive what happens after a ticket is accepted. Both are off by default, so existing repos behave as before.

- **Merge after accept** merges the ticket branch into the repo's default branch when the ticket is accepted, by a human or by auto-accept.
- **Push after merge** pushes the default branch after any successful merge to it, automatic or manual. It pushes the whole branch, so other unpushed local commits go out too. It is unavailable when `git.push_enabled` is false or the repo has no remote. A merge into another branch never pushes.

```text
domain/git_state.rs               TicketGitState, GitOutcome, needs_action()
services/git_chain.rs             the chain and the per-repo lock (repo_lock)
services/git_state_service.rs     stored outcome, recheck against local git
services/auto_accept.rs           skip human review decision
services/notification_service.rs  create_for_git_needs_action
```

**Chain.** Accept runs merge, then worktree cleanup (always on, via `worktree_cleanup::spawn_cleanup`), then push. A step runs only if the one before it succeeded and its switch is on. The merge is the existing `TicketGitService::merge_ticket_branch`, so the reviewed-commit guard, the clean main checkout rule and the conflict abort still apply. Chains hold a per-repo lock (`git_chain::repo_lock`), so two accepts on one repo never merge at the same time.

**Git state.** The server derives one state per ticket: `InReview`, `NotMerged`, `Conflict`, `MainDirty`, `ChangedAfterReview`, `NotPushed`, `WorktreeKept` or `Merged`. Every state except `InReview` and `Merged` needs action (`needs_action()`). `NotPushed` only counts when push after merge is on. The web renders the state and its next action; it does not decide it.

**Stored outcome.** The chain stores its last failure (`GitOutcome`: conflict, main dirty, not pushed, worktree kept) with a reason, so board lists read it without running git per card. `git_state_service.rs` rechecks the stored outcome against local git when a ticket's git info is read, after a default-branch push from Settings → Sync, and in the hourly worktree sweep. `NotPushed` clears once the local default branch is no longer ahead of its remote-tracking ref (no fetch). `WorktreeKept` clears once the worktree is gone. A merge recorded by `pr_merge_sync` counts as merged. A successful retry clears `Conflict` and `MainDirty`.

**Notification.** A ticket entering a needs-action state creates a `git_needs_action` notification for every user. Merges, pushes and auto-accepts never notify. Tickets already in a needs-action state when the feature shipped get the flag but no notification.

**Skip human review.** A ticket's `skip human review` flag makes `auto_accept.rs` accept it when it would enter `wait_for_final_review`, recorded as accepted by Coppice, then the chain runs. It requires a reviewer or tech-lead pass bound to the reviewed commit, no review round on the ticket requesting changes, and a ticket that was not split. Otherwise the ticket waits for a human with a system comment saying why. Children of a split do not inherit the flag.

## Web frontend

```text
web/src/
  features/     auth, boards, board, tickets, agents, knowledge, plugins, tools, users
  components/   AppShell, ProtectedRoute, shared UI
  lib/          api.ts (fetch + CSRF), schemas/ (Zod), query-client
  styles/       tokens.css (design tokens)
```

- **Routing:** React Router; `/login` public, everything else behind `ProtectedRoute`.
- **Data:** TanStack Query hooks per feature (`useTickets`, `useAgents`, …).
- **API client:** `lib/api.ts` — `credentials: 'include'`, CSRF header on writes.
- **Board:** fixed columns in `features/board/columns.ts`; dnd-kit for drag-and-drop.
- **Plugins:** Settings → Plugins manages dirs, rescan, git installs, enablement, and which agents can use each plugin (**All agents** or **Choose agents**). The agent form's **Skills** checkboxes edit that same assignment (enabled `ok` plugins only); explicitly assigned plugins that became unavailable are shown disabled and dropped on save.
- **Tools:** `/tools` (admin) has **Backup** and **Connectors** tabs; the tab is kept in the URL (`/tools?tab=connectors`). Connectors shows a searchable filtered row list (except `mock`) from `GET /api/tools/connectors`, with details in a side drawer; Run check re-probes one connector, and Test connection picks an agent on that connector, starts a check, and polls it until passed/failed.
- **Knowledge:** `/knowledge` has Pending, Approved, Rejected, and Stale views with provenance and lifecycle controls. Expanded Agent Run details load the immutable **Knowledge Used** audit.
- **Forms:** React Hook Form + Zod schemas in `lib/schemas/`.
- **File previews:** inside the ticket drawer, `TicketMarkdown` turns repo file paths into preview buttons (`features/files/`): paths in prose (with a directory), inline code (`src/a.rs:42`, `README.md`), and relative links. `GET /api/tickets/{id}/files/content?path=` (`ticket_file_service`) serves the file from the ticket worktree, or the repo checkout when there is no worktree. An exact path is tried first; if it is missing, a unique whole-segment suffix from `git ls-files` is served and the resolved path is returned in `x-coppice-file-path` (percent-encoded). Several matches return 409. Paths must stay inside the checkout (no `..`, `.git`, absolute paths, or escaping symlinks). Images are capped at 10 MiB and UTF-8 text at 1 MiB; anything else returns 415. To add a preview kind, extend `FilePreviewKind` on both sides and add a renderer in `FilePreviewModal`.

Visual design tokens and palette: `docs/web/DESIGN.md`.

## CLI

`cli/` — operator CLI: migrate, health, bootstrap, `server start`, `web start`, `connector …` (install/doctor/list from the `connectors` descriptors). Shares TOML config with the server. `coppice web start` serves the built SPA and proxies `/api` to the API.

## Config & artifacts

- Dev host: `config.toml` (see root `config.example.toml`); Docker Compose: `deploy/config/config.toml` (see `deploy/config/config.example.toml`), bind-mounted as `COPPICE_CONFIG`
- Attachments: filesystem under `storage.artifacts_dir` (compose volume `artifact_data`)
- Static SPA (release): `coppice web start` via `[web].static_dir`; desktop mode serves it from the API origin (below)

## Desktop mode (M11)

`coppice-server desktop --data-dir <D> --resources <R>` is the single child process of the Electron shell (`desktop/main.mjs`).

- **Data dir `D`** (Electron `userData`): `config.toml` is generated once; later connector on/off changes patch that file in place and keep comments and other keys. Settings saves the editor text verbatim (after the same startup validation), atomically, and keeps the previous good file as `config.toml.bak`. `secrets/` is generated once and never overwritten. Postgres cluster in `pg/data`, storage dirs.
- **Resources `R`:** `bin/coppice-server`, a pinned Postgres 16 bundle (`desktop/postgres.lock.json`), `web/`, agent templates. The server exports `COPPICE_PG_BIN_DIR` / `COPPICE_PG_LIB_DIR` (`R/postgres/bin`, `R/postgres/lib`) so Tools → Backup runs the bundled `pg_dump` / `psql` by absolute path (with `LD_LIBRARY_PATH` on Linux for that command only); `PATH` is left alone, so agents keep the user's own `psql`.
- **Postgres:** `initdb -U coppice` on first run creates the bootstrap superuser. The server and backup import (`psql` of `database.sql`) connect as `coppice_app` (`LOGIN NOSUPERUSER NOCREATEROLE NOCREATEDB NOREPLICATION NOBYPASSRLS`), which owns the `coppice` database and its schema, tables, sequences, and functions. That role's password is `secrets/pg_app_password` (mode `0600`), created on first launch and on upgrade of an existing data directory. If that file is missing or unreadable at startup, Coppice generates a new password, sets it on the existing role through the superuser connection, writes the file at mode `0600`, and continues. The password is not written to the log. The superuser password stays in `secrets/pg_password` (mode `0600`). It is used to initialise the cluster, to create or adopt `coppice_app`, and to reset a lost application password. Replace keys rotates the superuser password and the application password. Each new password is written to a pending file, applied with `ALTER ROLE`, then that file becomes the current password. A crash in either gap is finished on the next launch. An existing install is adopted on the next launch: the role is created, and ownership of the database, schemas, tables, sequences, views, and functions is moved to it. Superuser connections set `search_path` to `pg_catalog` and those statements name `pg_catalog` objects explicitly, so a database `search_path` cannot redirect them. After adoption, `<data-dir>/pg_app_role_ready` (mode `0600`) records it. Later launches still check the role and database owner from the `postgres` database and do not open the application database as the superuser. A hostile dump cannot use `COPY ... TO PROGRAM` through the runtime login, and a later launch does not run that dump as the superuser. Server installs are unchanged: they connect as the role in `database.url`, and backup import uses that same URL. The Compose dev database role is the Postgres superuser created by `POSTGRES_USER`. Point a server install's `database.url` at a non-superuser owner of the database when that install should refuse `COPY ... TO PROGRAM` the same way. Major-version check, stale `postmaster.pid` cleanup, TCP on `127.0.0.1` and a free port only. `logging_collector` rotates database logs by size (10MB) and age (1 day) into the OS log directory. A database left running from an earlier session is stopped with `pg_ctl stop` on the next launch only when the pid in this data directory's `postmaster.pid` is alive and its command line can be read and names this data directory. If that command line cannot be read, Coppice logs a warning and leaves the process running. Coppice does not match a process by name.
- **Server:** binds `127.0.0.1` on a free port, forces `auth.desktop_mode`, serves `R/web` with SPA fallback on the API origin (`static_web.rs`), then prints `COPPICE_READY url=…` once.
- **Shutdown** on SIGTERM, SIGINT, or stdin EOF (Electron died), bounded to Electron's 15 s window: 5 s drain (including a 3 s SIGTERM grace for agent process groups, then SIGKILL), `pg_ctl stop` fast (5 s) then immediate (3 s), 1 s for the runtime (14 s worst case). A signal during the 60 s `pg_ctl start` wait interrupts that wait and stops Postgres before the process exits, inside the same 15 s window. Electron waits that 15 s before SIGKILL because agent sessions are not in the server's process group. The non-desktop server listens for SIGTERM and SIGINT and runs the same agent-tree stop, after marking each tracked run interrupted and moving an In Progress, In Review, or In QA ticket to Blocked. A crash leaves `agent-processes.json`; the next launch reaps those pids only when the start token and command still match, then the startup sweep applies the same ticket update to runs still queued or running.
- **Electron** resolves the login-shell `PATH` for agent CLIs, keeps the server's stdout and stderr in an in-memory ring for the failure window, shows a failure window if the ready line does not arrive, and checks GitHub releases (prereleases included, drafts skipped) for the update banner without blocking startup. Signed macOS builds install that update with `electron-updater`; unsigned macOS builds open the release page; Linux points at apt. It does not append `server.log`. The server writes `coppice.*.jsonl` (past days as `coppice.*.jsonl.zst`) and Postgres logs (`postgresql-*.log`, plus `postgres.log` for startup lines) in the OS log directory (`~/Library/Logs/Coppice` on macOS; `$XDG_STATE_HOME/Coppice/logs` or `~/.local/state/Coppice/logs` on Linux). Those Postgres files count toward the 256 MiB cap and follow `retention_days`. The sweep never deletes the file Postgres is writing.

## Milestone evolution

Each milestone adds modules/tables/endpoints documented in `docs/milestones/M0N-*.md`. Through M06 the system includes boards, repositories, tickets, collaboration workflow, live agent runs, governed long-term knowledge, and bounded/auditable context assembly. M07–M09 add git/PR actions with forge secrets, managed connectors, and Agent Chat. M10 adds plugins and the MCP gateway; M11 the desktop app and release pipeline. **Next:** M12 beta release (site + installable desktop), then M13 security & sandbox, then M14 role-owner agents.
