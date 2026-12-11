---
title: 让智能体使用你已登录的网站
metaTitle: "智能体读取你已登录的网站"
description: "让智能体打开一个网站。需要登录时，聊天或工单上会出现登录卡片。打开浏览器，登录，再点 Done，智能体接着做。"
---

# 让智能体使用你已登录的网站

让智能体在网站上做一件事：查看预发页面、阅读私有 issue，或打开只有团队能看的文档。Coppice 用自己的浏览器做这件事，不用你日常使用的浏览器。

智能体需要你登录时，聊天里或工单上会出现一张登录卡片。看板上这张工单显示 **Needs you · Sign in**。

1. 点击 **Open browser**。
2. 在这个网站上登录。
3. 点击 **Done**。

智能体从这里继续。它可以打开网站、阅读页面并截图。

<figure>
<img src="/assets/docs/sign-in-card.webp" width="1440" height="900" alt="一次聊天，要求打开 Gmail 并创建工单，并显示 mail.google.com 的登录卡片，带有 Open browser、Done 和 Cancel。">
<figcaption>打开 Gmail，登录，再点 Done。</figcaption>
</figure>

**Cancel** 会停掉这次登录。智能体不会从这次登录接着做。想再试时，再让它做一次。

如果 24 小时内没有完成，这次登录会过期。让智能体再请求一次登录。

也可以提前登录。打开 **System → Browser**，登录后离开页面。下次智能体打开这个网站时，已经处于登录状态。如果它仍然需要你，用登录卡片。

<figure>
<img src="/assets/docs/browser-sign-in.webp" width="1440" height="900" alt="System 下的 Browser 页面，显示 Gmail 的 Google 登录画面。">
<figcaption>在 System → Browser 中打开的 Gmail 登录页。</figcaption>
</figure>

## 点击和输入

点击、输入、从菜单里选择、按键，在你为这一个智能体打开之前都不可用。这些操作只在聊天里进行，并且只针对你为这个智能体列出的网站。工单运行可以打开并阅读页面，不能点击或输入。

要允许的话，打开这个智能体，打开 **Let this agent click and type**，再添加网站。这个智能体的其他网站仍是只读。添加 `example.com` 也会覆盖它的子域名，例如 `www.example.com`。

发帖、发送、购买、删除和提交表单，在你同意之前不会执行。智能体在聊天里询问，然后等待。

智能体正在使用浏览器时，你可以接管并自己用。它的下一步会等到你把浏览器交还。如果没有交还，这一步会在五分钟后停止。

## 哪些内容保持私密

登录保存在 Coppice 里，不在 Chrome、Safari 或 Firefox 里。重启 Coppice 之后仍然保留。在这里清除不会让你退出自己的浏览器，在那边退出也不会清除 Coppice。这也不会让你退出 Coppice 本身。

桌面应用上的任何智能体都能打开并阅读你已登录的网站。只有你允许的智能体才能点击或输入，并且只在你为它列出的网站上。这些点击发生在聊天里，不在工单运行期间。

同一时间只进行一个浏览器操作。地址必须是普通网址，`http` 或 `https`。

## 退出登录

打开 **System → Settings**。在 **Browser** 下清除一个网站，或清除全部网站。登录会从 Coppice 里去掉。你自己的浏览器保持原样。

智能体不能使用你自己浏览器里的 cookie，也不能把电脑上的文件当作网页打开。

简短说明在[核心概念](/docs/concepts#the-browser)。
