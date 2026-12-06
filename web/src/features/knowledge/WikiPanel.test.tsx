import '@testing-library/jest-dom/vitest';
import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { WikiPage, WikiTree } from '../../lib/schemas/wiki';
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
          {
            kind: 'page' as const,
            path: 'security.md',
            title: 'Security basics',
            mustFollow: false,
          },
        ],
      },
    ],
  } as WikiTree,
  page: {
    scope: { kind: 'global' as const },
    path: 'style.md',
    title: 'Writing style',
    mustFollow: true,
    description: 'tone',
    body: 'Be clear.',
  } as WikiPage,
  upsert: vi.fn(),
  reorder: vi.fn(),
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
  useReorderWiki: () => ({
    mutateAsync: mocks.reorder,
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
    mocks.tree = {
      nodes: [
        {
          scope: { kind: 'global' },
          name: 'Global',
          children: [
            {
              kind: 'page',
              path: 'style.md',
              title: 'Writing style',
              mustFollow: true,
            },
            {
              kind: 'page',
              path: 'security.md',
              title: 'Security basics',
              mustFollow: false,
            },
          ],
        },
      ],
    };
    mocks.upsert.mockReset();
    mocks.upsert.mockResolvedValue({
      ...mocks.page,
      mustFollow: false,
      title: 'Writing style',
    });
    mocks.reorder.mockReset();
    mocks.reorder.mockResolvedValue(undefined);
    mocks.toast.success.mockReset();
    mocks.toast.error.mockReset();
  });

  it('opens a page as one surface with inline title and MD toggle', async () => {
    render(<WikiPanel />);
    fireEvent.click(screen.getByRole('button', { name: 'Writing style, must follow' }));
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
    fireEvent.click(screen.getByRole('button', { name: 'Writing style, must follow' }));
    expect(screen.getByText(/Read-only/i)).toBeVisible();
    expect(screen.queryByRole('button', { name: 'Save page' })).not.toBeInTheDocument();
    expect(screen.getByLabelText('Page title')).toBeDisabled();
    expect(screen.queryByRole('button', { name: /Move .* up/i })).not.toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'New folder in Global' })).not.toBeInTheDocument();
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
    expect(screen.getByRole('button', { name: 'OK' })).toBeVisible();
  });

  it('reorders same-scope sibling pages via move down', async () => {
    render(<WikiPanel />);
    fireEvent.click(screen.getByRole('button', { name: 'Move Writing style down' }));
    await waitFor(() => {
      expect(mocks.reorder).toHaveBeenCalledWith({
        scope: { kind: 'global' },
        parent: '',
        orderedNames: ['security.md', 'style.md'],
      });
    });
  });

  it('creates a page under a new folder', async () => {
    render(<WikiPanel />);
    fireEvent.click(screen.getByRole('button', { name: 'New folder in Global' }));
    const dialog = screen.getByRole('dialog');
    fireEvent.change(within(dialog).getByLabelText('Folder name'), {
      target: { value: 'rules' },
    });
    fireEvent.click(within(dialog).getByRole('button', { name: 'Create folder' }));

    expect(await screen.findByLabelText('Page title')).toHaveValue('New page');
    expect(screen.getByRole('switch', { name: 'Must follow' })).not.toBeChecked();
    expect(screen.getByText('new-page.md')).toBeVisible();

    fireEvent.click(screen.getByRole('button', { name: 'Save page' }));
    await waitFor(() => {
      expect(mocks.upsert).toHaveBeenCalledWith(
        expect.objectContaining({
          path: 'rules/new-page.md',
          title: 'New page',
          mustFollow: false,
        }),
      );
    });
  });

  it('creates a page under an existing folder', async () => {
    mocks.tree = {
      nodes: [
        {
          scope: { kind: 'global' },
          name: 'Global',
          children: [
            {
              kind: 'folder',
              name: 'rules',
              children: [
                {
                  kind: 'page',
                  path: 'rules/coding.md',
                  title: 'Coding conventions',
                  mustFollow: true,
                },
              ],
            },
          ],
        },
      ],
    };
    render(<WikiPanel />);
    fireEvent.click(screen.getByRole('button', { name: 'New page in rules' }));
    expect(await screen.findByLabelText('Page title')).toHaveValue('New page');

    fireEvent.click(screen.getByRole('button', { name: 'Save page' }));
    await waitFor(() => {
      expect(mocks.upsert).toHaveBeenCalledWith(
        expect.objectContaining({ path: 'rules/new-page.md' }),
      );
    });
  });
});
