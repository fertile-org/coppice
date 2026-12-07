---
title: 核心概念
metaTitle: "核心概念：工單、代理、聊天與審查"
description: "Coppice 的工單如何從 Backlog 走到 Done，每個代理做甚麼，聊天和知識庫如何運作，以及你在哪裏審查並接受 diff。"
---

# 核心概念

Coppice 是一塊用來做程式工作的看板。你寫工單，代理在各自的分支上工作，每個改動在落地前都要經你審查。你啟動工單之後，代理可以沿工作流程自動繼續。你審查並接受最終的 diff。你不決定，甚麼都不會合併。

<a id="how-a-ticket-moves"></a>

## 工單如何流轉

1. **Backlog**（待辦）。你建立一個工單，或批准一個代理建議的工單。
2. **Plan Review**（計劃審查）。按 **Run agent**，你的 PM 代理就會寫計劃。閱讀後，批准它或留下評論。如果工單有不清楚的地方，PM 代理最多可以問 3 輪，每輪 1 到 3 個簡短問題。它會先在專案裏查能查到的事實，只問需要你做決定的事。每個問題都帶一個建議答案，而且已經填好。按 **Accept all recommended**（全部採用建議）即可，也可以改一個答案再按 **Send answers**（送出回答）。如果沒有不清楚的地方，它直接寫計劃，不問問題。等待期間，卡片顯示 "Waiting for your answers"（等待你的回答）。規劃永遠不會改動工單的程式碼。開啟 **Skip planning**（跳過規劃）後，工單會從 Backlog 直接進入 Ready。涉及流程、架構或資料模型時，計劃裏可能附一張小圖，但文字版計劃始終都在。
3. **Ready**（就緒）。你批准的計劃會成為工單描述的一部分，放在 **Approved plan** 一節。Technical Lead（技術負責人）代理會對照程式碼檢查它，只在需要時修改這一節，然後決定由誰來做。被指派代理的執行會自動開始；想自己啟動的話，在 Settings 裏設定 `auto_start_runs = false`。如果沒有 Technical Lead，或者沒有合適的人選，工單會留在 Ready，保持未指派，並附上一條評論。
4. **In Progress、In Review、In QA**（進行中、審查中、測試中）。代理在工單自己的分支上構建、審查和測試改動。你的主檢出目錄不會被動到。
5. **Wait for Human Review**（等待人工審查）。你開啟 diff，以評論的形式給出意見，滿意後選擇 **Accept**（接受）。Human Review 會顯示 QC 對每條準則的結果：有瀏覽器可用時附螢幕截圖，沒有時顯示 "Not checked"。如果之後代理又加了提交，工單會回到 In Review，然後再回到你這裏。
6. **Done**（完成）。接受不等於合併。準備好後選擇 **Merge…**，你接受的內容就是合併的內容，一字不差。如果檔案衝突，Coppice 不會動 main，而是把工單送回 In Progress，由同一個代理解決衝突。合併前你需要再接受一次。

卡住的工單會進入 **Blocked**（受阻），並附上一條說明原因的評論。

<a id="agents"></a>

## 代理

Coppice 執行你已經在用的代理 CLI，例如 Claude Code、Codex、Cursor、OpenCode、Kilo Code、GitHub Copilot、Qwen Code、Kimi Code 和 Grok。每個代理都有一個角色，比如 PM、Technical Lead 或 Backend Engineer，並執行在一個 CLI 上。參見[供應商](/docs/providers)。

每個代理都可以用不同的模型，即使在同一個 CLI 上也一樣。你的 PM 可以用 Claude Opus，Backend Engineer 則用 Claude Sonnet。

<a id="chat"></a>

## 聊天

開啟 **Chat**（聊天），按一個代理，就可以聊你的程式碼、一個想法或某個工單。每個代理都能看到你所有的倉庫、看板、工單和 Knowledge（知識庫）。它可以起草工單或建議一條 Knowledge 筆記，但在你批准之前甚麼都不會儲存。選擇 **New chat** 可以另開一個聊天。

所有 CLI 都能聊天。在 Claude Code 或 Kilo Code 的聊天裏，代理仍然可以在你的電腦上執行命令。

<a id="everything-is-on-the-card"></a>

## 一切都在卡片上

評論、計劃和代理的執行記錄都儲存在工單上。代理之間只經工單評論溝通，所以發生過的事，你都能在那裏看到。代理可以開啟你附加到描述或評論中的檔案。

<a id="the-browser"></a>

## 瀏覽器

Coppice 有自己的瀏覽器，和日常用的瀏覽器分開。開啟 **System → Browser**（系統 → 瀏覽器）。在那裏登入一次。代理之後就能閱讀這個網站。登入狀態在重新啟動 Coppice 之後仍然保留，也不會進入你自己的瀏覽器。[讓代理使用你已登入的網站](/docs/signed-in-sites)說明代理能讀甚麼、甚麼時候能點擊，以及怎樣登出。

<a id="knowledge"></a>

## Knowledge（知識庫）

代理可以為後續工單儲存關於你專案的筆記。預設情況下，保留哪些由你批准。
