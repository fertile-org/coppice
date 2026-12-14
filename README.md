<p align="center">
  <a href="README.md">English</a> ·
  <a href="README.vi.md">Tiếng Việt</a> ·
  <a href="README.zh-CN.md">简体中文</a> ·
  <a href="README.zh-TW.md">繁體中文（台灣）</a> ·
  <a href="README.zh-HK.md">繁體中文（香港）</a> ·
  <a href="README.ja.md">日本語</a> ·
  <a href="README.fr.md">Français</a>
</p>

<p align="center">
  <img src="website/public/logo.svg" alt="" width="72" />
</p>

<h1 align="center">Coppice</h1>

<p align="center">
  <strong>Manage your coding agents from one board</strong><br />
  A desktop app for multi-agent coding. Your PM agent drafts the plan. Specialist agents build in parallel. You stay in the loop.
</p>

<p align="center">
  <a href="https://github.com/fertile-org/coppice/releases/latest/download/Coppice-mac-arm64.dmg"><strong>Download for macOS (Apple Silicon)</strong></a> ·
  <a href="https://github.com/fertile-org/coppice/releases/latest/download/Coppice-linux-amd64.deb"><strong>Download for Linux (.deb)</strong></a> ·
  <a href="https://getcoppice.app/download">Other downloads</a> ·
  <a href="https://getcoppice.app/docs">Docs</a>
</p>

<p align="center">
  <a href="https://github.com/fertile-org/coppice/releases"><img src="https://img.shields.io/github/v/release/fertile-org/coppice?include_prereleases&label=beta" alt="Latest release" /></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-Apache%202.0-blue" alt="Apache 2.0 license" /></a>
  <img src="https://img.shields.io/badge/platform-macOS%20%7C%20Linux%20%7C%20Windows%20(WSL)-lightgrey" alt="macOS, Linux and Windows through WSL" />
</p>

<p align="center">
  <img src="static/marketing.gif" alt="A ticket is written, design options are compared, the plan is approved, agents build and test, and then the diff is reviewed." width="960" />
</p>

## From download to your first shipped ticket

Use the CLI coding agents you already have. No account or cloud setup needed. The buttons above are the macOS `.dmg` and the Linux `.deb`. Windows 11 runs Coppice through WSL.

### 1. Download the desktop app

Grab the macOS `.dmg` or Linux `.deb` installer and open Coppice. Everything runs locally on your machine.

### 2. Pick your repo and agents

Point Coppice at a local repository and select the CLI agents already signed in on your computer, such as Claude Code, Codex, Cursor, and [6 more](https://getcoppice.app/docs/providers).

### 3. Create a ticket and approve the plan

Describe what you want built. Your PM agent drafts a clear plan—and clickable UI mockups for frontend work—for you to approve before any code is written.

<img src="website/public/home/design.png" alt="Design options for a Settings theme control, with three layouts and a preview of the recommended switch." width="720" />

### 4. Review the diff and merge

Specialist agents build and test in an isolated git worktree, then hand you one clean diff where you can leave line comments and merge when it's ready.

<img src="website/public/home/review.png" alt="Code review for a theme toggle: the approved plan, the changed file, and a comment on one line of the diff." width="720" />

## On the board

- **Pick the model for each role.** Use a stronger model to plan and review while a faster one writes code. Mix Claude Code, Codex, Cursor, and [6 more](https://getcoppice.app/docs/providers) CLI agents on the same board.
- **Click through UI mockups first.** For visual changes, the agent sketches 2–3 clickable layouts before writing code so you pick the direction up front.
- **Comment straight on the diff.** Leave feedback on any line in the built-in diff editor and send it right back to the agent, without copy-pasting into terminals.
- **Chat to explore, tickets to ship.** Talk through an idea in chat first, then turn it into a ticket with its own git worktree when it's ready to build.
- **Isolated worktrees for parallel work.** Every ticket runs in its own git worktree, so multiple agents can build at the same time without stepping on your main branch.
- **Local-first and open source.** Your code, tickets, and agent runs stay on your machine under Apache 2.0, with automatic updates on macOS and Linux. See the [supported CLIs](https://getcoppice.app/docs/providers).

## What else is inside

- **Everything is on the card.** Comments, plans, and agent runs live on the ticket. Agents talk to each other only through ticket comments. If it happened, you can read it there.
- **Knowledge.** Agents save notes about your project for later tickets. By default, you approve what they keep.
- **Plugins.** Give agents skills and MCP tools. Install a plugin from git or a folder, then choose which agents can use it.
- **Automatic updates.** The Linux app updates through apt, and the macOS app updates itself.

## What it is not

- Not a cloud coding service
- Not a Jira replacement
- Not "tell the agent and get the finished product"

## Get started

1. [Download Coppice](https://getcoppice.app/download): a `.dmg` for macOS (Apple Silicon or Intel), a `.deb` for Linux (`amd64` or `arm64`), or Windows 11 through WSL.
2. Follow the [install steps](https://getcoppice.app/docs/install).
3. Read [Getting started](https://getcoppice.app/docs/getting-started) to set up your first agent and ticket.

**Beta.** Coppice is in beta. Please [open an issue](https://github.com/fertile-org/coppice/issues) when something breaks or feels wrong.

## Contributors

Docker Compose is how contributors and CI run the stack. Start with [AGENTS.md](AGENTS.md) and [docs/development.md](docs/development.md). The roadmap is [docs/milestones/README.md](docs/milestones/README.md). The product docs are the site in [`website/`](website/).

## License

Coppice is open source under the [Apache 2.0 license](LICENSE).
