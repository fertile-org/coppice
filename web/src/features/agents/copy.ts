/** User-facing agent strings. Content owns this list. */
export const AGENT_COPY = {
  skillsHeading: 'Skills',
  skillsHint: '(plugins this agent can use)',
  thinkingLevelLabel: 'Thinking level',
  thinkingLevelNames: { low: 'Low', medium: 'Medium', high: 'High', max: 'Max' },
  /** Agents table, after the model: `{level}` is the stored level. */
  thinkingLevelInTable: '{level} thinking',
  browserActionsHeading: 'Browser actions',
  browserActionsToggle: 'Let this agent click and type',
  browserActionsHintOn:
    'Only on the sites below. Other sites stay read-only. Posting, sending, buying or deleting always asks you first.',
  browserActionsHintOff: 'Off. The agent can open and read pages but cannot click or type.',
  browserSitePlaceholder: 'example.com',
  browserSiteAdd: 'Add site',
  browserSiteSubdomains: 'Subdomains count: adding x.com covers www.x.com too.',
  browserSiteRemove: 'Remove {host}',
} as const;
