# Plugins

Want an agent to follow your checklist, or call a tool it doesn't have? Plugins add **skills** and **tools** to Coppice agents. This guide covers the **Plugins** page in the sidebar and writing your own plugin. Contributors: how Coppice wires plugin tools into agent runs is in [architecture.md](architecture.md) (MCP gateway, plugin MCP proxy).

## What a plugin is

A plugin is a folder in the Claude Code / Cursor plugin format. It can contain:

| Part | File | What the agent gets |
|------|------|---------------------|
| Skills | `skills/<name>/SKILL.md` | Markdown instructions. The agent sees each skill's name and description and loads the full text with `skill_load` only when it needs it. |
| Tools | `.mcp.json` | MCP servers the plugin starts (stdio) or connects to (HTTP). Their tools appear to the agent as `<plugin>__<tool>`. |
| Settings | `${VAR}` placeholders in `.mcp.json` | Values a tool needs (API keys, paths). Entered in the plugin details drawer, stored encrypted, never shown again. |

A plugin is not a rule set and does not change workflow, statuses, or permissions. Coppice's own rules (collaboration, splitting, role stages) ship as the built-in `coppice` plugin, which every agent always has.

Coppice also ships a first-party **`design`** plugin for UI and technical option sets. It is **auto-enabled** and granted to **All agents** by default. Agents use gateway tools `design__create`, `design__write`, `design__publish`, and `design__list` to **publish** options for the human to **Choose** in Plan Review (not via a stdio MCP child from `.mcp.json`).

- **UI** (`design-ui-options`): for tickets that change what people see. The agent reads `DESIGN.md`, then theme or token files, then two or three existing screens, and publishes two or three HTML options that differ in layout. Each option covers empty, loading, and error when those states matter. A check for contrast, tap size, phone and desktop layout, and plain copy runs before publish. A `{{design:<setId>}}` marker goes under the plan section that choice decides. Work runs and sub-tickets follow the option in use; `design__list` / `ticket_get` give the path of its HTML so a building agent can read the mockup. Files stay under 512 KiB, and a set under 2 MiB.
- **Design system** (`design-system`): writes `DESIGN.md` at the repo root when a ticket asks for one. The plan only proposes that ticket. The file is markdown plus YAML tokens taken from the code that already exists.
- **Technical** (`design-technical-options`): for costly architecture, module-boundary, or dependency decisions during planning only. The skill's gate must pass (genuine alternatives, material tradeoff, costly undo). Options are structured fields plus an optional mermaid flowchart sketch — no HTML. At most two technical sets per plan. When the gate fails, the planner lists rejected alternatives in the plan instead of publishing a set.

**Reviewing upstream design notes.** The UI and design-system skills adapt ideas from pinned files listed in [THIRD_PARTY_NOTICES.md](../THIRD_PARTY_NOTICES.md). They are not loaded from those repos at runtime. To review later: open each pinned commit, compare it with the current file upstream, and port only the parts that still help Coppice tools (`design__list`, `design__create`, `design__write`, `design__publish`, `result_submit`). Then bump the commit SHA in the skill comment and in `THIRD_PARTY_NOTICES.md`. Do not replace a Coppice skill with an upstream file.

The agent must name a **recommended** option (and a one-line reason for technical sets), and the plan is written around the option in use (the human's choice, otherwise the recommendation). Picking a different option while the plan is in Plan Review has the planner rewrite the plan around it: Approve stays disabled until the rewrite finishes, and once the plan is approved the choice is final. Publishing stays optional: Plan Review only waits while a plan run is queued or running. Turn the plugin off on its Installed row, or drop it from an agent's access list, if you do not want that flow.

`commands/`, `agents/`, and `hooks/` folders are detected and listed as **Not supported yet**; they never run.

### Marketplace

The Plugins page has three tabs: **Installed** (every installed plugin, whatever its origin), **Marketplace**, and **Custom** (remote MCP / Composio, install from git, plugin directories). The **Marketplace** tab lists plugins you can install with one click, with search, source and category filters, 24 entries at a time (**Load more** shows more). **Manage sources** opens a dialog with the source list. There are two kinds of source:

- **Coppice** (built in, always listed). The catalog lives in `server/marketplace/coppice/`. It is embedded in the server and written to the marketplace cache on every start, so it works offline. The first entry is `github`: skills for issues, pull requests, reviews and CI, plus an MCP server that needs a `GITHUB_PERSONAL_ACCESS_TOKEN` setting.
- **Git sources** you add by URL. Coppice shallow-clones the repository, reads its `.claude-plugin/marketplace.json`, and lists its entries. Adding a source fetches it right away; if that fetch fails, the source stays registered and the dialog says so. **Refresh** (or **Retry**) pulls it again; removing a source keeps the plugins you installed from it.
- **claude-plugins-official** (`https://github.com/anthropics/claude-plugins-official.git`, `main`), Anthropic's official directory, is seeded once by migration `056`. It is a normal git source: it is labelled **Community**, can be removed, and does not come back after removal. If a source with that name already existed, it is left unchanged.
- **claude-community** (`https://github.com/anthropics/claude-plugins-community.git`, `main`), **superpowers-marketplace** (`https://github.com/obra/superpowers-marketplace.git`, `main`), and **ponytail** (`https://github.com/DietrichGebert/ponytail.git`, `main`) are seeded once by migration `061`. They follow the same rules: labelled **Community**, removable, not restored after removal, and skipped when that name or git URL is already registered.

When the **Marketplace** tab opens, each source that has never been fetched, or whose last refresh is older than 24 hours, is refreshed in the background (once per page visit). Each source chip shows a spinner while that refresh or its first entries load, a count when it is ready, or an error; click the failed chip to retry that source. Entries from healthy sources stay usable while others load or fail. Recognized entries (such as `github`) get a bundled brand icon, others a generic one; no icons are fetched at runtime.

Entries with a path `source` install from the source folder. Entries with a `github`, `url` or `git-subdir` source are cloned as a background install job, the same as **Install from git**. When an object source sets `sha` (a 40-character hex commit), Coppice fetches and detaches at exactly that commit and does not fall back to the branch tip; `sha` wins over `ref`. `npm` entries are listed but cannot be installed yet.

Installing an entry adds one plugin folder to your default plugin directory. The plugin starts **disabled**, so turn it on and fill in its settings first. **Update** on a catalog plugin replaces the folder and keeps the same plugin id, so enabled state, settings and agent access stay.

Catalog plugins work for every agent you give access to, whatever its connector, because they reach the agent through the Coppice MCP gateway. Coppice does not write into any CLI config (`~/.claude`, `~/.cursor`, `~/.codex`, …) or into the worktree. Cards show **Coppice** or **Community: not reviewed by Coppice**.

Placeholders such as `${GITHUB_PERSONAL_ACCESS_TOKEN}` resolve from the plugin's settings first, then from the server's environment. A catalog plugin can therefore pick up that variable from the host without a setting. The details drawer shows where the value came from.

**Contributing to the Coppice catalog:** add a folder under `server/marketplace/coppice/plugins/<name>/` and list it in `server/marketplace/coppice/.claude-plugin/marketplace.json`. Skills should name only `<plugin>__<tool>` gateway tools and generic shell or git commands, never one CLI. The unit test that parses every embedded entry must pass.

**Two GitHub tokens:** the repository token from Settings (used by the git and PR features, M07) and the `github` plugin's `GITHUB_PERSONAL_ACCESS_TOKEN` (used by its MCP server) are separate. Setting one does not set the other. When a repository has no saved token, those git and PR features can use `gh auth token` instead.


### Supported layouts

Coppice reads repositories the way the rest of the ecosystem publishes them, without restructuring:

| Layout | Recognized by | Becomes |
|--------|---------------|---------|
| Claude Code plugin | `.claude-plugin/plugin.json` | One plugin. Skills are searched in `skills/` (or the `skills` paths in `plugin.json`). |
| Skills repo (`npx skills add` layout) | A root `SKILL.md`, or `SKILL.md` files in `skills/`, `skills/.curated/`, `skills/.experimental/`, `skills/.system/`, `.agents/skills/`, `.claude/skills/`, or one level below the folder (`<name>/SKILL.md`) | One plugin named after the folder, version `0.0.0`. A root `SKILL.md` makes the whole folder a single skill. |
| Marketplace file | `.claude-plugin/marketplace.json` (the file format Coppice reads) | One plugin per entry in its `plugins` list (see below). |

Skills are found up to 3 folders deep inside each skills folder (`skills/<category>/<group>/<name>/SKILL.md` at most). A folder with a `SKILL.md` is one skill; nothing below it is searched. Folders starting with `.` and `node_modules` are skipped. A skill's name is its folder name.

**Marketplaces.** Each `plugins` entry with a path `source` (`"./plugins/foo"`, `"plugins/foo"`, or `"./"`) is read as a plugin or skills folder inside the repository. It is named by its `plugin.json` `name`, or else the entry `name`, and its details show `From marketplace <name>`. Entries whose `source` is an object (`github`, `git-subdir`, `url`, `npm`, …) live in another repository and are not fetched: they appear with status `external`, a link to their repository when Coppice can derive one, and an **Install from git** button that fills in the install form. When the marketplace is added as a source on the **Marketplace** tab, the same entries install from there instead, one plugin each. If two entries point at the same path, the first one is used.

## Using plugins

### 1. Add a plugin

On **Plugins → Custom**, you can:

- **Connect Composio** (featured card): paste a Composio consumer API key from [AI Clients](https://platform.composio.dev). Coppice creates a standard remote-HTTP plugin named `composio` pointed at `https://connect.composio.dev/mcp` with the `x-consumer-api-key` header. There is no Composio SDK in Coppice.
- **Add MCP server:** name (plugin slug), remote URL, and optional headers. Header **values** are stored as encrypted settings; `.mcp.json` keeps only `${UPPER_SNAKE}` placeholders (for example `x-consumer-api-key` → `${X_CONSUMER_API_KEY}`). The dialog runs **Connect → Test → Agents**: create the plugin (still disabled), **Test** (works while disabled), then enable and grant agents. Closing after a failed Test leaves the disabled plugin so you can fix the key later.
- **Install from git:** paste a repository URL (and optionally a branch or tag) and pick a target directory. Coppice clones it with your computer's git credentials into `<directory>/<repo name>`. Any supported layout works; a marketplace or skills repo can produce several plugins, and the success message lists them (`Installed <repo>: 3 plugins (a, b, c)`). A repository with no plugin, skills, or marketplace is removed again and the install fails. Git-installed plugins get an **Update** button.
- **Add a plugin directory:** a folder on your computer, such as `~/coppice-plugins`. If the folder itself is a plugin, skills repo, or marketplace, it is read as that. Otherwise each direct subfolder that is one becomes a plugin. For the directory itself, `<name>/SKILL.md` subfolders do not count (only a root `SKILL.md` or skills in `skills/`, `.agents/skills/`, … do), so a directory holding several single-skill clones lists each clone as its own plugin. Deeper folders are ignored, and so are folders whose name starts with `.` (Coppice uses those for in-progress marketplace installs). Press **Rescan** after changing files. **Browse…** opens a folder picker.

Directories are scanned in order. If two plugins have the same name, the one in the earlier directory is used and the other is marked `shadowed`. Use the arrows to reorder.

`${VAR}` placeholders still fall back to the Coppice server environment when a setting is missing. Prefer distinctive keys such as `X_CONSUMER_API_KEY` for remote MCP headers so a host env var does not silently win.

To try the flow, add the [`examples/plugins`](https://github.com/fertile-org/coppice/tree/main/examples/plugins) folder from GitHub. It contains `hello-coppice`, which has one skill and one tool. It needs `node` on your computer's PATH.

### 2. Enable it and fill in settings

Plugins start **disabled**. Open a plugin's row, then:

1. If the details list **Settings**, enter the values and **Save**. If you haven't saved a value, a badge shows where it would come from: **From your environment** (an environment variable with the same name that Coppice was started with), **Default** (the plugin's built-in default), or **Missing** (the plugin's MCP server won't start until you set it). If you open Coppice from the Dock or your app menu, variables set in your shell profile may not reach it, so enter the value in the details instead.
2. Press **Test** to start the plugin's MCP servers and list their tools. This works while disabled.
3. Turn on the switch on the row to enable it.

**Switching skills off.** Each skill in the details has its own switch; the header reads `Skills (12 of 30 on)` when some are off. A switched-off skill is hidden from every agent that has the plugin, at once (including running runs): it is left out of the skill list, and `skill_load` reports it as not found. The setting is workspace-wide, kept by skill name across rescans and updates. The built-in `coppice` skills cannot be switched off.

A plugin with local (**stdio**) MCP servers runs programs on your computer with your computer's privileges. Before you turn one on, or test it while it's off, Coppice asks you to confirm:

> Local MCP servers run on your computer with your computer's privileges.

The same prompt names any settings whose value would come from your computer's environment. Only install plugins you trust.

### 3. Choose which agents can use it

In the plugin details, **Which agents can use it?** is **All agents** or **Choose agents**. **All agents** includes agents you create later. **Choose agents** is a checklist; the row reads **All agents**, **1 agent**, **N agents**, or **No agents**.

The agent form has the same choice under **Skills**. Checking or unchecking a plugin there updates the plugin row, and editing the details updates the agent form. One assignment record backs both.

Skills-only plugins start as **All agents**. A plugin that runs a local MCP server starts as **No agents**. A later rescan keeps the choice you made.

Changes apply from each agent's next run. Only enabled plugins with status `ok` are used. Agent presets may still name plugins to add when a missing roster role is created on startup.

What each kind of run gets from attached plugins:

| Run | Skills | Tools |
|-----|--------|-------|
| Ticket runs | yes | all |
| Chat (human chat, conversation) | yes | read-only tools only (`readOnlyHint`) |
| Knowledge compaction | yes | no |
| Connector checks (Tools → Connectors) | no | no |

### 4. Check that it is used

Open a ticket's **Runs** tab and expand a run. **Tools & Skills** lists every tool call (plugin calls show the plugin name) and the skills the agent loaded. The live console titles plugin calls `<plugin> · <tool>`.

### Status and health

| Plugin status | Meaning |
|---------------|---------|
| `ok` | Loaded; can be enabled and given to agents. |
| `shadowed` | A plugin with the same name in an earlier directory is used instead. |
| `missing` | The folder is gone. Agent assignments are kept and return when the folder does. |
| `invalid` | The plugin could not be read; the row shows the error. |
| `external` | A marketplace entry that lives in another repository. It cannot be enabled, tested, updated, or attached; install it from the **Marketplace** tab after adding its marketplace as a source, or separately with **Install from git** in its details. |

**Update** pulls the whole cloned repository once and refreshes every plugin that came from it (the button's tooltip says `Updates all N plugins from this repository` when there are several). Their MCP servers are stopped. Plugins whose entry disappeared become `missing`; new entries appear disabled.

| Server health | Meaning |
|---------------|---------|
| `stopped` | Not running. Starts on first use (a run or Test) and stops after being idle. |
| `starting` | Starting. |
| `ready` | Running; tools available. |
| `backoff` | Failed recently; retried with increasing delay. |
| `unhealthy` | Failed three times in a row; its tools are hidden until you fix the cause and press **Test**. |

### Troubleshooting

| Symptom | Fix |
|---------|-----|
| Plugin does not appear | Is it the plugin directory itself or a direct subfolder of it? Are its skills within 3 levels of a skills folder? Press **Rescan**. |
| Install fails with `no plugin, skills, or marketplace found in this repository` | The repository has none of the supported layouts at its root. **Install from git** cannot install a subfolder; publish it as a `git-subdir` entry in a marketplace and install it from the **Marketplace** tab. |
| `invalid` with a JSON error | Fix `plugin.json` or `.mcp.json` and rescan. |
| `invalid marketplace.json: …` | The marketplace file is not valid JSON, or `plugins` is not an array. |
| `marketplace entry "<name>": source must stay inside the repository` | The entry's path is absolute, contains `..`, or resolves outside the marketplace folder. |
| `marketplace entry "<name>": source path does not exist` | The entry's path is not a folder in the repository. |
| `marketplace entry "<name>": no plugin or skills found at source` | The folder exists but has no `plugin.json` and no `SKILL.md` in a supported place. |
| `marketplace entry "<name>": source must be a path or an object` | `source` is missing or has another type. |
| `marketplace entry "<name>": invalid plugin name` | The entry name is empty, reserved (`coppice`), or not `A-Z a-z 0-9 . _ -` (starting with a letter or digit, at most 64 characters). |
| A skill shows an error | `SKILL.md` needs YAML frontmatter with both `name` and `description` (`invalid frontmatter YAML: …` means the block does not parse). The rest of the plugin still works. |
| A skill shows `duplicate skill name` | Another skill in the same plugin has the same folder name; the first by path is used. |
| A skill shows `path escapes plugin root` | The skill folder or its `SKILL.md` is a symlink pointing outside the plugin. |
| Test says `missing setting "X"` | Enter setting `X` in the plugin details, or give it a default in `.mcp.json`. |
| Test fails to start a stdio server | Is the command installed and on your PATH? Coppice reads your PATH from your login shell when it opens, so quit and reopen Coppice after installing something new. |
| Agent never uses the plugin | Is it enabled, and can that agent use it (**All agents**, or that agent is checked)? Check the run's **Tools & Skills** tab. |

## Writing a plugin

Start from [`examples/plugins/hello-coppice`](../examples/plugins/hello-coppice):

```text
hello-coppice/
├── .claude-plugin/
│   └── plugin.json
├── .mcp.json
├── server/
│   └── index.mjs
└── skills/
    └── greeting-style/
        └── SKILL.md
```

### `plugin.json`

```json
{
  "name": "hello-coppice",
  "version": "0.1.0",
  "description": "Example plugin: one skill and one MCP tool that greets people.",
  "author": { "name": "Coppice" }
}
```

`name` must be unique across your plugin directories; it prefixes every tool (`hello-coppice__greet`) and skill (`hello-coppice:greeting-style`). Keep it short, lowercase, with `-` or `_`.

**Skills-only folder:** a folder with no `plugin.json` but skills in any layout from [Supported layouts](#supported-layouts) (a root `SKILL.md`, `skills/`, `.agents/skills/`, `.claude/skills/`, or `<name>/SKILL.md` subfolders) also works. Its name is the folder name and its version is `0.0.0`.

**Marketplace:** to publish several plugins from one repository, add `.claude-plugin/marketplace.json` with a `plugins` array of `{ "name": "...", "source": "./plugins/foo" }` entries. Each entry becomes its own plugin; one **Update** refreshes them all.

### Skills

```markdown
---
name: greeting-style
description: How to greet people in ticket comments. Load before writing a greeting.
---

# Greeting style

1. Call the `hello-coppice__greet` tool with the person's name.
...
```

- The frontmatter is YAML; `name` and `description` are required non-empty strings. Other keys (`license`, `allowed-tools`, …) are ignored. Multi-line descriptions (`>` or `|`) are joined into one line.
- The skill's id is `<plugin>:<folder name>`; if `name` differs from the folder name, the folder name is used.
- The description is all the agent sees until it loads the skill, so say **when** to use it.
- Keep the body focused on one task. Refer to tools by their full `<plugin>__<tool>` name.

### MCP servers (`.mcp.json`)

**Local (stdio):** Coppice starts the command and talks MCP over stdin/stdout.

```json
{
  "mcpServers": {
    "hello": {
      "command": "node",
      "args": ["${CLAUDE_PLUGIN_ROOT}/server/index.mjs"],
      "env": { "HELLO_GREETING": "${HELLO_GREETING:-Hello}" }
    }
  }
}
```

- The working directory is the plugin folder; `${CLAUDE_PLUGIN_ROOT}` is its absolute path.
- The process gets a minimal environment: `PATH`, `HOME`, `LANG`, `TMPDIR` from Coppice, plus the entry's `env`. Pass everything else through `env`.
- stdout is for MCP messages only; log to stderr.

**Remote (HTTP):** streamable HTTP MCP endpoints.

```json
{
  "mcpServers": {
    "api": {
      "type": "http",
      "url": "https://example.com/mcp",
      "headers": { "Authorization": "Bearer ${API_KEY}" }
    }
  }
}
```

SSE-only servers (`"type": "sse"`) are listed as unsupported. `mcpServers` may also sit inside `plugin.json`; if both exist, `.mcp.json` wins.

### Settings and placeholders

Every `${NAME}` in `command`, `args`, `env` values, `url`, or `headers` values becomes a setting in the plugin details. When the plugin's MCP server starts, each is resolved in order:

1. the value saved in the details;
2. an environment variable `NAME` that Coppice was started with (never names starting with `COPPICE_`, nor `DATABASE_URL` or `SECRETS_MASTER_KEY`);
3. the default in `${NAME:-default}`;
4. otherwise that MCP server fails to start with `missing setting "NAME"`.

Use a default for optional values. Leave secrets without one, so each person enters their own in the details.

### Tools

- Tool names should be short and stable. The exposed name `<plugin>__<tool>` is sanitized to letters, digits, `_`, `-`; long names are shortened with a hash.
- Write a clear `description` and `inputSchema`; that is what the agent reads.
- Mark tools that only read with `"annotations": { "readOnlyHint": true }`. Only read-only tools are offered in chat.
- Return errors as a tool result with `"isError": true` and a readable message.
- Coppice applies a per-call timeout and output size limit; keep calls quick and output small.

### Develop and test locally

1. Put your plugin in a folder and add that folder (or its parent) as a plugin directory.
2. Press **Test** in the plugin details after each change to `.mcp.json` or your MCP server's code; it restarts the plugin's servers. Press **Rescan** after adding or renaming skills or editing `plugin.json`.
3. Choose **All agents** or check that agent in the details, then run a ticket. Check **Tools & Skills** on the run.

You can also talk to a stdio server by hand:

```sh
printf '%s\n' \
  '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18"}}' \
  '{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"greet","arguments":{"name":"Ada"}}}' \
  | node examples/plugins/hello-coppice/server/index.mjs
```

### Share it

Push the plugin folder as the root of a git repository. Others install it with **Install from git** and pick up new commits with **Update**. Plugins also work unchanged in Claude Code and Cursor if they only use skills and MCP servers.

### Try a sample outside Coppice (manual checklist)

Use this once when you change the portable layout or the format-only validator. Coppice does not claim “use outside Coppice” in the builder UI until this checklist exists.

1. Take `fixtures/plugins/builder-check/pass-minimal` (skills only) or `examples/plugins/hello-coppice` (skill + MCP).
2. Install that folder in **Claude Code** or **Cursor** the same way you install any local plugin (plugin directory / marketplace path for that tool).
3. Confirm the skill appears (`hello` for pass-minimal, or `greeting-style` for hello-coppice). For hello-coppice, confirm the MCP tool starts when the host supports local stdio servers.
4. Optional: from the repo root, run `cargo test -p coppice-server portable_format` — it must pass `pass-minimal` and fail the broken goldens under `fixtures/plugins/builder-check/fail-portable-*`.
