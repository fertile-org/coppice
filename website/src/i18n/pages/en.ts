export const locale = 'en';

/** English homepage and download copy. A locale file in this folder overrides any keys it sets. */
export const pages = {
  home: {
    title: 'Coppice: review coding agents on your machine',
    description:
      'A chat works for one prompt. With three or more coding agents, you lose track of what changed. Review the mockup and the diff on your machine.',
    worksWith: 'Works with',
    h1: 'A chat works for one prompt. Three agents are harder to review.',
    lede: 'You lose track of what changed. When a ticket changes what people see, click through a UI mockup before any code is written. Comment on a line of the diff, and that comment goes back to the agent. Accept and Merge stay separate.',
    hero: {
      stillAlt: 'Coppice board with tickets for the acme-web repository',
      videoAlt:
        'Write a ticket, compare design options, approve the plan, let agents build and test, then comment on the diff.',
    },
    support:
      'Open source (Apache 2.0). It runs on your machine: a macOS .dmg, a Linux .deb, or Windows 11 through WSL. No Coppice account.',
    downloads: {
      mac: 'Download for macOS (Apple Silicon)',
      linux: 'Download for Linux (.deb)',
      docs: 'Read the docs',
    },
    howTitle: 'How it works',
    steps: [
      {
        title: 'Approve a plan before any code',
        body: 'An agent reads the ticket and drafts the approach, the steps, and how the change will be checked. You approve that plan before any code is written.',
        imageAlt:
          'Plan Review for a dark mode toggle. The PM agent is assigned, and the proposed plan lists the approach and the steps.',
      },
      {
        title: 'Click through a UI mockup',
        body: 'When the ticket changes what people see, the agent publishes two or three clickable HTML mockups and marks the one it recommends. You pick one. The plan follows that choice.',
        imageAlt:
          'Design options for a Settings theme control, with three layouts and a preview of the recommended switch.',
      },
      {
        title: 'Build on an isolated worktree',
        body: "Agents build, review, and test on the ticket's own git worktree, so parallel work stays off your main checkout. You can follow a run while it happens.",
        imageAlt: 'The board, with tickets in progress, in review, in QA, and waiting for a person.',
      },
      {
        title: 'See how it was checked',
        body: 'The ticket lists each check from the plan, how it was checked, and a screenshot of the screen. You can see whether the change looks right before you accept the work.',
        imageAlt:
          'QA evidence for a dark mode toggle. Three checks are marked met, each with a short note and a screenshot of Settings.',
      },
      {
        title: 'Comment on the diff',
        body: 'Comment on a line of the diff. That comment goes back to the agent on the ticket. Nothing counts as done until you accept it. Accept and Merge stay separate.',
        imageAlt:
          'Code review for a theme toggle: the approved plan, the changed file, and a comment on one line of the diff.',
      },
    ],
    whyTitle: 'Why Coppice',
    reasons: [
      {
        title: 'Pick the model for each role.',
        body: 'Each agent has a role and its own CLI. You pick the model for each role, so the agent that drafts the plan and the agent that writes the code can use different models.',
      },
      {
        title: 'Each ticket has its own git worktree.',
        body: 'Parallel work stays off your main checkout. You can see which ticket is blocked and which one is waiting on you.',
      },
      {
        title: 'Comments on the diff go back to the agent.',
        body: 'You comment on a line in the app. The comment is posted on the ticket for the agent. Nothing counts as done until you accept it, and Accept and Merge stay separate.',
      },
      {
        title: 'The CLIs stay on your machine.',
        body: 'Coppice runs Claude Code, Codex, Cursor, OpenCode, Kilo Code, GitHub Copilot, Qwen Code, Kimi Code, and Grok. It does not ask for or store a provider API key.',
      },
    ],
    notTitle: 'What it is not',
    notItems: [
      'Not a cloud coding service',
      'Not a Jira replacement',
      'Not “tell the agent and get the finished product”',
    ],
  },
  download: {
    title: 'Download Coppice',
    metaTitle: 'Download Coppice for macOS and Linux',
    description:
      'Download Coppice, the free, open source desktop app for multi-agent coding, for macOS and Linux. It runs on your machine without a Coppice account.',
    intro: "Coppice is free. It runs on your machine, and you don't need a Coppice account.",
    groups: [
      {
        note: 'Not sure which Mac you have? Open Apple menu → About This Mac. If it lists a Chip, choose Apple Silicon. If it lists a Processor, choose Intel.',
        rows: [
          { name: 'macOS (Apple Silicon) · arm64', label: 'Download .dmg' },
          { name: 'macOS (Intel) · x64', label: 'Download .dmg' },
        ],
      },
      {
        rows: [
          { name: 'Linux (x64) · amd64', label: 'Download .deb' },
          { name: 'Linux (ARM64)', label: 'Download .deb' },
        ],
      },
      {
        rows: [{ name: 'Windows 11 · x64 through WSL', label: 'Install through WSL' }],
      },
    ],
    checksum: {
      before: 'Check your download against ',
      sumsLabel: 'SHA256SUMS',
      between: '. See ',
      installLabel: 'Install',
      after: ' for how.',
    },
    next: {
      before: 'Next, follow the ',
      label: 'install steps',
      after: '.',
    },
  },
};

export type Pages = typeof pages;

/**
 * English-only homepage explanation. These strings are plain text.
 * HomePage renders links itself; Markdown such as **bold** is not interpreted.
 */
export const homeEntry = {
  bridgeTitle: 'Chat to explore, tickets to ship',
  bridgeBody:
    'Open Chat and talk through an idea with an agent. The agent can draft a ticket, and nothing is saved until you approve it. Use a ticket when you want an isolated git worktree, a plan, and a diff you can comment on.',
  learnBefore: 'New here? Start with ',
  learnLabel: 'Getting started',
  learnAfter: '.',
  hooksTitle: 'A mockup, then the diff',
  hooks: [
    {
      title: 'Click through a UI mockup',
      body: 'When a ticket changes what people see, the agent publishes two or three clickable HTML mockups and marks the one it recommends. You pick one before any code is written. The plan follows that choice.',
      imageAlt:
        'Design options for a Settings theme control, with three layouts and a preview of the recommended switch.',
    },
    {
      title: 'Comment on a line of the diff',
      body: 'Comment on a line. That comment goes back to the agent on the ticket. Accept when the change is right. Accepting does not merge.',
      imageAlt:
        'Code review for a theme toggle: the approved plan, the changed file, and a comment on one line of the diff.',
    },
  ],
};
