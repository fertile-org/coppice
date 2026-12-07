---
layout: ../../layouts/Docs.astro
title: Let agents use sites you're signed in to
metaTitle: Let agents use sites you're signed in to
description: "Sign in once in Coppice's browser so agents can open those sites, read them, and take screenshots. Clicking stays off until you allow it."
---

# Let agents use sites you're signed in to

Some of the work you give an agent sits behind a login: a staging site, a private issue, a doc only your team can open. The desktop app has its own browser for that. You sign in there once. Agents can then open the site and read it. The browser you use every day is not involved.

## What an agent can do

On the desktop app, an agent can:

- Open a web address, and open the next address when it needs to follow a link
- Read the page, including a page you are signed in to
- Take a screenshot of that page
- See which of these tabs are open

A few kinds of Coppice work use that:

- Open the staging site and read whether the change you just shipped is actually there.
- Read a private issue or an internal doc, then draft the ticket or the plan from what it says.
- Screenshot a signed-in page after a deploy, so you can check the change.

Clicking, typing, choosing from a menu, and pressing a key stay off until you turn them on for that one agent. They only run in chat, and only on the sites you list for that agent. A ticket run can open and read a page. It cannot click or type.

Posting, sending, buying, deleting, and submitting a form do not run until you approve them. The agent asks in the chat and waits.

While an agent is using the browser, you can take over and use it yourself. Its next step waits until you hand the browser back. If you don't, that step stops after five minutes.

## Set it up

1. Open **System**, then **Browser**.
2. Type the site's address and sign in, the same way you would in any browser.
3. Leave the page. The sign-in stays.

The next time an agent opens that site, it is already signed in.

To let one agent click and type, open that agent and turn on **Let this agent click and type**. Add the site. Other sites stay read-only for that agent. Adding `example.com` also covers its subdomains, such as `www.example.com`.

## What stays private

The sign-in is stored in Coppice, not in Chrome, Safari, or Firefox. It stays after you restart Coppice. Clearing it here does not sign you out of your own browser, and signing out there does not clear Coppice. It also does not sign you out of Coppice itself.

Any agent on the desktop app can open and read a site you signed in to. Only an agent you have allowed can click or type, and only on the sites you listed for it. Those clicks happen in chat, not during a ticket run.

Only one browser action runs at a time. The address has to be a normal web address, `http` or `https`.

## Sign out, and what agents cannot do

Open **System → Settings**. Under **Browser**, clear one site, or clear every site. That removes the sign-in from Coppice. Your own browser is left as it is.

Agents cannot:

- Use the cookies from your own browser
- Click or type unless you turn that on for them, and then only on the sites you list
- Post, send, buy, delete, or submit a form until you approve it
- Open a file on your computer as if it were a web page

The short version is in [Concepts](/docs/concepts#the-browser).
