---
layout: ../../layouts/Docs.astro
title: FAQ
metaTitle: "Coppice FAQ: Agents, Plans, Review, Pricing"
description: "Run Claude Code, Codex, Cursor and 6 more CLIs on one board. Approve the plan, review the diff, and keep the subscriptions you already pay for."
---

# FAQ

## Can I run several agent CLIs on one board?
Yes. Coppice runs Claude Code, Codex, Cursor, and 6 more CLIs on one board: OpenCode, Kilo Code, GitHub Copilot, Qwen Code, Kimi Code, and Grok. Several tickets can run at the same time. See [Providers](/docs/providers) for the list.

## Do parallel tickets share one checkout?
No. Each ticket gets its own git worktree, so agents work on separate branches and leave your main checkout alone. You can follow a run on the ticket while it happens.

## Can planning, coding, and review use different models?
Yes. Each agent has a role, such as PM, Technical Lead, or Backend Engineer, and runs on one CLI. You pick the model for that agent, so the agent that writes the plan and the agent that writes the code can use different CLIs or models.

## Do I approve a plan before code is written?
Yes. Press **Run agent**, and your PM agent writes a plan. The ticket waits in Plan Review until you approve that plan or ask for changes. Planning does not change the ticket's code.

## Can I skip planning for a small task?
Yes. Turn on **Skip planning** on the ticket, and it goes from Backlog straight to Ready. Use that when the change is small enough that you do not need a written plan first.

## How do I review an agent's change?
Agents build, review, and test the change on the ticket's branch. When the work is ready, you open the git diff in Coppice. You can comment on any line and send that feedback back to the agent.

## Does Accept merge the change?
No. **Accept** and **Merge…** are separate steps. After you accept, you choose when to merge. If files conflict with main, Coppice leaves main untouched and lists the conflicting files.

## Is Coppice free?
Yes. Coppice is free and open source under the Apache-2.0 license. You do not need a Coppice account or a new Coppice subscription. It uses the coding CLIs you already run, with the subscriptions or API keys those CLIs already have.

## Which platforms does Coppice run on?
Coppice is a desktop app that runs locally on your machine. Official packages are a macOS `.dmg` and a Linux `.deb`. On Windows 11, you can run the Linux build through WSL. See [Install](/docs/install).
