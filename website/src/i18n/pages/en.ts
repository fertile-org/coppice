export const locale = 'en';

/** English homepage and download copy. A locale file in this folder overrides any keys it sets. */
export const pages = {
  home: {
    title: 'Coppice: manage your coding agents from one board',
    description:
      'A desktop app for multi-agent coding. Your PM agent drafts the plan. Specialist agents build in parallel. You stay in the loop.',
    worksWith: 'Works with',
    agentsNamed: 'Claude Code, Codex, Cursor, and ',
    agentsMore: '6 more',
    h1: 'Manage your coding agents from one board',
    lede: 'A desktop app for multi-agent coding. Your PM agent drafts the plan. Specialist agents build in parallel. You stay in the loop.',
    hero: {
      stillAlt: 'Coppice board with tickets for the awesome-app repository',
      videoAlt:
        'A ticket is written, design options are compared, the plan is approved, agents build and test, and then the diff is reviewed.',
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
        title: 'Review the diff and merge',
        body: 'Specialist agents hand you one diff. You can leave a comment on any line and send it back to the agent, then merge when the change is ready.',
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
        title: 'Comment straight on the diff.',
        body: 'Leave feedback on any line in the diff and send it back to the agent, without copying it into a terminal.',
      },
      {
        title: 'The CLIs stay on your machine.',
        body: 'Coppice runs Claude Code, Codex, Cursor, and 6 more. It does not ask for or store a provider API key.',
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
  pathTitle: 'From download to your first shipped ticket.',
  pathLede: 'Use the CLI coding agents you already have. No account or cloud setup needed.',
  steps: [
    {
      sketch: 'download',
      title: '1. Download the desktop app',
      body: 'Grab the macOS .dmg or Linux .deb installer and open Coppice. Everything runs locally on your machine.',
    },
    {
      sketch: 'agents',
      title: '2. Pick your repo and agents',
      body: 'Point Coppice at a local repository and select the CLI agents already signed in on your computer, such as Claude Code, Codex, Cursor, and 6 more.',
    },
    {
      sketch: 'ticket',
      title: '3. Create a ticket and approve the plan',
      body: 'Describe what you want built. Your PM agent drafts a clear plan—and clickable UI mockups for frontend work—for you to approve before any code is written.',
    },
    {
      sketch: 'diff',
      title: '4. Review the diff and merge',
      body: "Specialist agents build and test in an isolated git worktree, then hand you one clean diff where you can leave line comments and merge when it's ready.",
    },
  ],
  boardTitle: 'On the board',
  features: [
    {
      sketch: 'models',
      title: 'Pick the model for each role',
      body: 'Use a stronger model to plan and review while a faster one writes code. Mix Claude Code, Codex, Cursor, and 6 more CLI agents on the same board.',
    },
    {
      sketch: 'mockups',
      title: 'Click through UI mockups first',
      body: 'For visual changes, the agent sketches 2–3 clickable layouts before writing code so you pick the direction up front.',
    },
    {
      sketch: 'comment',
      title: 'Comment straight on the diff',
      body: 'Leave feedback on any line in the built-in diff editor and send it right back to the agent, without copy-pasting into terminals.',
    },
    {
      sketch: 'chat',
      title: 'Chat to explore, tickets to ship',
      body: "Talk through an idea in chat first, then turn it into a ticket with its own git worktree when it's ready to build.",
    },
    {
      sketch: 'worktrees',
      title: 'Isolated worktrees for parallel work',
      body: 'Every ticket runs in its own git worktree, so multiple agents can build at the same time without stepping on your main branch.',
    },
    {
      sketch: 'local',
      title: 'Local-first and open source',
      body: 'Your code, tickets, and agent runs stay on your machine under Apache 2.0, with automatic updates on macOS and Linux.',
    },
  ],
} as const;
