---
title: 常见问题
metaTitle: "Coppice 常见问题：智能体、计划、审核与价格"
description: "在一块看板上运行 Claude Code、Codex、Cursor 和另外 6 个 CLI。先批准计划，再审核 diff，并继续使用你已有的 CLI 订阅。"
---

# 常见问题

<a id="can-i-run-several-agent-clis-on-one-board"></a>

## 能在一块看板上运行多个智能体 CLI 吗？
能。Coppice 在一块看板上运行 Claude Code、Codex、Cursor，以及另外 6 个 CLI：OpenCode、Kilo Code、GitHub Copilot、Qwen Code、Kimi Code 和 Grok。多个工单可以同时运行。完整列表见[提供商](/docs/providers)。

<a id="do-parallel-tickets-share-one-checkout"></a>

## 并行工单会共用同一个检出目录吗？
不会。每个工单都有自己的 git worktree，智能体在各自的分支上工作，不会动你的主检出目录。你可以在工单上查看正在进行的运行。

<a id="can-planning-coding-and-review-use-different-models"></a>

## 规划、写代码和审核可以用不同的模型吗？
可以。每个智能体都有一个角色，比如 PM、Technical Lead 或 Backend Engineer，并运行在一个 CLI 上。你为该智能体选择模型，因此写计划的智能体和写代码的智能体可以使用不同的 CLI 或模型。

<a id="do-i-approve-a-plan-before-code-is-written"></a>

## 写代码之前，我需要先批准计划吗？
需要。点击 **Run agent** 后，PM 智能体写计划。工单停在 Plan Review，直到你批准计划或要求修改。规划不会改动工单的代码。

<a id="can-i-skip-planning-for-a-small-task"></a>

## 小任务可以跳过规划吗？
可以。在工单上打开 **Skip planning**，工单会从 Backlog 直接进入 Ready。改动足够小、不需要先写计划时，可以用这个选项。

<a id="how-do-i-review-an-agents-change"></a>

## 我怎样审核智能体的改动？
智能体在工单自己的分支上构建、审查和测试改动。工作就绪后，你在 Coppice 里打开 git diff。你可以在任意一行留下评论，并把反馈发回给智能体。

<a id="does-accept-merge-the-change"></a>

## 点 Accept 就会合并改动吗？
不会。**Accept** 和 **Merge…** 是分开的两步。接受之后，由你决定何时合并。如果文件和 main 冲突，Coppice 不会动 main，并列出冲突的文件。

<a id="is-coppice-free"></a>

## Coppice 免费吗？
免费。Coppice 免费且开源，许可证是 Apache-2.0。你不需要 Coppice 账号，也不需要新的 Coppice 订阅。它使用你已经在跑的编程 CLI，以及这些 CLI 已有的订阅或 API key。

<a id="which-platforms-does-coppice-run-on"></a>

## Coppice 能在哪些平台上运行？
Coppice 是在你电脑上本地运行的桌面应用。官方安装包是 macOS 的 `.dmg` 和 Linux 的 `.deb`。在 Windows 11 上，你可以通过 WSL 运行 Linux 版本。参见[安装](/docs/install)。
