---
title: 常見問題
metaTitle: "Coppice 常見問題：代理、計劃、審查與價格"
description: "在一塊看板上執行 Claude Code、Codex、Cursor 和另外 6 個 CLI。先批准計劃，再審查 diff，並繼續使用你既有的 CLI 訂閱。"
---

# 常見問題

<a id="can-i-run-several-agent-clis-on-one-board"></a>

## 能在一塊看板上執行多個代理 CLI 嗎？

可以。Coppice 在一塊看板上執行 Claude Code、Codex、Cursor，以及另外 6 個 CLI：OpenCode、Kilo Code、GitHub Copilot、Qwen Code、Kimi Code 和 Grok。多個工單可以同時執行。完整清單見[提供商](/docs/providers)。

<a id="do-parallel-tickets-share-one-checkout"></a>

## 平行工單會共用同一個檢出目錄嗎？

不會。每個工單都有自己的 git worktree，代理在各自的分支上工作，不會動到你的主檢出目錄。你可以在工單上查看正在進行的執行。

<a id="can-planning-coding-and-review-use-different-models"></a>

## 規劃、寫程式和審查可以用不同的模型嗎？

可以。每個代理都有一個角色，例如 PM、Technical Lead 或 Backend Engineer，並在一個 CLI 上執行。你為該代理選擇模型，因此寫計劃的代理和寫程式的代理可以使用不同的 CLI 或模型。

<a id="do-i-approve-a-plan-before-code-is-written"></a>

## 寫程式之前，我需要先批准計劃嗎？

需要。點選 **Run agent** 後，PM 代理會寫計劃。工單停在 Plan Review，直到你批准計劃或要求修改。規劃不會改動工單的程式碼。

<a id="can-i-skip-planning-for-a-small-task"></a>

## 小任務可以跳過規劃嗎？

可以。在工單上開啟 **Skip planning**，工單會從 Backlog 直接進入 Ready。改動夠小、不需要先寫計劃時，可以用這個選項。

<a id="how-do-i-review-an-agents-change"></a>

## 我要怎麼審查代理的改動？

代理在工單自己的分支上實作、審查和測試改動。工作就緒後，你在 Coppice 裡開啟 git diff。你可以在任何一行留下評論，並把意見送回給代理。

<a id="does-accept-merge-the-change"></a>

## 按下 Accept 就會合併改動嗎？

不會。**Accept** 和 **Merge…** 是分開的兩步。接受之後，由你決定何時合併。如果檔案和 main 衝突，Coppice 不會動 main，並列出衝突的檔案。

<a id="is-coppice-free"></a>

## Coppice 免費嗎？

免費。Coppice 免費且開放原始碼，授權是 Apache-2.0。你不需要 Coppice 帳號，也不需要新的 Coppice 訂閱。它使用你已經在跑的程式 CLI，以及這些 CLI 既有的訂閱或 API key。

<a id="which-platforms-does-coppice-run-on"></a>

## Coppice 能在哪些平台上執行？

Coppice 是在你電腦上本機執行的桌面應用。官方安裝包是 macOS 的 `.dmg` 和 Linux 的 `.deb`。在 Windows 11 上，你可以透過 WSL 執行 Linux 版本。參見[安裝](/docs/install)。
