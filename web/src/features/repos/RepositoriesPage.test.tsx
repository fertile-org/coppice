import '@testing-library/jest-dom/vitest';
import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { MemoryRouter } from 'react-router-dom';
import { ConfirmProvider } from '../../components/ui/confirm-dialog';
import type { Repo } from '../../lib/schemas/repo';
import { RepositoriesPage } from './RepositoriesPage';
import type { DefaultBranchSyncStatus } from './useRepos';

const mocks = vi.hoisted(() => ({
  role: 'admin' as 'admin' | 'member',
  repos: [] as Repo[],
  syncStatus: undefined as DefaultBranchSyncStatus | undefined,
  syncLoading: false,
  syncEnabledCalls: [] as Array<{ repoId: string; enabled: boolean }>,
  create: vi.fn(),
  update: vi.fn(),
  remove: vi.fn(),
  verify: vi.fn(),
  setToken: vi.fn(),
  clearToken: vi.fn(),
  fetch: vi.fn(),
  pull: vi.fn(),
  push: vi.fn(),
  sync: vi.fn(),
}));

const sampleRepo: Repo = {
  id: '00000000-0000-4000-8000-000000000001',
  name: 'coppice',
  localPath: '/repos/coppice',
  remoteUrl: 'https://github.com/org/coppice.git',
  defaultBranch: 'main',
  verificationStatus: 'ready',
  verificationError: null,
  lastVerifiedAt: '2026-09-04T00:00:00Z',
  forgeTokenConfigured: true,
  mergeAfterAccept: false,
  pushAfterMerge: false,
  createdAt: '2026-09-04T00:00:00Z',
  updatedAt: '2026-09-04T00:00:00Z',
};

function baseSyncStatus(
  overrides: Partial<DefaultBranchSyncStatus> = {},
): DefaultBranchSyncStatus {
  return {
    defaultBranch: 'main',
    localSha: 'aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa',
    remoteSha: 'bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb',
    aheadCount: 0,
    behindCount: 2,
    workingTreeClean: true,
    pushEnabled: true,
    forgeTokenConfigured: true,
    canFetch: true,
    canPush: false,
    canPull: true,
    fetchDisabledReason: null,
    pushDisabledReason: 'Local default branch is not ahead of remote',
    pullDisabledReason: null,
    ...overrides,
  };
}

function mutation(mutateAsync: ReturnType<typeof vi.fn>) {
  return { mutateAsync, isPending: false };
}

vi.mock('../auth/useSession', () => ({
  useSession: () => ({
    user: { role: mocks.role },
    loading: false,
  }),
}));

vi.mock('./useRepos', () => ({
  useRepos: () => ({
    data: mocks.repos,
    isLoading: false,
    isError: false,
    refetch: vi.fn(),
  }),
  useCreateRepo: () => mutation(mocks.create),
  useUpdateRepo: () => mutation(mocks.update),
  useDeleteRepo: () => mutation(mocks.remove),
  useVerifyRepo: () => mutation(mocks.verify),
  useInspectRepoPath: () => mutation(vi.fn()),
  useSetForgeToken: () => mutation(mocks.setToken),
  useDefaultBranchSync: (repoId: string, enabled: boolean) => {
    mocks.syncEnabledCalls.push({ repoId, enabled });
    return {
      data: enabled && !mocks.syncLoading ? mocks.syncStatus : undefined,
      isLoading: enabled && mocks.syncLoading,
    };
  },
  useFetchDefaultBranch: () => mutation(mocks.fetch),
  usePushDefaultBranch: () => mutation(mocks.push),
  usePullDefaultBranch: () => mutation(mocks.pull),
  useSyncDefaultBranch: () => mutation(mocks.sync),
}));

vi.mock('./useWorktrees', () => ({
  useWorktrees: () => ({
    data: [],
    isLoading: false,
    isError: false,
    refetch: vi.fn(),
  }),
  useRemoveWorktrees: () => mutation(vi.fn()),
}));

vi.mock('../../components/ToastProvider', () => ({
  useToast: () => ({ success: vi.fn(), error: vi.fn() }),
}));

function renderPage(initialEntry = '/') {
  return render(
    <MemoryRouter initialEntries={[initialEntry]}>
      <ConfirmProvider>
        <RepositoriesPage />
      </ConfirmProvider>
    </MemoryRouter>,
  );
}

function openEditDrawer() {
  fireEvent.click(screen.getByLabelText('Open coppice details'));
}

describe('RepositoriesPage', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    mocks.role = 'admin';
    mocks.repos = [sampleRepo];
    mocks.syncStatus = baseSyncStatus();
    mocks.syncLoading = false;
    mocks.syncEnabledCalls = [];
    mocks.create.mockResolvedValue(sampleRepo);
    mocks.update.mockResolvedValue(sampleRepo);
    mocks.remove.mockResolvedValue(undefined);
    mocks.verify.mockResolvedValue(sampleRepo);
    mocks.setToken.mockResolvedValue(sampleRepo);
    mocks.clearToken.mockResolvedValue(sampleRepo);
    mocks.fetch.mockResolvedValue(baseSyncStatus({ canPull: true }));
    mocks.pull.mockResolvedValue({
      defaultBranch: 'main',
      message: 'Pulled main',
      status: baseSyncStatus({ aheadCount: 0, behindCount: 0, canPull: false }),
    });
    mocks.push.mockResolvedValue(undefined);
    mocks.sync.mockResolvedValue({
      action: 'pulled',
      defaultBranch: 'main',
      message: 'Default branch pulled',
      status: baseSyncStatus({ aheadCount: 0, behindCount: 0, canPull: false }),
    });
  });

  it('offers Add repository from an empty list for admins only', () => {
    mocks.repos = [];
    const admin = renderPage();

    expect(screen.getByText('No repositories yet')).toBeVisible();
    expect(
      screen.getByText('Add a local git checkout so agents can work in worktrees.'),
    ).toBeVisible();
    expect(screen.getAllByRole('button', { name: 'Add repository' })).toHaveLength(2);
    admin.unmount();

    mocks.role = 'member';
    renderPage();
    expect(screen.getByText('No repositories registered yet.')).toBeVisible();
    expect(
      screen.queryByRole('button', { name: 'Add repository' }),
    ).not.toBeInTheDocument();
  });

  it('opens a create drawer from Add repository and closes on Escape and backdrop', async () => {
    renderPage();

    fireEvent.click(screen.getByRole('button', { name: 'Add repository' }));

    const dialog = screen.getByRole('dialog', { name: 'Add repository' });
    expect(dialog).toBeVisible();
    expect(within(dialog).getByLabelText('Name')).toBeVisible();
    expect(within(dialog).getByLabelText('Local path')).toBeVisible();
    expect(
      within(dialog).getByRole('button', { name: 'Add repository' }),
    ).toBeVisible();

    fireEvent.keyDown(document, { key: 'Escape' });
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: 'Add repository' }));
    expect(screen.getByRole('dialog', { name: 'Add repository' })).toBeVisible();

    const backdrop = screen.getByTestId('repo-drawer-backdrop');
    await waitFor(() => {
      fireEvent.pointerDown(backdrop);
      expect(screen.queryByRole('dialog')).not.toBeInTheDocument();
    });
  });

  it('opens the edit drawer on the GitHub token field from the sign-in link', async () => {
    renderPage(`/settings/repositories?edit=${sampleRepo.id}&focus=token`);

    const dialog = await screen.findByRole('dialog', { name: 'Edit repository' });
    const field = within(dialog).getByLabelText('GitHub token');
    expect(field).toBeVisible();
    await waitFor(() => expect(field).toHaveFocus());
  });

  it('opens an edit drawer with verify, remove, sync, and token controls', () => {
    renderPage();

    openEditDrawer();

    const dialog = screen.getByRole('dialog', { name: 'Edit repository' });
    expect(dialog).toBeVisible();
    expect(within(dialog).getByDisplayValue('coppice')).toBeVisible();
    expect(within(dialog).getByDisplayValue('/repos/coppice')).toBeVisible();
    expect(within(dialog).getByLabelText('GitHub token')).toBeVisible();
    expect(
      within(dialog).getByRole('button', { name: 'Save token' }),
    ).toBeVisible();
    expect(within(dialog).getByRole('button', { name: 'Verify' })).toBeVisible();
    expect(within(dialog).getByRole('button', { name: 'Remove' })).toBeVisible();
    expect(within(dialog).getByTestId('default-branch-sync')).toBeVisible();
    expect(within(dialog).queryByRole('combobox')).not.toBeInTheDocument();
  });

  it('asks for a forge token again only after import marks it', () => {
    mocks.repos = [{ ...sampleRepo, forgeTokenNeedsReentry: true }];
    renderPage();

    openEditDrawer();

    const dialog = screen.getByRole('dialog', { name: 'Edit repository' });
    const field = within(dialog).getByLabelText('GitHub token');
    expect(field).toHaveAttribute(
      'placeholder',
      "Paste this token again. Backups don't include saved tokens.",
    );
    expect(
      within(dialog).getByRole('button', { name: 'Save token' }),
    ).toBeVisible();
  });

  it('hides admin controls for non-admins but keeps View code', () => {
    mocks.role = 'member';
    renderPage();

    expect(screen.getByText('coppice')).toBeVisible();
    expect(screen.getByRole('button', { name: 'View code' })).toBeVisible();
    expect(
      screen.queryByRole('button', { name: 'Add repository' }),
    ).not.toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Edit' })).not.toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Sync' })).not.toBeInTheDocument();
    expect(screen.queryByTestId('repo-git-status')).not.toBeInTheDocument();
    expect(screen.queryByLabelText('Open coppice details')).not.toBeInTheDocument();
    expect(screen.queryByText('Clean working tree')).not.toBeInTheDocument();
    expect(screen.queryByText('working tree dirty')).not.toBeInTheDocument();
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument();
    expect(screen.queryByLabelText('Token')).not.toBeInTheDocument();
    expect(
      screen.queryByRole('button', { name: 'Verify' }),
    ).not.toBeInTheDocument();
    expect(
      screen.queryByRole('button', { name: 'Remove' }),
    ).not.toBeInTheDocument();
    expect(mocks.syncEnabledCalls.every((c) => !c.enabled)).toBe(true);
  });

  it('enables Sync when clean and disables it when dirty', () => {
    const clean = renderPage();
    expect(screen.getByRole('button', { name: 'Sync' })).toBeEnabled();
    expect(screen.getByRole('button', { name: 'Sync' })).toHaveAttribute(
      'title',
      'Fetch remote, then pull when behind or push when ahead',
    );
    clean.unmount();

    mocks.syncStatus = baseSyncStatus({
      workingTreeClean: false,
      canFetch: true,
      canPull: false,
    });
    renderPage();
    const sync = screen.getByRole('button', { name: 'Sync' });
    expect(sync).toBeDisabled();
    expect(sync).toHaveAttribute('title', 'Working tree is dirty');
  });

  it('shows branch, sync, and working-tree chips for a clean tree', () => {
    mocks.syncStatus = baseSyncStatus({
      localSha: 'a1b2c3d4e5f6789012345678901234567890abcd',
      aheadCount: 0,
      behindCount: 0,
      workingTreeClean: true,
    });
    renderPage();

    const git = screen.getByTestId('repo-git-status');
    expect(within(git).getByText('main · a1b2c3d')).toBeVisible();
    expect(within(git).getByText('in sync with remote')).toBeVisible();
    expect(within(git).getByText('Clean working tree')).toBeVisible();
  });

  it('shows branch, sync, and working-tree chips for a dirty tree', () => {
    mocks.syncStatus = baseSyncStatus({
      aheadCount: 2,
      behindCount: 1,
      workingTreeClean: false,
    });
    renderPage();

    const git = screen.getByTestId('repo-git-status');
    expect(within(git).getByText('main · aaaaaaa')).toBeVisible();
    expect(within(git).getByText('ahead 2, behind 1')).toBeVisible();
    expect(within(git).getByText('working tree dirty')).toBeVisible();
  });

  it('shows the branch alone when the local SHA is missing', () => {
    mocks.syncStatus = baseSyncStatus({
      localSha: null,
      aheadCount: 0,
      behindCount: 0,
    });
    renderPage();

    const git = screen.getByTestId('repo-git-status');
    expect(within(git).getByText('main')).toBeVisible();
    expect(within(git).queryByText(/main ·/)).not.toBeInTheDocument();
  });

  it('shows a git status skeleton while sync status loads', () => {
    mocks.syncLoading = true;
    renderPage();

    expect(screen.getByText('Checking git status…')).toBeVisible();
    expect(screen.getByRole('button', { name: 'Sync' })).toHaveAttribute(
      'title',
      'Checking git status…',
    );
    expect(screen.queryByTestId('repo-git-status')).not.toBeInTheDocument();
  });

  it('shows a verification error in the git row when the repo is not ready', () => {
    mocks.repos = [
      {
        ...sampleRepo,
        verificationStatus: 'path_missing',
        verificationError: 'Folder not found',
      },
    ];
    renderPage();

    expect(screen.getByText('Folder not found')).toHaveAttribute(
      'title',
      'Folder not found',
    );
    expect(screen.queryByTestId('repo-git-status')).not.toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Sync' })).toHaveAttribute(
      'title',
      'Repository is not ready',
    );
    expect(mocks.syncEnabledCalls.every((call) => !call.enabled)).toBe(true);
  });

  it('opens the edit drawer from the card, not from Sync or View code', () => {
    const open = vi.spyOn(window, 'open').mockImplementation(() => null);
    renderPage();

    expect(screen.queryByRole('button', { name: 'Edit' })).not.toBeInTheDocument();
    const sync = screen.getByRole('button', { name: 'Sync' });
    const view = screen.getByRole('button', { name: 'View code' });
    for (const button of [sync, view]) {
      expect(button.className).toContain('px-2.5');
      expect(button.className).toContain('text-xs');
      expect(button.className).toContain('w-full');
      expect(button.className).not.toContain('py-2');
      expect(button.className).not.toContain('py-1.5');
    }
    expect(sync.parentElement?.className).toContain('md:grid-cols-2');
    expect(sync.parentElement?.className).toContain('grid-cols-1');

    fireEvent.click(sync);
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument();
    fireEvent.keyDown(sync, { key: ' ' });
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument();

    fireEvent.click(view);
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument();
    expect(open).toHaveBeenCalledWith(
      `/code?repoId=${sampleRepo.id}`,
      '_blank',
      'noopener,noreferrer',
    );

    const card = screen.getByLabelText('Open coppice details');
    fireEvent.keyDown(card, { key: 'Enter' });
    expect(screen.getByRole('dialog', { name: 'Edit repository' })).toBeVisible();
    fireEvent.keyDown(document, { key: 'Escape' });
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument();

    fireEvent.keyDown(card, { key: ' ' });
    expect(screen.getByRole('dialog', { name: 'Edit repository' })).toBeVisible();
    open.mockRestore();
  });

  it('puts the full remote and path on truncated meta text', () => {
    renderPage();

    expect(screen.getByText(sampleRepo.remoteUrl!)).toHaveAttribute(
      'title',
      sampleRepo.remoteUrl,
    );
    expect(screen.getByText(sampleRepo.localPath)).toHaveAttribute(
      'title',
      sampleRepo.localPath,
    );

    openEditDrawer();
    const dialog = screen.getByRole('dialog', { name: 'Edit repository' });
    const path = within(dialog).getByDisplayValue(sampleRepo.localPath);
    expect(path).toBeVisible();
    expect(path).not.toHaveAttribute('title');
  });

  it('Sync calls the sync endpoint', async () => {
    renderPage();

    fireEvent.click(screen.getByRole('button', { name: 'Sync' }));

    await waitFor(() => expect(mocks.sync).toHaveBeenCalled());
    expect(mocks.fetch).not.toHaveBeenCalled();
    expect(mocks.pull).not.toHaveBeenCalled();
  });

  it('keeps Fetch / Pull / Push in the edit drawer', () => {
    renderPage();

    openEditDrawer();

    const dialog = screen.getByRole('dialog', { name: 'Edit repository' });
    const sync = within(dialog).getByTestId('default-branch-sync');
    expect(within(sync).getByRole('button', { name: 'Fetch' })).toBeVisible();
    expect(within(sync).getByRole('button', { name: 'Pull' })).toBeVisible();
    expect(
      within(sync).getByRole('button', { name: 'Push to remote' }),
    ).toBeVisible();
  });

  it('cancel or confirm remove repository', async () => {
    renderPage();
    openEditDrawer();
    const edit = screen.getByRole('dialog', { name: 'Edit repository' });
    fireEvent.click(within(edit).getByRole('button', { name: 'Remove' }));
    let dialog = await screen.findByRole('dialog', { name: 'Remove repository "coppice"?' });
    fireEvent.click(within(dialog).getByRole('button', { name: 'Cancel' }));
    expect(mocks.remove).not.toHaveBeenCalled();

    fireEvent.click(within(edit).getByRole('button', { name: 'Remove' }));
    dialog = await screen.findByRole('dialog', { name: 'Remove repository "coppice"?' });
    fireEvent.click(within(dialog).getByRole('button', { name: 'Confirm' }));
    await waitFor(() => expect(mocks.remove).toHaveBeenCalledWith(sampleRepo.id));
  });
});
