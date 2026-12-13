/** User-facing init wizard strings. Content owns this list. */

export const INIT_COPY = {
  welcomeTitle: 'Welcome to Coppice',
  welcomeIntro: 'A board where agents pick up tickets and you approve the work.',
  introSlide1Title: 'Write a ticket, an agent does the work',
  introSlide1Body:
    'Your team of agents plans, codes, reviews and tests. You approve each plan before anything is built.',
  introSlide2Title: 'Tickets move across the board',
  introSlide2Body:
    'Agents pick up work from Backlog through Done. You stay in the loop at Plan Review and when a run needs you.',
  introSlide3Title: 'Why setup?',
  introSlide3Body:
    'Agents work in your git repository and run through a CLI you already have, like Claude Code or Codex. Setup connects the two. It takes about a minute.',
  skipIntro: 'Skip intro',
  startSetup: 'Start setup',
  title: 'Set up Coppice',
  intro:
    'Pick a repository, name a board, and choose how your team runs. Nothing is created until you click Create.',
  stepOf: 'Step {current} of 3',
  repository: 'Repository',
  board: 'Board',
  team: 'Your team',
  localPath: 'Local path',
  browse: 'Browse…',
  name: 'Name',
  remoteUrl: 'Remote URL',
  remoteOptional: '(optional)',
  defaultBranch: 'Default branch',
  pathRequired: 'Enter a local path.',
  notGit: "Choose a folder that's a git repository.",
  pathMissing: 'Path missing',
  notGitRepo: 'Not a git repo',
  pathError: 'Error',
  pathReady: 'Ready',
  inspectFailed: "Couldn't read that folder.",
  boardNameRequired: 'Enter a board name.',
  teamHeading: 'Your team',
  teamReadyLine:
    '{names} are ready. Pick the CLI and model they use.',
  agentCli: 'Agent CLI',
  model: 'Model',
  teamApplies: 'Applies to every team member. You can change any of them later in Agents.',
  customizePerMember: 'Customize per member',
  sameAsTeam: 'Same as team',
  resetOverrides: 'Reset all to team setting',
  overrideChanged: '{count} changed',
  modelsLoading: "Loading {connector}'s models… You can create now; the team uses {connector}'s default model.",
  teamIdle: 'Nothing runs until you click Run agent on a ticket.',
  checking: 'Checking installed CLIs…',
  noReady: 'No agent CLI is ready yet. Fix one below, then check again.',
  noReadyLater: 'You can create the board now and pick a CLI for the team later in Agents.',
  agentClis: 'Agent CLIs',
  checkAgain: 'Check again',
  checkingAgain: 'Checking…',
  installGuide: 'How to install an agent CLI',
  loadFailed: "Couldn't load setup.",
  loading: 'Loading setup…',
  duplicateBoard: 'A board with that name already exists.',
  saveFailed: "Couldn't create the workspace. Nothing was saved.",
  back: 'Back',
  next: 'Next',
  skip: 'Skip',
  create: 'Create',
  createWithoutCli: 'Create without a CLI',
  creating: 'Creating…',
  toolsButton: 'Set up workspace',
} as const;

export function stepLabel(current: number): string {
  return INIT_COPY.stepOf.replaceAll('{current}', String(current));
}

export function teamReadyLine(names: string): string {
  return INIT_COPY.teamReadyLine.replaceAll('{names}', names);
}

export function modelsLoadingLine(connectorName: string): string {
  return INIT_COPY.modelsLoading.replaceAll('{connector}', connectorName);
}

export function overrideChangedLabel(count: number): string {
  return INIT_COPY.overrideChanged.replaceAll('{count}', String(count));
}

export function joinNames(names: string[]): string {
  if (names.length <= 1) return names[0] ?? '';
  if (names.length === 2) return `${names[0]} and ${names[1]}`;
  return `${names.slice(0, -1).join(', ')}, and ${names[names.length - 1]}`;
}
