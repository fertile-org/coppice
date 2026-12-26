import { useMemo } from 'react';
import { DesignDialog } from '../../../../web/src/features/designs/DesignDialog';
import { COMMENT_CHANGE_KEY, FILE_PATH, BOARD_ID, REPO_ID, STORY_ID, WORKTREE, designSet } from '../hero/fixtures';
import { BrowserSignInPreview, DocsChrome } from './DocsApp';
import { createDocsClient, installDocsEnvironment, type DocsTicketKind } from './environment';
import { CHAT_SESSION_ID } from './ids';
import { clickRowEdit, clickTab, useDocsReady } from './wait';

function scrollingAncestor(node: HTMLElement): HTMLElement | null {
  let current = node.parentElement;
  while (current) {
    const scrolls = /(auto|scroll)/.test(getComputedStyle(current).overflowY);
    if (scrolls && current.scrollHeight > current.clientHeight + 4) return current;
    current = current.parentElement;
  }
  return null;
}

function useClient(kind: DocsTicketKind, waitingQuestions = false) {
  return useMemo(() => {
    installDocsEnvironment(kind, waitingQuestions);
    return createDocsClient(kind, waitingQuestions);
  }, [kind, waitingQuestions]);
}

export function NewAgentStill() {
  const client = useClient('card');
  useDocsReady(
    'new-agent',
    () => {
      const dialog = document.querySelector('[role="dialog"]');
      const name = document.getElementById('agent-name');
      const model = document.getElementById('agent-model');
      const connector = document.getElementById('agent-connector');
      if (!(dialog && name instanceof HTMLElement && model && connector)) return false;
      const nameRect = name.getBoundingClientRect();
      return (
        nameRect.top > 24 &&
        (dialog.textContent ?? '').includes('Edit agent') &&
        (dialog.textContent ?? '').includes('Connector') &&
        (dialog.textContent ?? '').includes('Model')
      );
    },
    () => {
      if (!document.querySelector('[role="dialog"]')) {
        clickRowEdit('PM');
        return;
      }
      document.documentElement.classList.add('docs-agent-still');
      const prompt = document.getElementById('agent-system-prompt');
      if (prompt instanceof HTMLElement) prompt.style.height = '3.25rem';
      const responsibilities = document.getElementById('agent-responsibilities');
      if (responsibilities instanceof HTMLElement) responsibilities.style.height = '3.5rem';
      const dialog = document.querySelector('[role="dialog"]');
      if (dialog instanceof HTMLElement) dialog.scrollTop = 0;
    },
  );
  return <DocsChrome client={client} initialPath="/agents" />;
}

export function ModelPickerStill() {
  const client = useClient('card');
  useDocsReady(
    'model-picker',
    () =>
      Boolean(
        document.querySelector('[role="option"]') &&
          document.querySelector('[role="dialog"]') &&
          (document.body.innerText.includes('Composer 2.5') || document.body.innerText.includes('Sonnet')),
      ),
    () => {
      if (!document.querySelector('[role="dialog"]')) {
        clickRowEdit('QA');
        return;
      }
      document.documentElement.classList.add('docs-agent-still');
      const prompt = document.getElementById('agent-system-prompt');
      if (prompt instanceof HTMLElement) prompt.style.height = '2.75rem';
      const responsibilities = document.getElementById('agent-responsibilities');
      if (responsibilities instanceof HTMLElement) responsibilities.style.height = '3rem';
      const trigger = document.getElementById('agent-model');
      if (trigger instanceof HTMLElement) {
        const dialog = trigger.closest('[role="dialog"]');
        if (dialog instanceof HTMLElement) {
          const dialogRect = dialog.getBoundingClientRect();
          const nodeRect = trigger.getBoundingClientRect();
          dialog.scrollTop += nodeRect.top - dialogRect.top - 220;
        }
        if (!document.querySelector('[role="listbox"]')) trigger.click();
      }
    },
  );
  return <DocsChrome client={client} initialPath="/agents" />;
}

export function BacklogTicketStill() {
  const client = useClient('backlog');
  useDocsReady('backlog-ticket', () =>
    [...document.querySelectorAll('button')].some((node) => (node.textContent ?? '').includes('Run agent')),
  );
  return <DocsChrome client={client} initialPath={`/boards/${BOARD_ID}`} />;
}

export function PluginMarketplaceStill() {
  const client = useClient('card');
  useDocsReady(
    'plugin-marketplace',
    () =>
      Boolean(
        document.body.innerText.includes('Plugin marketplace') &&
          document.body.innerText.includes('review-checklist') &&
          document.body.innerText.includes('commit-notes'),
      ),
    () => {
      document.documentElement.classList.add('docs-marketplace-still');
      clickTab('Marketplace');
      const cards = [...document.querySelectorAll('ul.grid > li')];
      cards.forEach((card, index) => {
        if (card instanceof HTMLElement) card.style.display = index >= 4 ? 'none' : '';
      });
    },
  );
  return <DocsChrome client={client} initialPath="/settings/plugins" />;
}

export function SignInCardStill() {
  const client = useClient('card');
  useDocsReady('sign-in-card', () => Boolean(document.querySelector('[data-testid="browser-sign-in"]')));
  return <DocsChrome client={client} initialPath={`/chat/${CHAT_SESSION_ID}`} />;
}

export function BrowserSignInStill() {
  const client = useClient('card');
  useDocsReady(
    'browser-sign-in',
    () => Boolean(document.querySelector('[data-testid="browser-page"]') && document.querySelector('.docs-browser-page')),
  );
  return (
    <DocsChrome client={client} initialPath="/browser">
      <BrowserSignInPreview />
    </DocsChrome>
  );
}

export function PlanReviewStill() {
  const client = useClient('plan');
  useDocsReady(
    'plan-review',
    () => {
      const approve = [...document.querySelectorAll('button')].find((button) =>
        (button.textContent ?? '').trim().startsWith('Approve'),
      );
      if (!(approve instanceof HTMLElement) || !document.querySelector('[data-testid="pending-plan"]')) {
        return false;
      }
      const heading = [...document.querySelectorAll('h3')].find((node) =>
        (node.textContent ?? '').includes('Proposed plan'),
      );
      const tabs = document.querySelector('[aria-label="Ticket sections"]');
      if (!(heading instanceof HTMLElement) || !(tabs instanceof HTMLElement)) return false;
      const rect = approve.getBoundingClientRect();
      const headingRect = heading.getBoundingClientRect();
      const tabRect = tabs.getBoundingClientRect();
      return (
        rect.top > 120 &&
        rect.bottom <= 898 &&
        headingRect.top >= tabRect.bottom + 16 &&
        document.body.innerText.includes('Add a dark mode switch to Settings') &&
        document.body.innerText.includes('Switch in the Settings row')
      );
    },
    () => {
      document.documentElement.classList.add('docs-plan-still');
      const approve = [...document.querySelectorAll('button')].find((button) =>
        (button.textContent ?? '').trim().startsWith('Approve'),
      );
      if (!(approve instanceof HTMLElement)) return;
      const heading = [...document.querySelectorAll('h3')].find((node) =>
        (node.textContent ?? '').includes('Proposed plan'),
      );
      const tabs = document.querySelector('[aria-label="Ticket sections"]');
      if (!(heading instanceof HTMLElement) || !(tabs instanceof HTMLElement)) return;
      heading.scrollIntoView({ block: 'start' });
      const scroller = scrollingAncestor(heading);
      if (scroller) {
        // scrollIntoView parks the heading against the tab bar. Lift the
        // drawer 16px so "Proposed plan" has breathing room under Detail.
        scroller.scrollTop = Math.max(0, scroller.scrollTop - 16);
      }
      const approveRect = approve.getBoundingClientRect();
      if (approveRect.bottom > 898 && scroller) {
        scroller.scrollTop += approveRect.bottom - 898;
      }
    },
  );
  return <DocsChrome client={client} initialPath={`/boards/${BOARD_ID}?ticket=${STORY_ID}`} />;
}

export function DesignOptionsStill() {
  const client = useClient('plan');
  useDocsReady(
    'design-options',
    () =>
      document.body.innerText.includes('Switch in the Settings row') &&
      Boolean(document.querySelector('iframe')),
  );
  return (
    <DocsChrome client={client} initialPath={`/boards/${BOARD_ID}?ticket=${STORY_ID}`}>
      <DesignDialog design={designSet} scope={STORY_ID} onClose={() => {}} />
    </DocsChrome>
  );
}

export function DiffReviewStill() {
  const client = useClient('review');
  const comments = [
    {
      changeKey: COMMENT_CHANGE_KEY,
      path: FILE_PATH,
      line: 4,
      side: 'new' as const,
      body: 'Use the existing theme hook.',
    },
  ];
  useDocsReady('diff-review', () => document.body.innerText.includes('ThemeToggle'));
  return (
    <DocsChrome
      client={client}
      initialPath={`/code?repoId=${REPO_ID}&ticketId=${STORY_ID}&worktree=${encodeURIComponent(WORKTREE)}&baseBranch=main`}
      reviewComments={comments}
    />
  );
}

export function QaEvidenceStill() {
  const client = useClient('review');
  useDocsReady(
    'qa-evidence',
    () => document.body.innerText.includes('QA evidence') && document.body.innerText.includes('Settings shows a dark mode switch'),
    () => {
      const heading = [...document.querySelectorAll('h2, h3, p, span')].find((node) =>
        (node.textContent ?? '').includes('QA evidence'),
      );
      if (heading instanceof HTMLElement) heading.scrollIntoView({ block: 'start' });
      const drawer = document.querySelector('[aria-label="Ticket detail"]');
      if (drawer instanceof HTMLElement) drawer.scrollTop = Math.max(0, drawer.scrollTop - 8);
    },
  );
  return <DocsChrome client={client} initialPath={`/boards/${BOARD_ID}?ticket=${STORY_ID}`} />;
}

export function TicketCardStill() {
  const client = useClient('card');
  useDocsReady(
    'ticket-card',
    () => {
      const comment = [...document.querySelectorAll('article')].find((node) =>
        (node.textContent ?? '').includes('Keep the switch on the Settings row'),
      );
      if (!(comment instanceof HTMLElement)) return false;
      const rect = comment.getBoundingClientRect();
      return (
        rect.top > 80 &&
        rect.bottom < 860 &&
        document.body.innerText.includes('Add a dark mode switch to Settings') &&
        document.body.innerText.includes('agent/dark-mode') &&
        document.body.innerText.includes('View runs') &&
        document.body.innerText.includes('Write a comment in markdown')
      );
    },
    () => {
      document.documentElement.classList.add('docs-compact-ticket');
      const comment = [...document.querySelectorAll('article')].find((node) =>
        (node.textContent ?? '').includes('Keep the switch on the Settings row'),
      );
      if (comment instanceof HTMLElement) comment.scrollIntoView({ block: 'center' });
    },
  );
  return <DocsChrome client={client} initialPath={`/boards/${BOARD_ID}?ticket=${STORY_ID}`} />;
}

export function KnowledgeBaseStill() {
  const client = useClient('card');
  useDocsReady(
    'knowledge-base',
    () => {
      const approve = [...document.querySelectorAll('button')].find(
        (button) => (button.textContent ?? '').trim() === 'Approve',
      );
      if (!(approve instanceof HTMLElement)) return false;
      const rect = approve.getBoundingClientRect();
      return (
        document.body.innerText.includes('Settings theme controls use the existing theme hook') &&
        rect.top > 80 &&
        rect.bottom < 860
      );
    },
    () => {
      clickTab('Insights');
      const cards = [...document.querySelectorAll('article')].filter((node) =>
        (node.textContent ?? '').includes('Pending'),
      );
      cards.forEach((card, index) => {
        if (card instanceof HTMLElement && index > 0) card.style.display = 'none';
      });
      const approve = [...document.querySelectorAll('button')].find(
        (button) => (button.textContent ?? '').trim() === 'Approve',
      );
      if (approve instanceof HTMLElement) {
        approve.scrollIntoView({ block: 'nearest' });
        const rect = approve.getBoundingClientRect();
        if (rect.bottom > 852) window.scrollBy(0, rect.bottom - 852);
      }
    },
  );
  return <DocsChrome client={client} initialPath="/knowledge" />;
}
