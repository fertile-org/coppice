---
layout: ../../layouts/Docs.astro
title: Let agents use sites you're signed in to
metaTitle: Let agents use sites you're signed in to
description: "Ask an agent to open a site. When it needs a login, a sign-in card appears. Open the browser, sign in, and choose Done. The agent continues."
---

# Let agents use sites you're signed in to

Ask an agent to do something on a site: check a staging page, read a private issue, or open a doc only your team can see. Coppice uses its own browser for that, not the browser you use every day.

When the agent needs you to sign in, a sign-in card appears in the chat, or on the ticket. On the board the ticket says **Needs you · Sign in**.

1. Click **Open browser**.
2. Sign in on that site.
3. Click **Done**.

The agent continues from there. It can open the site, read the page, and take a screenshot.

<figure>
<img src="/assets/docs/sign-in-card.webp" width="1440" height="900" alt="A chat asking to open Gmail and create tickets, with a sign-in card for mail.google.com that has Open browser, Done, and Cancel.">
<figcaption>Open Gmail, sign in, then choose Done.</figcaption>
</figure>

**Cancel** stops this sign-in. The agent does not continue from it. Ask again when you want it to try.

A sign-in expires after 24 hours if you have not finished it. Ask the agent to request the sign-in again.

You can also sign in ahead of time. Open **System → Browser**, sign in, and leave the page. The next time an agent opens that site, it is already signed in. If the agent still needs you, use the card.

<figure>
<img src="/assets/docs/browser-sign-in.webp" width="1440" height="900" alt="The Browser page under System, with the Google sign-in screen for Gmail.">
<figcaption>Gmail's sign-in page, open in System → Browser.</figcaption>
</figure>

## Clicking and typing

Clicking, typing, choosing from a menu, and pressing a key stay off until you turn them on for that one agent. They only run in chat, and only on the sites you list for that agent. A ticket run can open and read a page. It cannot click or type.

To allow it, open that agent and turn on **Let this agent click and type**. Add the site. Other sites stay read-only for that agent. Adding `example.com` also covers its subdomains, such as `www.example.com`.

Posting, sending, buying, deleting, and submitting a form do not run until you approve them. The agent asks in the chat and waits.

While an agent is using the browser, you can take over and use it yourself. Its next step waits until you hand the browser back. If you don't, that step stops after five minutes.

## What stays private

The sign-in is stored in Coppice, not in Chrome, Safari, or Firefox. It stays after you restart Coppice. Clearing it here does not sign you out of your own browser, and signing out there does not clear Coppice. It also does not sign you out of Coppice itself.

Any agent on the desktop app can open and read a site you signed in to. Only an agent you have allowed can click or type, and only on the sites you listed for it. Those clicks happen in chat, not during a ticket run.

Only one browser action runs at a time. The address has to be a normal web address, `http` or `https`.

## Sign out

Open **System → Settings**. Under **Browser**, clear one site, or clear every site. That removes the sign-in from Coppice. Your own browser is left as it is.

Agents cannot use the cookies from your own browser, or open a file on your computer as if it were a web page.

The short version is in [Concepts](/docs/concepts#the-browser).
