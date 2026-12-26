---
layout: ../../layouts/Docs.astro
title: Concepts
metaTitle: "Concepts: Tickets, Agents, Chat and Review"
description: "How a Coppice ticket moves from Backlog to Done, what each agent does, how chat and knowledge work, and where you review and accept the diff."
---

# Concepts

Coppice is a board for coding work. You write a ticket. Agents plan it, build it on their own branch, and you review the change before it reaches your main branch.

Agents plan, you approve. Agents build, you review.

## How a ticket moves

A ticket is one change, such as "Add a dark mode toggle to Settings." It moves across the board as the work happens. Your own checkout stays as it is.

<figure>
<img src="/assets/docs/backlog-ticket.webp" width="1440" height="900" alt="A board with a ticket titled Add a health check to the API in Backlog, and empty Plan Review, Ready, and In Progress columns.">
<figcaption>Each ticket sits in the column that matches where the work is.</figcaption>
</figure>

**Backlog.** You write the ticket, or you approve one an agent suggested.

**Plan Review.** A PM agent writes a short plan: the approach, the steps, and how the change will be tested. If something is unclear, it asks you first. Planning does not change your code. You approve the plan, or you send it back with a comment.

<figure>
<img src="/assets/docs/plan-review.webp" width="1440" height="900" alt="A ticket titled Add a dark mode toggle to Settings in Plan Review. The proposed plan builds a switch in the Settings row and lists three steps: add the Settings toggle, use the existing theme hook, and add a settings test.">
<figcaption>The plan names the approach and the steps before any code is written.</figcaption>
</figure>

For a screen change, the plan can include layouts to compare. You pick one, and the plan updates.

<figure>
<img src="/assets/docs/design-options.webp" width="1440" height="900" alt="Design options for the dark mode toggle: A, a switch in the Settings row, marked Recommended; B, Light, Dark and System buttons, shown in a live preview; and C, theme preview cards.">
<figcaption>Compare the layouts before the agent builds one.</figcaption>
</figure>

If you already know the change, you can skip planning. The ticket then goes from Backlog to Ready.

**Ready.** The approved plan is saved on the ticket. A Technical Lead agent checks it against the code, then picks who should do the work. That agent's run starts on its own. If nobody fits, the ticket stays in Ready with a comment.

**In Progress, In Review, In QA.** One agent builds the change. Another reviews the code. A QC agent checks the result against the plan. When a browser is available, those checks can include screenshots of the screen.

**Wait for Human Review.** You read the diff next to the plan you approved. Comment on a line if something is off. Accept the work when it matches what you asked for.

<figure>
<img src="/assets/docs/diff-review.webp" width="1440" height="900" alt="Code review for the dark mode ticket. The approved plan is on the left, src/settings/ThemeToggle.tsx is the changed file, and a comment under the useState line says to use the existing theme hook.">
<figcaption>The approved plan sits next to the diff, so you can check the change against it.</figcaption>
</figure>

<figure>
<img src="/assets/docs/qa-evidence.webp" width="1440" height="900" alt="A ticket titled Add a dark mode toggle to Settings, waiting for review. QA evidence shows three checks marked met: the Settings switch, the choice staying on after a reload, and the page following that choice. Each check has a note and a screenshot.">
<figcaption>Each check, how it was checked, and a screenshot of Settings.</figcaption>
</figure>

**Done.** Accepting the work does not merge it. You merge when you are ready. What you accepted is what merges. If files conflict, Coppice leaves main untouched and lists the files.

If a ticket gets stuck, it moves to **Blocked** with a comment that says why.

## Agents

Each agent has a role, such as PM, Technical Lead, or Backend Engineer, and runs on one of the coding CLIs you already use. See [Providers](/docs/providers).

Two agents can use different models, even on the same CLI. Your PM can run on Claude Opus while your Backend Engineer runs on Claude Sonnet.

<figure>
<img src="/assets/docs/new-agent.webp" width="1440" height="900" alt="The new agent form with a name, a PM role, and a CLI chosen.">
<figcaption>Each agent has a role and runs on one of your CLIs.</figcaption>
</figure>

## Chat

Open Chat and pick an agent to talk about the code, an idea, or a ticket. The agent can see your repositories, boards, tickets, and Knowledge. It can draft a ticket or suggest a Knowledge note. Nothing is saved until you approve it.

Every CLI can chat. In a Claude Code or Kilo Code chat, the agent can still run commands on your computer.

## Everything is on the card

Comments, the plan, and each agent run stay on the ticket. Agents leave notes for each other there, so you can read what happened. Files you attach to the ticket are available to the agents too.

<figure>
<img src="/assets/docs/ticket-branch.webp" width="1440" height="900" alt="A ticket titled Add a greeting note. The Git actions panel shows its own branch and worktree folder, and the comments box is empty.">
<figcaption>The ticket keeps the branch, the comments, and the work in one place.</figcaption>
</figure>

## The browser

Coppice has its own browser, separate from the one you use every day. Sign in to a site there once. Agents can then open that site for you. Those logins stay after you restart Coppice, and they stay apart from your own browser.

<figure>
<img src="/assets/docs/browser-sign-in.webp" width="1440" height="900" alt="The Browser page under System, with the Google sign-in screen for Gmail.">
<figcaption>Sign in once in Coppice's browser. Agents can then open that site.</figcaption>
</figure>

[Let agents use sites you're signed in to](/docs/signed-in-sites) covers what they can read, when they can click, and how to sign out.

## Knowledge

Agents can save notes about the project for later tickets. A note stays pending until you approve it. Later tickets can then use it.

<figure>
<img src="/assets/docs/knowledge-pending.webp" width="1440" height="900" alt="A pending Knowledge note on the awesome-app board. The title is Settings theme controls use the existing theme hook, and Approve is on the card.">
<figcaption>The note stays pending until you approve it.</figcaption>
</figure>

To try the flow on a real ticket, start with [Getting started](/docs/getting-started).
