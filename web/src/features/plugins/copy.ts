/** User-facing plugin strings. Content owns this list. */
export const PLUGIN_DOCS_URL = 'https://getcoppice.app/docs/plugins';
export const PLUGIN_FORMAT_DOCS_URL = `${PLUGIN_DOCS_URL}#create-a-plugin`;

export const PLUGIN_COPY = {
  pageIntro: 'Give your agents new skills and tools.',
  whichAgents: 'Which agents can use it?',
  allAgents: 'All agents',
  chooseAgents: 'Choose agents',
  noAgents: 'No agents',
  oneAgent: '1 agent',
  loadingAgents: 'Loading agents…',
  noAgentsYet: 'No agents yet.',
  loadAgentsFailed: "Couldn't load agents. Try again.",
  updateAgentsFailed: "Couldn't update which agents can use it. Try again.",
  nextRun: "Changes apply from each agent's next run.",
  marketplaceTitle: 'Plugin marketplace',
  marketplaceIntro:
    'Install with one click, then enable the plugin and choose which agents can use it.',
  trustCoppice: 'Coppice',
  trustCommunity: 'Community: not reviewed by Coppice',
  marketplaceEmpty: 'No plugins match these filters.',
  marketplaceNoneYet: 'No plugins in the marketplace yet.',
  marketplaceNotInstallable: "Can't install from Coppice yet.",
  marketplaceFetching: (count: number) =>
    count === 1
      ? 'Fetching 1 source. Results appear as each one finishes.'
      : `Fetching ${count} sources. Results appear as each one finishes.`,
  marketplaceSourceFailed: (name: string) =>
    `${name} couldn’t load. Showing its last fetched plugins, if any.`,
  installed: 'Installed',
  updateAvailable: 'Update available',
  installing: 'Installing…',
  installedNotice: (name: string) =>
    `Installed ${name}. Enable it and choose which agents can use it.`,
  updatedNotice: (name: string) => `Updated ${name}. Changes apply from each agent's next run.`,
  sourcesIntro:
    'Coppice is always listed. Add a git repository with .claude-plugin/marketplace.json to list its plugins too.',
} as const;

export interface PluginSettingHelp {
  label: string;
  help: string;
  scopes?: string;
  tokenUrl?: string;
  tokenLinkLabel?: string;
}

/** Guidance for known setting keys. Unknown keys show only the raw key. */
export const PLUGIN_SETTING_HELP: Record<string, PluginSettingHelp> = {
  GITHUB_PERSONAL_ACCESS_TOKEN: {
    label: 'GitHub access token',
    help: 'Lets the github plugin read and update issues, pull requests and CI for your agents. Stored encrypted; Coppice never shows it again.',
    scopes:
      'Required: read access to Metadata, Contents, Issues, Pull requests and Actions. Add write access to Issues and Pull requests only if agents should comment or edit.',
    tokenUrl: 'https://github.com/settings/personal-access-tokens/new',
    tokenLinkLabel: 'Create a token on GitHub',
  },
  X_CONSUMER_API_KEY: {
    label: 'Composio API key',
    help: 'Consumer API key from Composio AI Clients. Stored encrypted; Coppice never shows it again. Prefer this setting over a host environment variable of the same name.',
    tokenUrl: 'https://platform.composio.dev',
    tokenLinkLabel: 'Open the Composio dashboard',
  },
};

/** Featured Composio Connect MCP preset for the Custom tab. */
export const COMPOSIO_MCP_PRESET = {
  name: 'composio',
  url: 'https://connect.composio.dev/mcp',
  headerName: 'x-consumer-api-key',
  settingKey: 'X_CONSUMER_API_KEY',
  cardTitle: 'Composio',
  cardBody:
    'Connect 500+ apps like Gmail, Slack and Linear through Composio, with your own API key.',
  connectButton: 'Connect Composio',
  dialogTitle: 'Connect Composio',
  keyLabel: 'Composio API key',
  keyHelp:
    'Copy your consumer API key from AI Clients in the Composio dashboard',
  dashboardUrl: 'https://platform.composio.dev',
} as const;

export const MCP_SERVER_COPY = {
  addTitle: 'Add MCP server',
  addBody: 'Paste a remote MCP URL. Keys are stored encrypted, never in plugin files.',
  addButton: 'Add MCP server',
  customIntro:
    'Connect a remote MCP server, install a plugin from git, or scan a folder on your computer.',
  nameHelp: 'Becomes the plugin name. Lowercase letters, numbers and dashes.',
  invalidName: 'Use lowercase letters, numbers and dashes (e.g. linear-mcp).',
  invalidUrl: 'Enter a full URL that starts with https:// or http://.',
  headerNameRequired: 'Header name is required.',
  headerValueRequired: 'Enter a value for each header.',
  keyRequired: 'Paste your Composio API key.',
  connectAndTest: 'Connect and test',
  saveAndTest: 'Save and test again',
  closeFixLater: 'Close, fix later',
  enablePlugin: 'Enable plugin',
  listingTools: (name: string) => `Listing tools from ${name}…`,
  connected: (count: number) =>
    count === 1 ? 'Connected. 1 tool found.' : `Connected. ${count} tools found.`,
  stepConnect: '1 Connect',
  stepTest: '2 Test',
  stepAgents: '3 Agents',
  whichAgents: 'Which agents can use it?',
  enabledNotice: (name: string, agents: string) =>
    agents ? `${name} is enabled for ${agents}.` : `${name} is enabled.`,
} as const;

export function missingSettingsNotice(keys: string[]): string {
  return keys.length === 1
    ? `Add ${keys[0]} in its Settings before agents can use it.`
    : `Add ${keys.join(', ')} in its Settings before agents can use it.`;
}

/** `{n} agents` for counts other than 0 and 1. */
export function pluginAgentCount(count: number): string {
  return `${count} agents`;
}

export function pluginAgentSummary(
  access: 'all' | 'explicit',
  agentCount: number,
): string {
  if (access === 'all') return PLUGIN_COPY.allAgents;
  if (agentCount === 0) return PLUGIN_COPY.noAgents;
  if (agentCount === 1) return PLUGIN_COPY.oneAgent;
  return pluginAgentCount(agentCount);
}
