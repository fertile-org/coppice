---
title: よくある質問
metaTitle: "Coppice のよくある質問：エージェント、計画、レビュー"
description: "Claude Code、Codex、Cursor など 9 つの CLI を 1 つのボードで動かします。計画を承認し、diff をレビューし、既存の CLI 契約をそのまま使います。"
---

# よくある質問

<a id="can-i-run-several-agent-clis-on-one-board"></a>

## 複数のエージェント CLI を 1 つのボードで動かせますか？
はい。Coppice は Claude Code、Codex、Cursor に加え、OpenCode、Kilo Code、GitHub Copilot、Qwen Code、Kimi Code、Grok の 6 つを、1 つのボードで動かします。複数のチケットを同時に実行できます。一覧は[プロバイダー](/docs/providers)を見てください。

<a id="do-parallel-tickets-share-one-checkout"></a>

## 並行するチケットは同じチェックアウトを共有しますか？
いいえ。チケットごとに専用の git worktree があるので、エージェントは別々のブランチで作業し、メインのチェックアウトには触れません。実行中の様子はチケット上で追えます。

<a id="can-planning-coding-and-review-use-different-models"></a>

## 計画、実装、レビューで別のモデルを使えますか？
はい。各エージェントには PM、Technical Lead、Backend Engineer などの役割があり、1 つの CLI で動きます。エージェントごとにモデルを選べるので、計画を書くエージェントとコードを書くエージェントで、CLI やモデルを分けられます。

<a id="do-i-approve-a-plan-before-code-is-written"></a>

## コードを書く前に、計画を承認しますか？
はい。**Run agent** を押すと、PM エージェントが計画を書きます。あなたが計画を承認するか、修正を求めるまで、チケットは Plan Review で待ちます。計画づくりでチケットのコードが変わることはありません。

<a id="can-i-skip-planning-for-a-small-task"></a>

## 小さな作業では計画を飛ばせますか？
はい。チケットの **Skip planning** をオンにすると、Backlog から直接 Ready に進みます。先に文章の計画が要らないほど変更が小さいときに使います。

<a id="how-do-i-review-an-agents-change"></a>

## エージェントの変更はどうレビューしますか？
エージェントはチケットのブランチで変更を作り、レビューし、テストします。作業が終わったら、Coppice で git diff を開きます。任意の行にコメントし、そのフィードバックをエージェントに戻せます。

<a id="does-accept-merge-the-change"></a>

## Accept すると変更はマージされますか？
いいえ。**Accept** と **Merge…** は別の操作です。承認したあと、マージするタイミングはあなたが選びます。ファイルが main と競合した場合、Coppice は main に手を付けず、競合したファイルを一覧にします。

<a id="is-coppice-free"></a>

## Coppice は無料ですか？
はい。Coppice は Apache-2.0 ライセンスの無料オープンソースです。Coppice のアカウントも、新しい Coppice の契約も要りません。すでに動かしているコーディング CLI と、その CLI が持っている契約や API キーを使います。

<a id="which-platforms-does-coppice-run-on"></a>

## Coppice はどの環境で動きますか？
Coppice は、あなたのマシン上で動くデスクトップアプリです。公式パッケージは macOS の `.dmg` と Linux の `.deb` です。Windows 11 では、WSL を通して Linux 版を動かせます。[インストール](/docs/install)を見てください。
