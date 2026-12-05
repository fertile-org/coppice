import '@testing-library/jest-dom/vitest';
import { render, screen } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';
import { KnowledgeCard } from './KnowledgeCard';
import { item } from './KnowledgePage.test.shared';

vi.mock('./useKnowledge', () => ({
  useApproveKnowledge: () => ({ mutateAsync: vi.fn(), isPending: false }),
  useRejectKnowledge: () => ({ mutateAsync: vi.fn(), isPending: false }),
  useSupersedeKnowledge: () => ({ mutateAsync: vi.fn(), isPending: false }),
  useMarkKnowledgeStale: () => ({ mutateAsync: vi.fn(), isPending: false }),
  useExpireKnowledge: () => ({ mutateAsync: vi.fn(), isPending: false }),
  useSimilarKnowledge: () => ({ data: { items: [] }, isLoading: false, isError: false }),
  fetchKnowledgeItem: vi.fn(),
}));

vi.mock('./KnowledgeFreshness', () => ({
  KnowledgeFreshness: () => null,
  AgentFlags: () => null,
  FlaggedByAgents: () => null,
}));

describe('KnowledgeCard Source web citations', () => {
  const noop = () => undefined;

  it('links https citations with checked date and leaves non-https as plain text', () => {
    render(
      <KnowledgeCard
        item={{
          ...item,
          webCitations: [
            {
              url: 'https://example.com/docs',
              retrievedAt: '2026-08-03T11:30:00Z',
            },
            {
              url: 'ftp://legacy.example/readme',
              retrievedAt: '2026-08-03T11:31:00Z',
            },
          ],
        }}
        canGovern={false}
        onOpenTicket={noop}
        onOpenNeighbor={noop}
        onEdit={noop}
        onSupersede={noop}
        onReject={noop}
      />,
    );

    const link = screen.getByRole('link', { name: 'https://example.com/docs' });
    expect(link).toHaveAttribute('href', 'https://example.com/docs');
    expect(link).toHaveAttribute('target', '_blank');
    expect(link).toHaveAttribute('rel', 'noreferrer');
    expect(screen.getByText('ftp://legacy.example/readme').tagName).toBe('SPAN');
    expect(screen.getByTestId('web-citations').textContent).toMatch(/checked /);
  });
});
