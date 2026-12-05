import '@testing-library/jest-dom/vitest';
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { WikiPanel } from './WikiPanel';

const mocks = vi.hoisted(() => ({
  role: 'admin' as 'admin' | 'member',
  tree: {
    nodes: [
      {
        scope: { kind: 'global' as const },
        name: 'Global',
        children: [
          {
            kind: 'page' as const,
            path: 'style.md',
            title: 'Writing style',
            mustFollow: true,
          },
        ],
      },
    ],
  },
  page: {
    scope: { kind: 'global' as const },
    path: 'style.md',
    title: 'Writing style',
    mustFollow: true,
    description: 'tone',
    body: 'Be clear.',
  },
  upsert: vi.fn(),
  toast: { success: vi.fn(), error: vi.fn() },
}));

vi.mock('../auth/useSession', () => ({
  useSession: () => ({ user: { role: mocks.role } }),
}));

vi.mock('../../components/ToastProvider', () => ({
  useToast: () => mocks.toast,
}));

vi.mock('./useWiki', () => ({
  useWikiTree: () => ({
    data: mocks.tree,
    isLoading: false,
    isError: false,
    refetch: vi.fn(),
  }),
  useWikiPage: () => ({
    data: mocks.page,
    isLoading: false,
  }),
  useUpsertWikiPage: () => ({
    mutateAsync: mocks.upsert,
    isPending: false,
  }),
  useDeleteWikiPage: () => ({
    mutateAsync: vi.fn(),
    isPending: false,
  }),
}));

vi.mock('../../components/MarkdownEditor', () => ({
  MarkdownEditor: ({
    title,
    onTitleChange,
    value,
    onChange,
    disabled,
  }: {
    title?: string;
    onTitleChange?: (t: string) => void;
    value: string;
    onChange: (v: string) => void;
    disabled?: boolean;
  }) => (
    <div>
      <input
        aria-label="Page title"
        value={title ?? ''}
        disabled={disabled}
        onChange={(e) => onTitleChange?.(e.target.value)}
      />
      <textarea
        aria-label="Page content"
        value={value}
        disabled={disabled}
        onChange={(e) => onChange(e.target.value)}
      />
      <button type="button" aria-label="Markdown source" />
    </div>
  ),
}));

describe('WikiPanel', () => {
  afterEach(() => cleanup());

  beforeEach(() => {
    mocks.role = 'admin';
    mocks.upsert.mockReset();
    mocks.upsert.mockResolvedValue({
      ...mocks.page,
      mustFollow: false,
      title: 'Writing style',
    });
    mocks.toast.success.mockReset();
    mocks.toast.error.mockReset();
  });

  it('opens a page as one surface with inline title and MD toggle', async () => {
    render(<WikiPanel />);
    fireEvent.click(screen.getByRole('button', { name: /Writing style/i }));
    expect(await screen.findByLabelText('Page title')).toHaveValue('Writing style');
    expect(screen.getByLabelText('Page content')).toHaveValue('Be clear.');
    expect(screen.getByRole('switch', { name: 'Must follow' })).toBeChecked();
    expect(screen.getByRole('button', { name: 'Markdown source' })).toBeInTheDocument();
  });

  it('new pages start with Must follow off and round-trip the switch', async () => {
    render(<WikiPanel />);
    fireEvent.click(screen.getByRole('button', { name: 'New page in Global' }));
    const mustFollow = screen.getByRole('switch', { name: 'Must follow' });
    expect(mustFollow).not.toBeChecked();
    fireEvent.click(mustFollow);
    expect(mustFollow).toBeChecked();
    fireEvent.click(mustFollow);
    expect(mustFollow).not.toBeChecked();

    fireEvent.click(screen.getByRole('button', { name: 'Save page' }));
    await waitFor(() => {
      expect(mocks.upsert).toHaveBeenCalledWith(
        expect.objectContaining({ mustFollow: false, title: 'New page' }),
      );
    });
  });

  it('shows read-only wiki for non-admins', () => {
    mocks.role = 'member';
    render(<WikiPanel />);
    fireEvent.click(screen.getByRole('button', { name: /Writing style/i }));
    expect(screen.getByText(/Read-only/i)).toBeVisible();
    expect(screen.queryByRole('button', { name: 'Save page' })).not.toBeInTheDocument();
    expect(screen.getByLabelText('Page title')).toBeDisabled();
  });

  it('shows unreachable repo errors on that node only', () => {
    mocks.tree = {
      nodes: [
        {
          scope: { kind: 'global' },
          name: 'Global',
          children: [
            {
              kind: 'page',
              path: 'ok.md',
              title: 'OK',
              mustFollow: false,
            },
          ],
        },
        {
          scope: { kind: 'repo', repoId: 'abc123xyz789' },
          name: 'coppice-content',
          error: "The repository path isn't reachable.",
          children: [],
        },
      ],
    };
    render(<WikiPanel />);
    expect(screen.getByText(/Couldn't read coppice-content/i)).toBeVisible();
    expect(screen.getByRole('button', { name: /OK/i })).toBeVisible();
  });
});
