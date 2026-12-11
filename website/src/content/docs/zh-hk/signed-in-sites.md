---
title: 讓代理使用你已登入的網站
metaTitle: "代理讀取你已登入的網站"
description: "請代理打開一個網站。需要登入時，聊天或工單上會出現登入卡片。打開瀏覽器，登入，再按 Done，代理接著做。"
---

# 讓代理使用你已登入的網站

請代理在網站上做一件事：查看預備網站、閱讀私人 issue，或打開只有團隊能看的文件。Coppice 用自己的瀏覽器做這件事，不用你日常使用的瀏覽器。

代理需要你登入時，聊天裏或工單上會出現一張登入卡片。看板上這張工單顯示 **Needs you · Sign in**。

1. 按 **Open browser**。
2. 在這個網站上登入。
3. 按 **Done**。

代理從這裏繼續。它可以打開網站、閱讀頁面並截圖。

<figure>
<img src="/assets/docs/sign-in-card.webp" width="1440" height="900" alt="一次聊天，要求打開 Gmail 並建立工單，並顯示 mail.google.com 的登入卡片，帶有 Open browser、Done 和 Cancel。">
<figcaption>打開 Gmail，登入，再按 Done。</figcaption>
</figure>

**Cancel** 會停掉這次登入。代理不會從這次登入接著做。想再試時，再請它做一次。

如果 24 小時內沒有完成，這次登入會過期。請代理再要求一次登入。

也可以預先登入。開啟 **System → Browser**，登入後離開頁面。下次代理打開這個網站時，已經處於登入狀態。如果它仍然需要你，用登入卡片。

<figure>
<img src="/assets/docs/browser-sign-in.webp" width="1440" height="900" alt="System 下的 Browser 頁面，顯示 Gmail 的 Google 登入畫面。">
<figcaption>在 System → Browser 中打開的 Gmail 登入頁。</figcaption>
</figure>

## 點擊和輸入

點擊、輸入、從選單裏選擇、按鍵，在你為這一個代理打開之前都不能用。這些操作只在聊天裏進行，而且只針對你為這個代理列出的網站。工單執行可以打開並閱讀頁面，不能點擊或輸入。

要允許的話，打開這個代理，打開 **Let this agent click and type**，再加入網站。這個代理的其他網站仍是唯讀。加入 `example.com` 也會涵蓋它的子網域，例如 `www.example.com`。

發文、送出、購買、刪除和提交表格，在你同意之前不會執行。代理在聊天裏詢問，然後等待。

代理正在使用瀏覽器時，你可以接手並自己用。它的下一步會等到你把瀏覽器交還。如果沒有交還，這一步會在五分鐘後停止。

## 哪些內容保持私密

登入儲存在 Coppice 裏，不在 Chrome、Safari 或 Firefox 裏。重新啟動 Coppice 之後仍然保留。在這裏清除不會讓你登出自己的瀏覽器，在那邊登出也不會清除 Coppice。這也不會讓你登出 Coppice 本身。

桌面應用程式上的任何代理都能打開並閱讀你已登入的網站。只有你允許的代理才能點擊或輸入，而且只在你為它列出的網站上。這些點擊發生在聊天裏，不在工單執行期間。

同一時間只進行一個瀏覽器操作。網址必須是普通網址，`http` 或 `https`。

## 登出

開啟 **System → Settings**。在 **Browser** 下清除一個網站，或清除全部網站。登入會從 Coppice 裏去掉。你自己的瀏覽器保持原樣。

代理不能使用你自己瀏覽器裏的 cookie，也不能把電腦上的檔案當作網頁打開。

簡短說明在[核心概念](/docs/concepts#the-browser)。
