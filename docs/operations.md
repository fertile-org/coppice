# Operations reference

Compose for agents/CI, configuration detail, knowledge compaction settings, and Makefile catalog. For dev setup, release, and end-user install see [development.md](development.md).

## Configuration

Coppice uses TOML config files — not `.env` files.

| Location | Priority | Purpose |
|----------|----------|---------|
| Built-in defaults | lowest | `coppice-config` |
| `~/.config/coppice/config.toml` | middle | Per-user global (host installs) |
| `./config.toml` (cwd) | higher | Host dev (from root `config.example.toml`) |
| `deploy/config/config.toml` | Docker | Compose bind-mount |
| `COPPICE_CONFIG` | higher | Explicit file path |
| Environment variables | highest | `DATABASE_URL`, `COPPICE_*`, … |

`make compose-up` creates `deploy/config/config.toml` when missing. After editing it: `docker compose -f deploy/docker-compose.yml up -d --force-recreate server`.

### Agent stack vs human `config.toml`

| | `make compose-up` | `compose-local-up` + host API |
|--|--|--|
| Postgres port | 5432 | 5433 |
| API | Docker `:5000` | Host `:5000` |
| Config | `deploy/config/config.toml` | `./config.toml` |
| Migrations | Auto on container start | `make migrate` |

Host `config.toml` does not affect the Docker server. Do not run `make migrate` against the wrong port.

### Auth / desktop mode

| Setting | Purpose |
|---------|---------|
| `auth.desktop_mode` | When `true`, SPA auto-calls `POST /api/auth/desktop-session` and hides login / account chrome / Users nav. Keep `false` for multi-user cloud. |
| `auth.desktop_allowed_hosts` | With `desktop_mode`, only requests whose `Host` (and, on `desktop-session`, `Origin`) matches one of these `host:port` values are served — blocks DNS rebinding. Empty (default) disables the check, as Docker/dev proxies rewrite `Host`; the desktop app sets `127.0.0.1:<port>` and `localhost:<port>`. |
| `auth.bootstrap_admin_email` / `password` | Create first admin on empty DB (required for desktop auto-session). |

Login APIs remain available for tools and future cloud hosting.

The installed desktop app (`coppice-server desktop`) forces `auth.desktop_mode = true` and generates its own `config.toml` in the app data dir on first run. That file is not replaced on later launches; connector on/off from the app is patched into it. Admins can open the same file under Settings. A save is checked before it is written, keeps comments and formatting, and stores the previous good copy as `config.toml.bak`. Connector changes apply immediately. Other keys apply after a restart. See [architecture.md — Desktop mode](architecture.md#desktop-mode-m11).

### Repositories (desktop)

- Electron shell exposes **Browse…** for local checkouts (`window.coppiceDesktop.pickDirectory`).
- Pull / push / fetch use the checkout’s configured `origin` (SSH agent or credential helper). A stored forge token is optional. When a repository has no saved token, Coppice reads `gh auth token` for that remote’s host and uses it for GitHub API calls and token HTTPS push. The `gh` token stays on the server, is cached for at most 5 minutes, and is re-read once after GitHub rejects it.
- Ticket **Create PR** opens a pull request when the remote is github.com. **Open compare URL** remains available. If neither a saved token nor a usable `gh` login is present, the ticket asks the user to sign in with GitHub CLI or save a token.
- A background sweep (startup, then every 5 minutes) asks the GitHub API about Done tickets that are accepted but unmerged, when the remote host is exactly `github.com` and a saved token or `gh` login is available. A merge commit, squash, or rebase into the default branch records `merged_at` so the board label clears. GitHub Enterprise hosts are not swept.

## Default Docker stack (agents / smoke)

```bash
make compose-up
```

Local stack: `deploy/docker-compose.local.yml`.

### Host repos for agents

| Env / path | Meaning |
|------------|---------|
| `COPPICE_REPOS_HOST` | Host directory (default `$HOME/coppice/repos`) |
| `/repos/<name>` | Register in Settings → Repositories |
| `COPPICE_UID` / `COPPICE_GID` | API user in container (`make compose-up` sets from `id -u` / `id -g`) |

Connectors: [docs/providers/](providers/README.md), [M08](milestones/M08-connector-operator-cli.md).

### Host port overrides

```bash
COPPICE_PG_PORT=55432 COPPICE_SERVER_PORT=15000 COPPICE_WEB_PORT=15001 \
COPPICE_API_URL=http://localhost:15000 COPPICE_WEB_URL=http://localhost:15001 \
  make e2e-smoke
```

## Knowledge configuration

Settings live under `[knowledge]` and `[knowledge.compaction]` in TOML. There is no embedding provider: retrieval is Postgres full-text search, and extraction is done by an agent.

| Key | Default | Meaning |
|-----|---------|---------|
| `knowledge.enabled` | `true` | Master switch for retrieval and the compaction scheduler |
| `knowledge.poll_interval_ms` | `500` | Scheduler tick (reconcile finished runs, continue drain cycles) |
| `knowledge.web_citation_expiry_days` | `90` | Default days until a `knowledge_propose` item with an https citation expires (`expiresInDays` overrides; path-only proposals stay unexpired) |
| `knowledge.retrieval.index_rows` | `10` | Titles listed in a Full run's start-of-run index (3,200 bytes at most); `0` turns the index off |
| `knowledge.compaction.interval_secs` | `1800` | Time between scheduled compaction cycles |
| `knowledge.compaction.batch_max_tickets` | `10` | Done tickets per batch (one agent run) |
| `knowledge.compaction.batch_max_source_bytes` | `200000` | Byte budget for a batch's ticket snapshots |
| `knowledge.compaction.max_candidates_per_batch` | `20` | Candidates kept from one run; extras are dropped |
| `knowledge.compaction.max_attempts` | `3` | Failed attempts before a ticket waits for a manual Retry |

**Compaction agent.** An admin picks an existing agent on the Agents page (**Knowledge compaction** card, `PUT /api/settings/knowledge`). With no agent configured, Done tickets still queue but nothing is compacted. The agent runs in a scratch directory under `WORKTREES_PATH/knowledge-compaction/`. A live write test has confirmed OpenCode, Codex, and Cursor block writes. Claude Code's read-only flags are untested. Kilo Code does not enforce read-only tools. The server still accepts a connector when `caps.read_only_tools` is set, and rejects the others when saving. It fails closed if the connector changes later.

**Lifecycle.** Moving a ticket to Done queues it. Every `interval_secs`, or on **Compact now** from the Knowledge page, a drain cycle runs batches until the queue is empty or a batch fails. Candidates land in the Pending inbox under the fail-closed approval policy. Success sends no notification. A failure fans out a `knowledge_compaction_failed` notification to every user, returns the tickets to the queue with one more attempt, and shows a Retry banner. Cancel releases the tickets without counting an attempt.

**Optional lighter review.** `knowledge.auto_save.allow_verified_citations` (default `false`) narrows auto-save; it never widens it. Auto-save stays off unless `knowledge.auto_save.enabled = true` and the type is in `allowed_types`. With the option on, a candidate is also saved without review only when at least one of its citations is anchored to a commit, meaning the cited path exists on the default branch of the repo when compaction finishes. This does not check that the content is correct. Confidence must still be `high`. High-impact types, workspace scope, supersessions and merges, and candidates the agent flagged for review still wait in the Inbox, and `knowledge_propose` items always land Pending. The status strip on the Knowledge page shows `Oldest in Inbox: N days` for the oldest Pending item.

### Measuring serving and freshness

Compare periods with `knowledge.retrieval.index_rows` set to `0` and to `10`. Run these against the Coppice database with `psql`; change the interval as needed.

```sql
-- Share of Full runs that searched or opened knowledge.
SELECT count(*) FILTER (WHERE EXISTS (
         SELECT 1 FROM run_tool_calls t
         WHERE t.run_id = r.id AND t.tool IN ('knowledge_search', 'knowledge_get')))::float
       / NULLIF(count(*), 0) AS share_using_knowledge
FROM agent_runs r
WHERE r.context_profile = 'full' AND r.created_at > now() - interval '14 days';

-- Flags per opened item (outdated or wrong, over knowledge_get opens).
SELECT (SELECT count(*) FROM knowledge_feedback
        WHERE verdict IN ('outdated', 'wrong') AND created_at > now() - interval '14 days')::float
       / NULLIF((SELECT count(*) FROM knowledge_usage_logs
                 WHERE included_at > now() - interval '14 days'), 0) AS flags_per_open;

-- Age of the oldest item waiting in the Inbox.
SELECT now() - min(created_at) AS oldest_pending
FROM knowledge_items WHERE status = 'pending';
```

The zero-result search rate comes from the server log. Each `knowledge_search` call with a real query that matches nothing writes one INFO line with the message `knowledge search returned no matches`, plus `run_id` and the query (cut at 200 characters). Count those lines per period in `coppice.*.jsonl` (for example `grep -h 'knowledge search returned no matches' coppice.*.jsonl | wc -l`) and divide by the number of `knowledge_search` rows in `run_tool_calls` for the same period. Consider embeddings only if these queries show paraphrase misses.

## Plugins

The default plugin dir is `[plugins] dir` (`COPPICE_PLUGINS__DIR`). In the default Docker stack it is `/data/plugins`, backed by the `plugin_data` volume, so git-installed plugins survive container rebuilds. Extra dirs are added in Settings → Plugins. Each plugin is available to all agents or to an explicit list of agents; that choice is kept across rescans. Changing `[plugins] dir` repoints the default dir: plugins recorded under the old path are forgotten along with their agent assignments, and plugins in the new dir are scanned as new, disabled plugins.

Two conditions stop the server at startup (`AppState::init_plugins`): the configured `[plugins] dir` cannot be created, or its path is already registered as a non-default plugin dir (remove that dir in Settings → Plugins, or pick another path). Plugin scan and skill-loading failures are only logged.

## Makefile targets

| Target | What it does |
|--------|----------------|
| `make compose-local-up` / `down` | Local Postgres (:5433) |
| `make tools` | Install cargo-nextest + cargo-watch |
| `make server-dev` | API + cargo-watch |
| `make compose-up` / `down` | Full Docker stack |
| `make migrate` / `bootstrap` | Host CLI (reads `./config.toml`) |
| `make web-dev` / `web-build` | Vite dev / production build |
| `make desktop` / `desktop-test` | Electron dev shell (needs web on :5001) / desktop unit tests + shell smoke |
| `make desktop-dist-dir` / `desktop-smoke` | Unpacked desktop package under `desktop/dist/` (`POSTGRES_DIR=` skips the Postgres download) / headless smoke against it |
| `make test` / `test-unit` / `test-smoke` | Rust tests (parallel with cargo-nextest) |
| `make clippy` / `make clean` | Lint / reclaim `target/` |
| `make release-tar` | Release tarball → `dist/` |
| `make e2e-smoke*` | Browser/stack smokes |
| `make screenshot` | Desktop-mode marketing stills and GIF (`coppice-screenshot` Compose project, not CI) |

## Disk usage / cleanup

Rust `target/` can grow to 10+ GB. After a **successful** full test pass for a task: `make clean`. Do not run `clean` before every incremental `cargo test`.

## CLI commands

```bash
coppice migrate
coppice health
coppice health --check-database
coppice bootstrap admin --email <email> --password <password>
coppice server start
coppice web start
```
