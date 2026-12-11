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
  <strong>A chat works for one prompt. Three agents are harder to review.</strong><br />
  You lose track of what changed. When a ticket changes what people see, click through a UI mockup before any code is written.<br />
  Comment on a line of the diff, and that comment goes back to the agent. Accept and Merge stay separate.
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
  <img src="static/marketing.gif" alt="Write a ticket, compare design options, approve the plan, let agents build and test, then comment on the diff." width="960" />
</p>

## Chat to explore, tickets to ship

Coppice is a local desktop app. Open **Chat** and talk through an idea. An agent can draft a ticket, and nothing is saved until you approve it. Use a ticket when you want an isolated git worktree, a plan, and a diff you can comment on.

Open source (Apache 2.0). It runs on your machine. No Docker and no Coppice account. The buttons above are the macOS `.dmg` and the Linux `.deb`. Windows 11 runs Coppice through WSL.

## A mockup, then the diff

### Click through a UI mockup

When the ticket changes what people see, the agent publishes two or three clickable HTML mockups and marks the one it recommends. You pick one before any code is written. The plan follows that choice.

<img src="website/public/home/design.png" alt="Design options for a Settings theme control, with three layouts and a preview of the recommended switch." width="720" />

### Comment on the diff

Comment on a line of the diff. That comment goes back to the agent on the ticket. Nothing counts as done until you accept it, and Accept and Merge stay separate. Accepting does not merge.

<img src="website/public/home/review.png" alt="Code review for a theme toggle: the approved plan, the changed file, and a comment on one line of the diff." width="720" />

## Why Coppice

- **Pick the model for each role.** Each agent has a role and its own CLI. The agent that drafts the plan and the agent that writes the code can use different models.
- **Each ticket has its own git worktree.** Parallel work stays off your main checkout. You can see which ticket is blocked and which one is waiting on you.
- **The CLIs stay on your machine.** Coppice runs Claude Code, Codex, Cursor, OpenCode, Kilo Code, GitHub Copilot, Qwen Code, Kimi Code, and Grok. See the [supported CLIs](https://getcoppice.app/docs/providers). It does not ask for or store a provider API key.

## How it works

### Approve a plan before any code

An agent reads the ticket and drafts the approach, the steps, and how the change will be checked. You approve that plan before any code is written.

<img src="website/public/home/plan.png" alt="Plan Review for a dark mode toggle. The PM agent is assigned, and the proposed plan lists the approach and the steps." width="720" />

### Build on an isolated worktree

Agents build, review, and test on the ticket's own git worktree, so parallel work stays off your main checkout.

<img src="website/public/home/build.png" alt="The board, with tickets in progress, in review, in QA, and waiting for a person." width="720" />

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
