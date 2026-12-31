import { useEffect, useRef, useState, type FormEvent, type KeyboardEvent } from 'react';
import { useNavigate, useSearchParams } from 'react-router-dom';
import { Button } from '../../components/ui/button';
import { useConfirm } from '../../components/ui/confirm-dialog';
import { useToast } from '../../components/ToastProvider';
import {
  ApiError,
  apiErrorToastMessage,
  parseApiErrorMessage,
} from '../../lib/api';
import { cn } from '../../lib/utils';
import { openCodeReview } from '../code/openCodeReview';
import { isDesktopShell, pickDirectory } from '../../lib/desktop';
import {
  createRepoSchema,
  updateRepoSchema,
  type Repo,
  type VerificationStatus,
} from '../../lib/schemas/repo';
import { useSession } from '../auth/useSession';
import {
  DefaultBranchSyncControls,
  syncSummaryParts,
} from './DefaultBranchSyncControls';
import { RepoDrawer, RepoGitFlowSection } from './RepoDrawer';
import {
  type DefaultBranchSyncStatus,
  useCreateRepo,
  useDefaultBranchSync,
  useDeleteRepo,
  useInspectRepoPath,
  useRepos,
  useSetForgeToken,
  useSyncDefaultBranch,
  useUpdateRepo,
  useVerifyRepo,
} from './useRepos';
import { useWorktrees } from './useWorktrees';
import { WorktreesTab } from './WorktreesTab';

type PageTab = 'repos' | 'worktrees';

const STATUS_LABELS: Record<VerificationStatus, string> = {
  ready: 'Ready',
  path_missing: 'Path missing',
  not_git_repo: 'Not a git repo',
  error: 'Error',
};

type DrawerState =
  | { type: 'closed' }
  | { type: 'create' }
  | { type: 'edit'; repoId: string };

const PILL =
  'inline-flex shrink-0 items-center rounded-full border px-2 py-0.5 font-body text-xs';

function statusPillClass(status: VerificationStatus): string {
  switch (status) {
    case 'ready':
      return `${PILL} border-success-muted bg-success-muted text-success`;
    case 'path_missing':
      return `${PILL} border-warning-muted bg-warning-muted text-warning`;
    case 'not_git_repo':
      return `${PILL} border-info-muted bg-info-muted text-info`;
    case 'error':
      return `${PILL} border-danger-muted bg-danger-muted/40 text-danger`;
  }
}

function gitPill(tone: 'success' | 'warning' | 'info'): string {
  switch (tone) {
    case 'success':
      return `${PILL} border-success-muted bg-success-muted text-success`;
    case 'warning':
      return `${PILL} border-warning-muted bg-warning-muted text-warning`;
    case 'info':
      return `${PILL} border-info-muted bg-info-muted text-info`;
  }
}

function formatDate(iso: string | null): string {
  if (!iso) return '—';
  const date = new Date(iso);
  if (Number.isNaN(date.getTime())) return '—';
  return date.toLocaleDateString(undefined, {
    month: 'short',
    day: 'numeric',
    year: 'numeric',
  });
}

const CREATE_REPO_FORM_ID = 'create-repo-form';
const EDIT_REPO_FORM_ID = 'edit-repo-form';

const primaryActionClassName =
  'rounded-md bg-moss-600 px-4 py-2 font-body text-sm font-medium text-paper-50 transition-colors duration-fast hover:bg-moss-700 disabled:opacity-60';

function CreateRepoDrawer({
  open,
  onClose,
}: {
  open: boolean;
  onClose: () => void;
}) {
  const [name, setName] = useState('');
  const [localPath, setLocalPath] = useState('');
  const [remoteUrl, setRemoteUrl] = useState('');
  const [defaultBranch, setDefaultBranch] = useState('main');
  const [error, setError] = useState<string | null>(null);
  const createRepo = useCreateRepo();

  async function handleSubmit(e: FormEvent) {
    e.preventDefault();
    const parsed = createRepoSchema.safeParse({
      name,
      localPath,
      remoteUrl: remoteUrl.trim() === '' ? undefined : remoteUrl.trim(),
      defaultBranch,
    });
    if (!parsed.success) {
      setError(parsed.error.issues[0]?.message ?? 'Invalid input.');
      return;
    }

    setError(null);
    try {
      await createRepo.mutateAsync(parsed.data);
      setName('');
      setLocalPath('');
      setRemoteUrl('');
      setDefaultBranch('main');
      onClose();
    } catch (err) {
      if (err instanceof ApiError && err.status === 409) {
        setError('A repository with that path already exists.');
      } else if (err instanceof ApiError && err.status === 403) {
        setError('You do not have permission to create repositories.');
      } else {
        setError('Unable to create repository. Please try again.');
      }
    }
  }

  return (
    <RepoDrawer
      open={open}
      ariaLabel="Add repository"
      title="Add repository"
      description="Register a local git checkout. Pull/push use host git credentials."
      onClose={onClose}
      footer={
        <button
          type="submit"
          form={CREATE_REPO_FORM_ID}
          disabled={createRepo.isPending}
          className={primaryActionClassName}
        >
          {createRepo.isPending ? 'Creating…' : 'Add repository'}
        </button>
      }
    >
      <form
        id={CREATE_REPO_FORM_ID}
        onSubmit={(e) => void handleSubmit(e)}
        className="space-y-4"
      >
        <RepoFields
          name={name}
          localPath={localPath}
          remoteUrl={remoteUrl}
          defaultBranch={defaultBranch}
          onNameChange={setName}
          onLocalPathChange={setLocalPath}
          onRemoteUrlChange={setRemoteUrl}
          onDefaultBranchChange={setDefaultBranch}
          autofillFromPath
          idPrefix="create"
        />
        {error && (
          <p
            role="alert"
            className="rounded-md bg-danger-muted px-3 py-2 font-body text-sm text-danger"
          >
            {error}
          </p>
        )}
      </form>
    </RepoDrawer>
  );
}

function EditRepoDrawer({
  open,
  repo,
  focusToken,
  onClose,
}: {
  open: boolean;
  repo: Repo;
  focusToken?: boolean;
  onClose: () => void;
}) {
  const [name, setName] = useState(repo.name);
  const [localPath, setLocalPath] = useState(repo.localPath);
  const [remoteUrl, setRemoteUrl] = useState(repo.remoteUrl ?? '');
  const [defaultBranch, setDefaultBranch] = useState(repo.defaultBranch);
  const [token, setToken] = useState('');
  const [error, setError] = useState<string | null>(null);
  const [tokenError, setTokenError] = useState<string | null>(null);
  const updateRepo = useUpdateRepo();
  const setForgeToken = useSetForgeToken();
  const tokenInputRef = useRef<HTMLInputElement>(null);

  useEffect(() => {
    if (open && focusToken) {
      tokenInputRef.current?.focus();
    }
  }, [open, focusToken]);

  async function handleSubmit(e: FormEvent) {
    e.preventDefault();
    const parsed = updateRepoSchema.safeParse({
      name,
      localPath,
      remoteUrl: remoteUrl.trim() === '' ? null : remoteUrl.trim(),
      defaultBranch,
    });
    if (!parsed.success) {
      setError(parsed.error.issues[0]?.message ?? 'Invalid input.');
      return;
    }

    setError(null);
    try {
      await updateRepo.mutateAsync({ id: repo.id, ...parsed.data });
    } catch (err) {
      if (err instanceof ApiError && err.status === 409) {
        setError('A repository with that path already exists.');
      } else if (err instanceof ApiError && err.status === 403) {
        setError('You do not have permission to update repositories.');
      } else {
        setError('Unable to update repository. Please try again.');
      }
    }
  }

  async function handleSaveToken(e: FormEvent) {
    e.preventDefault();
    if (token.trim() === '') return;
    setTokenError(null);
    try {
      await setForgeToken.mutateAsync({ id: repo.id, token });
      setToken('');
    } catch (err) {
      if (err instanceof ApiError && err.status === 403) {
        setTokenError('You do not have permission to update repositories.');
      } else {
        setTokenError('Unable to save token. Please try again.');
      }
    }
  }

  return (
    <RepoDrawer
      open={open}
      ariaLabel="Edit repository"
      title="Edit repository"
      description="Update metadata and sync the default branch with the remote."
      onClose={onClose}
      onOpenAutoFocus={
        focusToken
          ? (event) => {
              event.preventDefault();
              tokenInputRef.current?.focus();
            }
          : undefined
      }
      footer={
        <button
          type="submit"
          form={EDIT_REPO_FORM_ID}
          disabled={updateRepo.isPending}
          className={primaryActionClassName}
        >
          {updateRepo.isPending ? 'Saving…' : 'Save changes'}
        </button>
      }
    >
      <div className="space-y-6">
        <form
          id={EDIT_REPO_FORM_ID}
          onSubmit={(e) => void handleSubmit(e)}
          className="space-y-4"
        >
          <h3 className="font-display text-sm font-semibold text-bark-800">
            Metadata
          </h3>
          <RepoFields
            name={name}
            localPath={localPath}
            remoteUrl={remoteUrl}
            defaultBranch={defaultBranch}
            onNameChange={setName}
            onLocalPathChange={setLocalPath}
            onRemoteUrlChange={setRemoteUrl}
            onDefaultBranchChange={setDefaultBranch}
            autofillFromPath
            idPrefix="edit"
          />
          {error && (
            <p
              role="alert"
              className="rounded-md bg-danger-muted px-3 py-2 font-body text-sm text-danger"
            >
              {error}
            </p>
          )}
        </form>
        <form onSubmit={(e) => void handleSaveToken(e)} className="space-y-3">
            <label
              htmlFor="repo-forge-token"
              className="block font-body text-sm font-medium text-bark-800"
            >
              GitHub token
            </label>
            <p className="font-body text-xs text-text-secondary">
              Optional. Coppice can also use your GitHub CLI sign-in.
            </p>
            <input
              ref={tokenInputRef}
              id="repo-forge-token"
              type="password"
              autoComplete="off"
              spellCheck={false}
              value={token}
              placeholder={
                repo.forgeTokenNeedsReentry
                  ? "Paste this token again. Backups don't include saved tokens."
                  : repo.forgeTokenConfigured
                    ? 'Saved. Paste a new token to replace it.'
                    : 'Paste a GitHub token'
              }
              onChange={(e) => setToken(e.target.value)}
              className="field-control w-full px-3 py-2 font-mono text-sm"
            />
            {tokenError && (
              <p
                role="alert"
                className="rounded-md bg-danger-muted px-3 py-2 font-body text-sm text-danger"
              >
                {tokenError}
              </p>
            )}
            <button
              type="submit"
              disabled={setForgeToken.isPending || token.trim() === ''}
              className={primaryActionClassName}
            >
              {setForgeToken.isPending ? 'Saving…' : 'Save token'}
            </button>
          </form>
        <RepoGitFlowSection repo={repo} />
        <EditRepoActions repo={repo} onRemoved={onClose} />
      </div>
    </RepoDrawer>
  );
}

interface RepoFieldsProps {
  name: string;
  localPath: string;
  remoteUrl: string;
  defaultBranch: string;
  onNameChange: (value: string) => void;
  onLocalPathChange: (value: string) => void;
  onRemoteUrlChange: (value: string) => void;
  onDefaultBranchChange: (value: string) => void;
  /** When true, autofill empty name/remote/branch after path browse or blur. */
  autofillFromPath?: boolean;
  idPrefix: string;
}

function RepoFields({
  name,
  localPath,
  remoteUrl,
  defaultBranch,
  onNameChange,
  onLocalPathChange,
  onRemoteUrlChange,
  onDefaultBranchChange,
  autofillFromPath = false,
  idPrefix,
}: RepoFieldsProps) {
  const [desktop, setDesktop] = useState(false);
  const inspectPath = useInspectRepoPath();

  useEffect(() => {
    setDesktop(isDesktopShell());
  }, []);

  async function applyInspect(path: string) {
    if (!autofillFromPath || !path.trim()) return;
    try {
      const inspected = await inspectPath.mutateAsync(path.trim());
      if (!name.trim() && inspected.suggestedName) {
        onNameChange(inspected.suggestedName);
      }
      if (!remoteUrl.trim() && inspected.remoteUrl) {
        onRemoteUrlChange(inspected.remoteUrl);
      }
      if (inspected.defaultBranch) {
        onDefaultBranchChange(inspected.defaultBranch);
      }
    } catch {
      /* path may be incomplete while typing */
    }
  }

  async function handleBrowse() {
    const selected = await pickDirectory();
    if (!selected) return;
    onLocalPathChange(selected);
    await applyInspect(selected);
  }

  return (
    <div className="space-y-3">
      <div>
        <label
          htmlFor={`${idPrefix}-repo-name`}
          className="mb-1 block font-body text-sm font-medium text-bark-800"
        >
          Name
        </label>
        <input
          id={`${idPrefix}-repo-name`}
          type="text"
          required
          autoComplete="off"
          value={name}
          onChange={(e) => onNameChange(e.target.value)}
          className="field-control w-full px-3 py-2 font-body text-sm"
        />
      </div>

      <div>
        <div className="mb-1 flex items-center justify-between gap-2">
          <label
            htmlFor={`${idPrefix}-repo-local-path`}
            className="block font-body text-sm font-medium text-bark-800"
          >
            Local path
          </label>
          {desktop && (
            <Button
              type="button"
              variant="secondary"
              onClick={() => void handleBrowse()}
              disabled={inspectPath.isPending}
            >
              Browse…
            </Button>
          )}
        </div>
        {desktop && (
          <p className="mb-1.5 font-body text-xs text-text-muted">
            Prefer Browse to pick a local git checkout; path below is a fallback.
          </p>
        )}
        <input
          id={`${idPrefix}-repo-local-path`}
          type="text"
          required
          autoComplete="off"
          placeholder={desktop ? '/Users/you/code/my-app' : '/repos/my-app'}
          value={localPath}
          onChange={(e) => onLocalPathChange(e.target.value)}
          onBlur={() => void applyInspect(localPath)}
          className="field-control w-full px-3 py-2 font-mono text-sm"
        />
      </div>

      <div>
        <label
          htmlFor={`${idPrefix}-repo-remote-url`}
          className="mb-1 block font-body text-sm font-medium text-bark-800"
        >
          Remote URL{' '}
          <span className="font-normal text-text-muted">(optional)</span>
        </label>
        <input
          id={`${idPrefix}-repo-remote-url`}
          type="text"
          autoComplete="off"
          spellCheck={false}
          placeholder="git@github.com:org/repo.git"
          value={remoteUrl}
          onChange={(e) => onRemoteUrlChange(e.target.value)}
          className="field-control w-full px-3 py-2 font-mono text-sm"
        />
        <p className="mt-1 font-body text-xs text-text-muted">
          HTTPS or SSH (e.g. git@github.com:org/repo.git). Autofilled from origin when possible.
        </p>
      </div>

      <div>
        <label
          htmlFor={`${idPrefix}-repo-default-branch`}
          className="mb-1 block font-body text-sm font-medium text-bark-800"
        >
          Default branch
        </label>
        <input
          id={`${idPrefix}-repo-default-branch`}
          type="text"
          required
          autoComplete="off"
          value={defaultBranch}
          onChange={(e) => onDefaultBranchChange(e.target.value)}
          className="field-control w-full px-3 py-2 font-body text-sm"
        />
      </div>
    </div>
  );
}

interface EditRepoActionsProps {
  repo: Repo;
  onRemoved: () => void;
}

function branchChip(status: DefaultBranchSyncStatus): string {
  if (status.localSha == null) return status.defaultBranch;
  return `${status.defaultBranch} · ${status.localSha.slice(0, 7)}`;
}

function RepoGitRow({
  repo,
  isAdmin,
  status,
  isLoading,
}: {
  repo: Repo;
  isAdmin: boolean;
  status: DefaultBranchSyncStatus | undefined;
  isLoading: boolean;
}) {
  const ready = repo.verificationStatus === 'ready';
  if (!ready) {
    if (!repo.verificationError) return null;
    return (
      <p
        className="mt-2.5 font-body text-xs text-danger"
        title={repo.verificationError}
      >
        {repo.verificationError}
      </p>
    );
  }
  if (!isAdmin) return null;
  if (!status) {
    if (!isLoading) return null;
    return (
      <div className="mt-2.5 flex items-center gap-2" aria-busy="true">
        <span className="h-5 w-24 rounded-full bg-border motion-safe:animate-pulse" />
        <span className="font-body text-xs text-text-muted">
          Checking git status…
        </span>
      </div>
    );
  }

  const syncPart = syncSummaryParts(status).find(
    (part) => part !== 'working tree dirty',
  );
  const clean = status.workingTreeClean;

  return (
    <div
      className="mt-2.5 flex flex-wrap items-center gap-1.5"
      data-testid="repo-git-status"
    >
      <span className={cn(gitPill('info'), 'font-mono')}>{branchChip(status)}</span>
      {syncPart && (
        <span
          className={gitPill(syncPart === 'in sync with remote' ? 'success' : 'info')}
        >
          {syncPart}
        </span>
      )}
      <span className={gitPill(clean ? 'success' : 'warning')}>
        {clean ? 'Clean working tree' : 'working tree dirty'}
      </span>
    </div>
  );
}

function openOnCardKey(
  event: KeyboardEvent<HTMLDivElement>,
  onEdit: () => void,
) {
  if (event.target !== event.currentTarget) return;
  if (event.key !== 'Enter' && event.key !== ' ') return;
  event.preventDefault();
  onEdit();
}

function RepoCard({
  repo,
  isAdmin,
  onEdit,
}: {
  repo: Repo;
  isAdmin: boolean;
  onEdit: () => void;
}) {
  const navigate = useNavigate();
  const toast = useToast();
  const ready = repo.verificationStatus === 'ready';
  const syncEnabled = ready && isAdmin;
  const { data: status, isLoading } = useDefaultBranchSync(repo.id, syncEnabled);
  const syncMutation = useSyncDefaultBranch(repo.id);
  const busy = syncMutation.isPending;
  const canSync =
    syncEnabled &&
    status != null &&
    status.canFetch &&
    status.workingTreeClean &&
    !busy;

  async function handleSync() {
    try {
      const result = await syncMutation.mutateAsync();
      toast.success(result.message);
    } catch (err) {
      const message = parseApiErrorMessage(err, 'Sync failed.');
      toast.error(apiErrorToastMessage(message));
    }
  }

  return (
    <div
      className={cn(
        'grid items-center gap-4 rounded-xl border border-border bg-surface-raised px-5 py-4 shadow-card md:grid-cols-[minmax(0,1fr)_auto]',
        isAdmin &&
          'cursor-pointer transition-colors duration-fast hover:border-border-strong focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent-muted',
      )}
      tabIndex={isAdmin ? 0 : undefined}
      aria-label={isAdmin ? `Open ${repo.name} details` : undefined}
      onClick={isAdmin ? onEdit : undefined}
      onKeyDown={isAdmin ? (event) => openOnCardKey(event, onEdit) : undefined}
    >
      <div className="min-w-0">
        <div className="flex flex-wrap items-center gap-2.5">
          <span className="font-body text-base font-semibold text-text-primary">
            {repo.name}
          </span>
          <span className={statusPillClass(repo.verificationStatus)}>
            {STATUS_LABELS[repo.verificationStatus]}
          </span>
        </div>
        <div className="mt-1 flex flex-wrap gap-x-4 gap-y-1 text-xs text-text-muted">
          {repo.remoteUrl && (
            <span
              className="max-w-full min-w-0 truncate font-mono"
              title={repo.remoteUrl}
            >
              {repo.remoteUrl}
            </span>
          )}
          <span
            className="max-w-full min-w-0 truncate font-mono"
            title={repo.localPath}
          >
            {repo.localPath}
          </span>
          <span className="font-body">Verified {formatDate(repo.lastVerifiedAt)}</span>
        </div>
        <RepoGitRow
          repo={repo}
          isAdmin={isAdmin}
          status={status}
          isLoading={isLoading}
        />
      </div>
      <div
        className={cn(
          'grid w-full grid-cols-1 gap-2',
          isAdmin && 'md:w-auto md:min-w-56 md:grid-cols-2',
          !isAdmin && 'md:w-auto',
        )}
        onClick={(event) => event.stopPropagation()}
        onKeyDown={(event) => event.stopPropagation()}
      >
        {isAdmin && (
          <Button
            type="button"
            size="sm"
            className="w-full"
            disabled={!canSync}
            title={
              !ready
                ? 'Repository is not ready'
                : isLoading && !status
                  ? 'Checking git status…'
                  : status && !status.workingTreeClean
                    ? 'Working tree is dirty'
                    : status && !status.canFetch
                      ? (status.fetchDisabledReason ?? 'Fetch unavailable')
                      : 'Fetch remote, then pull when behind or push when ahead'
            }
            onClick={() => void handleSync()}
          >
            {busy ? 'Syncing…' : 'Sync'}
          </Button>
        )}
        <Button
          type="button"
          variant="secondary"
          size="sm"
          className={cn('w-full', !isAdmin && 'md:w-auto')}
          disabled={!ready}
          onClick={() => {
            openCodeReview(`/code?repoId=${repo.id}`, navigate);
          }}
        >
          View code
        </Button>
      </div>
    </div>
  );
}

function EditRepoActions({ repo, onRemoved }: EditRepoActionsProps) {
  const verifyRepo = useVerifyRepo();
  const deleteRepo = useDeleteRepo();
  const confirm = useConfirm();
  const [actionError, setActionError] = useState<string | null>(null);

  async function handleVerify() {
    setActionError(null);
    try {
      await verifyRepo.mutateAsync(repo.id);
    } catch {
      setActionError('Verification failed.');
    }
  }

  async function handleDelete() {
    if (!(await confirm({ title: `Remove repository "${repo.name}"?`, danger: true }))) {
      return;
    }
    setActionError(null);
    try {
      await deleteRepo.mutateAsync(repo.id);
      onRemoved();
    } catch (err) {
      if (err instanceof ApiError && err.status === 409) {
        setActionError('Repository is in use by a ticket.');
      } else {
        setActionError('Unable to delete repository.');
      }
    }
  }

  return (
    <div className="space-y-3 border-t border-border pt-5">
      <h3 className="font-display text-sm font-semibold text-bark-800">
        Actions
      </h3>
      <div className="flex flex-wrap gap-2">
        <button
          type="button"
          onClick={() => void handleVerify()}
          disabled={verifyRepo.isPending}
          className="rounded-md border border-border px-3 py-1.5 font-body text-sm text-text-secondary transition-colors duration-fast hover:border-moss-500 hover:text-moss-700 disabled:opacity-50"
        >
          {verifyRepo.isPending ? 'Verifying…' : 'Verify'}
        </button>
        <button
          type="button"
          onClick={() => void handleDelete()}
          disabled={deleteRepo.isPending}
          className="rounded-md border border-danger-muted px-3 py-1.5 font-body text-sm text-danger transition-colors duration-fast hover:bg-danger-muted/40 disabled:opacity-50"
        >
          {deleteRepo.isPending ? 'Removing…' : 'Remove'}
        </button>
      </div>
      {actionError && (
        <p className="font-body text-sm text-danger">{actionError}</p>
      )}
      <DefaultBranchSyncControls repo={repo} />
    </div>
  );
}

export function RepositoriesPage() {
  const { user, loading } = useSession();
  const { data: repos, isLoading, isError, refetch } = useRepos();
  const { data: worktrees } = useWorktrees();
  const [searchParams, setSearchParams] = useSearchParams();
  const [tab, setTab] = useState<PageTab>('repos');
  const [drawer, setDrawer] = useState<DrawerState>({ type: 'closed' });
  const isAdmin = user?.role === 'admin';
  const focusToken = searchParams.get('focus') === 'token';

  const editId = searchParams.get('edit');
  if (
    editId &&
    isAdmin &&
    (drawer.type !== 'edit' || drawer.repoId !== editId)
  ) {
    setDrawer({ type: 'edit', repoId: editId });
  }

  const editingRepo =
    drawer.type === 'edit'
      ? (repos?.find((repo) => repo.id === drawer.repoId) ?? null)
      : null;
  const [shownEditRepo, setShownEditRepo] = useState(editingRepo);
  if (editingRepo && editingRepo !== shownEditRepo) setShownEditRepo(editingRepo);

  useEffect(() => {
    if (drawer.type === 'edit' && repos && !editingRepo) {
      setDrawer({ type: 'closed' });
    }
  }, [drawer, repos, editingRepo]);

  function closeDrawer() {
    setDrawer({ type: 'closed' });
    if (searchParams.has('edit') || searchParams.has('focus')) {
      const next = new URLSearchParams(searchParams);
      next.delete('edit');
      next.delete('focus');
      setSearchParams(next, { replace: true });
    }
  }

  if (loading) {
    return (
      <p className="font-body text-sm text-text-muted">Loading session…</p>
    );
  }

  return (
    <div>
      <div className="flex flex-wrap items-start justify-between gap-4">
        <div>
          <h1 className="font-display text-2xl font-semibold text-bark-900">
            Repositories
          </h1>
          <p className="mt-2 max-w-xl font-body text-text-secondary">
            {isAdmin
              ? 'Register local git checkouts for agent worktrees.'
              : 'Registered git checkouts available for tickets and agent runs.'}
          </p>
        </div>
        {isAdmin && tab === 'repos' && (
          <Button
            type="button"
            onClick={() => setDrawer({ type: 'create' })}
          >
            Add repository
          </Button>
        )}
      </div>

      <div
        role="tablist"
        aria-label="Repositories"
        className="mt-8 flex gap-1 border-b border-border"
      >
        {(
          [
            {
              id: 'repos' as const,
              label: 'Repositories',
              count: repos?.length,
            },
            {
              id: 'worktrees' as const,
              label: 'Worktrees',
              count: worktrees?.length,
            },
          ] as const
        ).map((item) => (
          <button
            key={item.id}
            type="button"
            role="tab"
            id={`repos-tab-${item.id}`}
            aria-selected={tab === item.id}
            aria-controls={`repos-panel-${item.id}`}
            onClick={() => setTab(item.id)}
            className={cn(
              '-mb-px border-b-2 px-3 py-2 font-body text-sm font-medium transition-colors',
              tab === item.id
                ? 'border-moss-700 text-moss-700'
                : 'border-transparent text-text-muted hover:text-text-primary',
            )}
          >
            {item.label}
            {typeof item.count === 'number' && (
              <span className="ml-1.5 font-body text-xs text-text-muted">
                {item.count}
              </span>
            )}
          </button>
        ))}
      </div>

      {tab === 'repos' && (
        <div
          role="tabpanel"
          id="repos-panel-repos"
          aria-labelledby="repos-tab-repos"
          className="mt-6"
        >
          {isLoading && (
            <p className="font-body text-sm text-text-muted">
              Loading repositories…
            </p>
          )}

          {isError && (
            <div className="rounded-lg border border-danger-muted bg-danger-muted/50 p-4">
              <p className="font-body text-sm text-danger">
                Unable to load repositories.
              </p>
              <button
                type="button"
                onClick={() => void refetch()}
                className="mt-2 font-body text-sm font-medium text-moss-700 underline-offset-2 hover:underline"
              >
                Try again
              </button>
            </div>
          )}

          {!isLoading && !isError && repos && (
            repos.length === 0 ? (
              <div className="rounded-xl border border-border bg-surface-raised px-4 py-8 text-center shadow-card">
                <p className="font-body text-sm font-medium text-text-primary">
                  No repositories yet
                </p>
                <p className="mt-1 font-body text-xs text-text-muted">
                  {isAdmin
                    ? 'Add a local git checkout so agents can work in worktrees.'
                    : 'No repositories registered yet.'}
                </p>
                {isAdmin && (
                  <Button
                    type="button"
                    className="mt-4"
                    onClick={() => setDrawer({ type: 'create' })}
                  >
                    Add repository
                  </Button>
                )}
              </div>
            ) : (
              <div className="grid gap-3">
                {repos.map((repo) => (
                  <RepoCard
                    key={repo.id}
                    repo={repo}
                    isAdmin={isAdmin}
                    onEdit={() => setDrawer({ type: 'edit', repoId: repo.id })}
                  />
                ))}
              </div>
            )
          )}
        </div>
      )}

      {tab === 'worktrees' && (
        <div
          role="tabpanel"
          id="repos-panel-worktrees"
          aria-labelledby="repos-tab-worktrees"
          className="mt-6"
        >
          <WorktreesTab />
        </div>
      )}

      {isAdmin && (
        <CreateRepoDrawer open={drawer.type === 'create'} onClose={closeDrawer} />
      )}

      {isAdmin && shownEditRepo && (
        <EditRepoDrawer
          key={shownEditRepo.id}
          open={drawer.type === 'edit' && Boolean(editingRepo)}
          repo={shownEditRepo}
          focusToken={focusToken}
          onClose={closeDrawer}
        />
      )}
    </div>
  );
}
