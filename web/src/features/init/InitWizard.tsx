import { useEffect, useRef, useState, type FormEvent } from 'react';
import { useQueryClient } from '@tanstack/react-query';
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogTitle,
} from '../../components/ui/dialog';
import { Button } from '../../components/ui/button';
import { pickDirectory } from '../../lib/desktop';
import type { Connector } from '../../lib/schemas/connector';
import { cn } from '../../lib/utils';
import { useInspectRepoPath } from '../repos/useRepos';
import {
  CONNECTORS_QUERY_KEY,
  useConnectorModels,
  useConnectors,
  type ModelGroup,
} from '../agents/useAgents';
import {
  decodeModelValue,
  encodeModelValue,
  modelsFailureExtra,
  modelsUnavailableMessage,
} from '../agents/modelList';
import {
  INSTALL_GUIDE_URL,
  connectorDefaultModelLabel,
  notSignedInHint,
  readinessLabel,
  signInUncheckedHint,
  type ConnectorReadiness,
} from '../tools/connectorCopy';
import {
  recheckConnector,
  TOOL_CONNECTORS_QUERY_KEY,
  useSetConnectorEnabled,
} from '../tools/useConnectorDiagnostics';
import {
  INIT_COPY,
  joinNames,
  modelsLoadingLine,
  overrideChangedLabel,
  stepLabel,
  teamReadyLine,
} from './copy';
import {
  INIT_PREVIEW_QUERY_KEY,
  initErrorCode,
  useConfirmInit,
  useInitPreview,
  type MemberOverrideInput,
} from './useInitWizard';

type Step = 0 | 1 | 2;

type MemberChoice = {
  connectorId: string; // '' = same as team
  modelValue: string; // '' = same as team; '__default__' = CLI default; else encoded
};

const SAME_AS_TEAM = '';
const MEMBER_CLI_DEFAULT = '__default__';

export interface InitCreated {
  boardId: string;
  connectorTurnedOn: boolean;
  connectorDisplayName: string;
}

export function InitWizard({
  open,
  onSkip,
  onCreated,
  variant = 'dialog',
}: {
  open: boolean;
  onSkip: () => void;
  onCreated: (created: InitCreated) => void;
  /** `page` draws a card for the first-run welcome page instead of a dialog. */
  variant?: 'dialog' | 'page';
}) {
  const created = useRef(false);
  const checkingAgainRef = useRef(false);
  const enablingRef = useRef(new Set<string>());
  const enableMutateRef = useRef<
    (args: { id: string; enabled: boolean }) => Promise<unknown>
  >(async () => undefined);
  const [step, setStep] = useState<Step>(0);
  const [localPath, setLocalPath] = useState('');
  const [name, setName] = useState('');
  const [remoteUrl, setRemoteUrl] = useState('');
  const [defaultBranch, setDefaultBranch] = useState('main');
  const [verification, setVerification] = useState<string | null>(null);
  const [boardName, setBoardName] = useState('');
  const [connectorId, setConnectorId] = useState<string | null>(null);
  const [modelValue, setModelValue] = useState('');
  const [memberChoices, setMemberChoices] = useState<Record<string, MemberChoice>>({});
  const [enabledIds, setEnabledIds] = useState<string[]>([]);
  const [error, setError] = useState<string | null>(null);
  const [checkingAgain, setCheckingAgain] = useState(false);
  const inspectPath = useInspectRepoPath();
  const confirm = useConfirmInit();
  const preview = useInitPreview(open);
  const connectors = useConnectors({ enabled: open });
  const setConnectorEnabled = useSetConnectorEnabled();
  const queryClient = useQueryClient();
  enableMutateRef.current = setConnectorEnabled.mutateAsync;

  const readyConnectors = preview.data?.status === 'ready' ? preview.data.connectors : [];
  const chosen =
    readyConnectors.find((connector) => connector.id === connectorId) ??
    readyConnectors[0] ??
    null;
  const teamModelsUnlocked = Boolean(
    step === 2 && chosen && enabledIds.includes(chosen.id),
  );
  const models = useConnectorModels(teamModelsUnlocked ? chosen?.id : undefined);

  async function ensureConnectorEnabled(id: string) {
    if (enabledIds.includes(id) || enablingRef.current.has(id)) return;
    enablingRef.current.add(id);
    try {
      await enableMutateRef.current({ id, enabled: true });
      // A turned-off 409 may already sit in the cache; reload after enable.
      await queryClient.invalidateQueries({ queryKey: ['model-providers', id] });
      await queryClient.invalidateQueries({ queryKey: ['models', id] });
      setEnabledIds((current) => (current.includes(id) ? current : [...current, id]));
    } catch {
      enablingRef.current.delete(id);
    }
  }

  useEffect(() => {
    if (!open) return;
    created.current = false;
    enablingRef.current = new Set();
    setStep(0);
    setLocalPath('');
    setName('');
    setRemoteUrl('');
    setDefaultBranch('main');
    setVerification(null);
    setBoardName('');
    setConnectorId(null);
    setModelValue('');
    setMemberChoices({});
    setEnabledIds([]);
    setError(null);
    checkingAgainRef.current = false;
    setCheckingAgain(false);
  }, [open]);

  // Enable only on the team step so Skip on repository never turns a CLI on.
  useEffect(() => {
    if (step !== 2 || !chosen) return;
    void ensureConnectorEnabled(chosen.id);
    // ensureConnectorEnabled reads latest enabledIds/enablingRef; omit it from deps
    // so mutateAsync identity changes do not re-fire enable.
    // eslint-disable-next-line react-hooks/exhaustive-deps -- step + chosen.id only
  }, [step, chosen?.id]);

  function handleOpenChange(next: boolean) {
    if (next) return;
    if (created.current) {
      created.current = false;
      return;
    }
    onSkip();
  }

  async function applyInspect(path: string) {
    const trimmed = path.trim();
    if (!trimmed) return;
    setError(null);
    try {
      const inspected = await inspectPath.mutateAsync(trimmed);
      setVerification(inspected.verificationStatus);
      setName((current) => current.trim() || inspected.suggestedName || current);
      setRemoteUrl((current) => current.trim() || inspected.remoteUrl || current);
      if (inspected.defaultBranch) setDefaultBranch(inspected.defaultBranch);
    } catch {
      setVerification(null);
      setError(INIT_COPY.inspectFailed);
    }
  }

  async function handleBrowse() {
    const selected = await pickDirectory();
    if (!selected) return;
    setLocalPath(selected);
    await applyInspect(selected);
  }

  function continueFromRepository() {
    if (!localPath.trim()) {
      setError(INIT_COPY.pathRequired);
      return;
    }
    if (!name.trim() || !defaultBranch.trim() || verification !== 'ready') {
      setError(INIT_COPY.notGit);
      return;
    }
    setError(null);
    setBoardName((current) => current.trim() || name.trim());
    setStep(1);
  }

  function continueFromBoard() {
    if (!boardName.trim()) {
      setError(INIT_COPY.boardNameRequired);
      return;
    }
    setError(null);
    setStep(2);
  }

  function buildOverrides(): MemberOverrideInput[] {
    const overrides: MemberOverrideInput[] = [];
    for (const member of preview.data?.members ?? []) {
      const choice = memberChoices[member.presetKey];
      if (!choice) continue;
      const connectorChanged = choice.connectorId !== SAME_AS_TEAM;
      const modelChanged = choice.modelValue !== SAME_AS_TEAM;
      if (!connectorChanged && !modelChanged) continue;
      const entry: MemberOverrideInput = { presetKey: member.presetKey };
      if (connectorChanged) {
        entry.connectorId = choice.connectorId;
        // Another CLI must not inherit the team's model id.
        if (
          choice.modelValue === SAME_AS_TEAM ||
          choice.modelValue === MEMBER_CLI_DEFAULT
        ) {
          entry.modelProvider = '';
          entry.model = '';
        } else {
          const decoded = decodeModelValue(choice.modelValue);
          if (decoded) {
            entry.modelProvider = decoded.provider;
            entry.model = decoded.model;
          } else {
            entry.modelProvider = '';
            entry.model = '';
          }
        }
      } else if (choice.modelValue === MEMBER_CLI_DEFAULT) {
        entry.modelProvider = '';
        entry.model = '';
      } else {
        const decoded = decodeModelValue(choice.modelValue);
        if (decoded) {
          entry.modelProvider = decoded.provider;
          entry.model = decoded.model;
        }
      }
      overrides.push(entry);
    }
    return overrides;
  }

  async function handleCreate(withoutCli: boolean) {
    setError(null);
    try {
      const teamModel = decodeModelValue(modelValue);
      const result = await confirm.mutateAsync({
        boardName: boardName.trim(),
        connectorId: withoutCli ? null : chosen?.id ?? null,
        modelProvider: withoutCli ? null : teamModel?.provider ?? null,
        model: withoutCli ? null : teamModel?.model ?? null,
        memberOverrides: withoutCli ? [] : buildOverrides(),
        repository: {
          name: name.trim(),
          localPath: localPath.trim(),
          remoteUrl: remoteUrl.trim() ? remoteUrl.trim() : null,
          defaultBranch: defaultBranch.trim(),
        },
      });
      created.current = true;
      onCreated({
        boardId: result.boardId,
        connectorTurnedOn: result.connectorTurnedOn,
        connectorDisplayName: result.connectorDisplayName,
      });
    } catch (err) {
      const code = initErrorCode(err);
      if (code === 'duplicate_board') setError(INIT_COPY.duplicateBoard);
      else if (code === 'not_git') setError(INIT_COPY.notGit);
      else if (code === 'checking') setError(INIT_COPY.checking);
      else if (code === 'none_ready') setError(INIT_COPY.noReady);
      else setError(INIT_COPY.saveFailed);
    }
  }

  async function handleCheckAgain() {
    if (checkingAgainRef.current) return;
    const targets = listedConnectors.filter((connector) => connector.readiness !== 'ready');
    if (targets.length === 0) return;
    checkingAgainRef.current = true;
    setCheckingAgain(true);
    try {
      await Promise.allSettled(targets.map((connector) => recheckConnector(connector.id)));
      await Promise.all([
        queryClient.invalidateQueries({ queryKey: INIT_PREVIEW_QUERY_KEY }),
        queryClient.invalidateQueries({ queryKey: CONNECTORS_QUERY_KEY }),
        queryClient.invalidateQueries({ queryKey: TOOL_CONNECTORS_QUERY_KEY }),
      ]);
    } finally {
      checkingAgainRef.current = false;
      setCheckingAgain(false);
    }
  }

  function handleSubmit(event: FormEvent) {
    event.preventDefault();
    if (step === 0) continueFromRepository();
    else if (step === 1) continueFromBoard();
    else void handleCreate(preview.data?.status === 'none');
  }

  const stepName = step === 0 ? INIT_COPY.repository : step === 1 ? INIT_COPY.board : INIT_COPY.team;
  const pathStatus = verificationLabel(verification);
  const members = preview.data?.members ?? [];
  const listedConnectors =
    connectors.data?.filter((connector) => connector.id !== 'mock') ?? [];
  const repositoryReady =
    Boolean(localPath.trim()) &&
    Boolean(name.trim()) &&
    Boolean(defaultBranch.trim()) &&
    verification === 'ready' &&
    !inspectPath.isPending;
  const createReady =
    preview.data?.status === 'ready'
      ? Boolean(chosen)
      : preview.data?.status === 'none';
  const defaultModelLabel = chosen
    ? connectorDefaultModelLabel(chosen.displayName)
    : connectorDefaultModelLabel('CLI');
  const changedOverrideCount = members.filter((member) => {
    const choice = memberChoices[member.presetKey];
    if (!choice) return false;
    return choice.connectorId !== SAME_AS_TEAM || choice.modelValue !== SAME_AS_TEAM;
  }).length;

  const form = (
        <form onSubmit={handleSubmit} className="mt-5 space-y-4">
          <div>
            <p className="font-body text-xs text-text-muted">{stepLabel(step + 1)}</p>
            <h2 className="font-display text-lg font-semibold text-bark-900">{stepName}</h2>
          </div>

          {step === 0 && (
            <div className="space-y-3">
              <div>
                <div className="mb-1 flex items-center justify-between gap-2">
                  <label
                    htmlFor="init-local-path"
                    className="block font-body text-sm font-medium text-bark-800"
                  >
                    {INIT_COPY.localPath}
                  </label>
                  <Button
                    type="button"
                    variant="secondary"
                    onClick={() => void handleBrowse()}
                    disabled={inspectPath.isPending}
                  >
                    {INIT_COPY.browse}
                  </Button>
                </div>
                <input
                  id="init-local-path"
                  type="text"
                  value={localPath}
                  onChange={(event) => {
                    setLocalPath(event.target.value);
                    setVerification(null);
                  }}
                  onBlur={() => void applyInspect(localPath)}
                  className="field-control w-full px-3 py-2 font-mono text-sm"
                />
                {pathStatus && (
                  <p className="mt-1 font-body text-xs text-text-secondary">{pathStatus}</p>
                )}
              </div>
              <Field
                id="init-repo-name"
                label={INIT_COPY.name}
                value={name}
                onChange={setName}
              />
              <div>
                <label
                  htmlFor="init-remote-url"
                  className="mb-1 block font-body text-sm font-medium text-bark-800"
                >
                  {INIT_COPY.remoteUrl}{' '}
                  <span className="font-normal text-text-muted">{INIT_COPY.remoteOptional}</span>
                </label>
                <input
                  id="init-remote-url"
                  type="text"
                  autoComplete="off"
                  spellCheck={false}
                  value={remoteUrl}
                  onChange={(event) => setRemoteUrl(event.target.value)}
                  className="field-control w-full px-3 py-2 font-mono text-sm"
                />
              </div>
              <Field
                id="init-default-branch"
                label={INIT_COPY.defaultBranch}
                value={defaultBranch}
                onChange={setDefaultBranch}
              />
            </div>
          )}

          {step === 1 && (
            <Field
              id="init-board-name"
              label={INIT_COPY.name}
              value={boardName}
              onChange={setBoardName}
            />
          )}

          {step === 2 && (
            <div className="space-y-3">
              {preview.isLoading && (
                <p className="font-body text-sm text-text-secondary">{INIT_COPY.loading}</p>
              )}
              {preview.isError && (
                <p className="font-body text-sm text-danger">{INIT_COPY.loadFailed}</p>
              )}
              {preview.data?.status === 'checking' && (
                <p className="font-body text-sm text-text-secondary">{INIT_COPY.checking}</p>
              )}
              {preview.data?.status === 'ready' && chosen && (
                <>
                  {members.length > 0 && (
                    <p className="font-body text-sm text-text-secondary">
                      {teamReadyLine(joinNames(members.map((member) => member.name)))}
                    </p>
                  )}
                  <div className="grid gap-3 sm:grid-cols-2">
                    <div>
                      <label
                        htmlFor="init-agent-cli"
                        className="mb-1 block font-body text-sm font-medium text-bark-800"
                      >
                        {INIT_COPY.agentCli}
                      </label>
                      <select
                        id="init-agent-cli"
                        value={chosen.id}
                        onChange={(event) => {
                          setConnectorId(event.target.value);
                          setModelValue('');
                        }}
                        className="field-control w-full px-3 py-2 font-body text-sm"
                      >
                        {readyConnectors.map((connector) => (
                          <option key={connector.id} value={connector.id}>
                            {connector.displayName}
                          </option>
                        ))}
                      </select>
                    </div>
                    <div>
                      <label
                        htmlFor="init-model"
                        className="mb-1 block font-body text-sm font-medium text-bark-800"
                      >
                        {INIT_COPY.model}
                      </label>
                      {!teamModelsUnlocked ||
                      (models.isLoading &&
                        !models.groups.some((group) => group.models.length > 0)) ? (
                        <div
                          role="status"
                          aria-label={`Loading ${chosen.displayName}'s models`}
                          className="h-11 animate-pulse rounded-md bg-paper-100"
                        />
                      ) : (
                        <select
                          id="init-model"
                          value={modelValue}
                          onChange={(event) => setModelValue(event.target.value)}
                          className="field-control w-full px-3 py-2 font-body text-sm"
                        >
                          <option value="">{defaultModelLabel}</option>
                          {models.groups.map((group) =>
                            group.models.map((entry) => (
                              <option
                                key={`${group.provider}:${entry.id}`}
                                value={encodeModelValue(group.provider, entry.id)}
                              >
                                {entry.name || entry.id}
                              </option>
                            )),
                          )}
                        </select>
                      )}
                    </div>
                  </div>
                  {(!teamModelsUnlocked || models.isLoading) && (
                    <p className="font-body text-sm text-text-secondary">
                      {modelsLoadingLine(chosen.displayName)}
                    </p>
                  )}
                  {teamModelsUnlocked && models.isError && (
                    <p
                      role="alert"
                      className="rounded-md bg-danger-muted px-3 py-2 font-body text-sm text-danger"
                    >
                      {modelsUnavailableMessage(chosen.displayName)}
                      {modelsFailureExtra(chosen.id, models.detail) && (
                        <span className="mt-1 block font-body text-xs text-text-muted">
                          {modelsFailureExtra(chosen.id, models.detail)}
                        </span>
                      )}
                    </p>
                  )}
                  <p className="font-body text-sm text-text-secondary">{INIT_COPY.teamApplies}</p>
                  <p className="font-body text-sm text-text-secondary">{INIT_COPY.teamIdle}</p>
                  {members.length > 0 && (
                    <details className="rounded-lg border border-border">
                      <summary className="flex min-h-11 cursor-pointer items-center px-3 font-body text-sm font-medium text-bark-800">
                        {INIT_COPY.customizePerMember}
                        {changedOverrideCount > 0 && (
                          <span className="ml-2 rounded-full bg-moss-100 px-2 py-0.5 text-xs text-moss-700">
                            {overrideChangedLabel(changedOverrideCount)}
                          </span>
                        )}
                      </summary>
                      <div className="border-t border-border">
                        <table className="w-full border-collapse text-sm">
                          <tbody>
                            {members.map((member) => {
                              const choice = memberChoices[member.presetKey] ?? {
                                connectorId: SAME_AS_TEAM,
                                modelValue: SAME_AS_TEAM,
                              };
                              return (
                                <MemberOverrideRow
                                  key={member.presetKey}
                                  memberName={member.name}
                                  presetKey={member.presetKey}
                                  choice={choice}
                                  readyConnectors={readyConnectors}
                                  teamDefaultLabel={defaultModelLabel}
                                  teamModelGroups={models.groups}
                                  modelsUnlocked={
                                    choice.connectorId === SAME_AS_TEAM ||
                                    enabledIds.includes(choice.connectorId)
                                  }
                                  onChoice={(next) =>
                                    setMemberChoices((current) => ({
                                      ...current,
                                      [member.presetKey]: next,
                                    }))
                                  }
                                  onEnableConnector={(id) => {
                                    void ensureConnectorEnabled(id);
                                  }}
                                />
                              );
                            })}
                          </tbody>
                        </table>
                        {changedOverrideCount > 0 && (
                          <div className="px-3 py-2">
                            <button
                              type="button"
                              onClick={() => setMemberChoices({})}
                              className="font-body text-sm font-medium text-moss-700 underline-offset-2 hover:underline"
                            >
                              {INIT_COPY.resetOverrides}
                            </button>
                          </div>
                        )}
                      </div>
                    </details>
                  )}
                </>
              )}
              {preview.data?.status === 'none' && (
                <>
                  <ConnectorStatusPanel
                    connectors={listedConnectors}
                    checkingAgain={checkingAgain}
                    onCheckAgain={() => void handleCheckAgain()}
                  />
                  <p className="font-body text-sm text-text-secondary">{INIT_COPY.noReadyLater}</p>
                </>
              )}
            </div>
          )}

          {error && (
            <p
              role="alert"
              className="rounded-md bg-danger-muted px-3 py-2 font-body text-sm text-danger"
            >
              {error}
            </p>
          )}

          <div className="flex justify-end gap-2 pt-1">
            <button
              type="button"
              onClick={onSkip}
              className="mr-auto rounded-md border border-border px-4 py-2 font-body text-sm text-text-secondary transition-colors duration-fast hover:border-bark-300 hover:text-text-primary"
            >
              {INIT_COPY.skip}
            </button>
            {step > 0 && (
              <button
                type="button"
                onClick={() => {
                  setError(null);
                  setStep((current) => (current === 2 ? 1 : 0));
                }}
                className="rounded-md border border-border px-4 py-2 font-body text-sm text-text-secondary transition-colors duration-fast hover:border-bark-300 hover:text-text-primary"
              >
                {INIT_COPY.back}
              </button>
            )}
            {step < 2 ? (
              <button
                type="submit"
                disabled={step === 0 ? !repositoryReady : !boardName.trim()}
                className="rounded-md bg-moss-600 px-4 py-2 font-body text-sm font-medium text-paper-50 transition-colors duration-fast hover:bg-moss-700 disabled:opacity-60"
              >
                {INIT_COPY.next}
              </button>
            ) : (
              <button
                type="submit"
                disabled={!createReady || confirm.isPending || preview.data?.status === 'checking'}
                className="rounded-md bg-moss-600 px-4 py-2 font-body text-sm font-medium text-paper-50 transition-colors duration-fast hover:bg-moss-700 disabled:opacity-60"
              >
                {confirm.isPending
                  ? INIT_COPY.creating
                  : preview.data?.status === 'none'
                    ? INIT_COPY.createWithoutCli
                    : INIT_COPY.create}
              </button>
            )}
          </div>
        </form>
  );

  if (variant === 'page') {
    if (!open) return null;
    return (
      <section
        aria-labelledby="init-wizard-title"
        className="w-full max-w-lg rounded-xl border border-border bg-surface-raised p-6 text-left shadow-sm"
        data-testid="init-wizard-card"
      >
        <h2
          id="init-wizard-title"
          className="font-display text-xl font-semibold text-text-primary"
        >
          {INIT_COPY.title}
        </h2>
        <p className="mt-1 font-body text-sm text-text-secondary">{INIT_COPY.intro}</p>
        {form}
      </section>
    );
  }

  return (
    <Dialog open={open} onOpenChange={handleOpenChange}>
      <DialogContent className="max-w-lg">
        <DialogTitle>{INIT_COPY.title}</DialogTitle>
        <DialogDescription className="mt-1">{INIT_COPY.intro}</DialogDescription>
        {form}
      </DialogContent>
    </Dialog>
  );
}

function MemberOverrideRow({
  memberName,
  presetKey,
  choice,
  readyConnectors,
  teamDefaultLabel,
  teamModelGroups,
  modelsUnlocked,
  onChoice,
  onEnableConnector,
}: {
  memberName: string;
  presetKey: string;
  choice: MemberChoice;
  readyConnectors: { id: string; displayName: string }[];
  teamDefaultLabel: string;
  teamModelGroups: ModelGroup[];
  modelsUnlocked: boolean;
  onChoice: (choice: MemberChoice) => void;
  onEnableConnector: (id: string) => void;
}) {
  const overrideId =
    choice.connectorId !== SAME_AS_TEAM ? choice.connectorId : undefined;
  const overrideConnector = readyConnectors.find(
    (connector) => connector.id === overrideId,
  );
  const overrideModels = useConnectorModels(
    overrideId && modelsUnlocked ? overrideId : undefined,
  );
  const usingOverrideCli = Boolean(overrideId);
  const modelGroups = usingOverrideCli ? overrideModels.groups : teamModelGroups;
  const defaultLabel = usingOverrideCli
    ? connectorDefaultModelLabel(overrideConnector?.displayName ?? overrideId ?? 'CLI')
    : teamDefaultLabel;

  return (
    <tr className="border-t border-border">
      <td className="px-3 py-2 font-body text-bark-900">{memberName}</td>
      <td className="px-2 py-2">
        <select
          aria-label={`${memberName} CLI`}
          value={choice.connectorId}
          onChange={(event) => {
            const nextId = event.target.value;
            if (nextId === SAME_AS_TEAM) {
              onChoice({ connectorId: SAME_AS_TEAM, modelValue: SAME_AS_TEAM });
              return;
            }
            // Other CLI defaults to that CLI's model, not the team's.
            onChoice({ connectorId: nextId, modelValue: MEMBER_CLI_DEFAULT });
            onEnableConnector(nextId);
          }}
          className="field-control w-full px-2 py-2 font-body text-sm"
        >
          <option value={SAME_AS_TEAM}>{INIT_COPY.sameAsTeam}</option>
          {readyConnectors.map((connector) => (
            <option key={connector.id} value={connector.id}>
              {connector.displayName}
            </option>
          ))}
        </select>
      </td>
      <td className="px-2 py-2">
        <select
          aria-label={`${memberName} model`}
          value={choice.modelValue}
          onChange={(event) =>
            onChoice({ ...choice, modelValue: event.target.value })
          }
          className="field-control w-full px-2 py-2 font-body text-sm"
        >
          {!usingOverrideCli && (
            <option value={SAME_AS_TEAM}>{INIT_COPY.sameAsTeam}</option>
          )}
          <option value={MEMBER_CLI_DEFAULT}>{defaultLabel}</option>
          {modelGroups.map((group) =>
            group.models.map((entry) => (
              <option
                key={`${presetKey}:${group.provider}:${entry.id}`}
                value={encodeModelValue(group.provider, entry.id)}
              >
                {entry.name || entry.id}
              </option>
            )),
          )}
        </select>
      </td>
    </tr>
  );
}

function Field({
  id,
  label,
  value,
  onChange,
}: {
  id: string;
  label: string;
  value: string;
  onChange: (value: string) => void;
}) {
  return (
    <div>
      <label htmlFor={id} className="mb-1 block font-body text-sm font-medium text-bark-800">
        {label}
      </label>
      <input
        id={id}
        type="text"
        value={value}
        onChange={(event) => onChange(event.target.value)}
        className="field-control w-full px-3 py-2 font-body text-sm"
      />
    </div>
  );
}

function verificationLabel(status: string | null): string | null {
  switch (status) {
    case 'ready':
      return INIT_COPY.pathReady;
    case 'path_missing':
      return INIT_COPY.pathMissing;
    case 'not_git_repo':
      return INIT_COPY.notGitRepo;
    case 'error':
      return INIT_COPY.pathError;
    default:
      return null;
  }
}

function readinessDotClass(readiness: ConnectorReadiness | null | undefined): string {
  switch (readiness) {
    case 'ready':
      return 'bg-success';
    case 'found_not_signed_in':
    case 'found':
      return 'bg-warning';
    default:
      return 'bg-text-muted';
  }
}

function readinessStatusClass(readiness: ConnectorReadiness | null | undefined): string {
  switch (readiness) {
    case 'ready':
      return 'text-success';
    case 'found_not_signed_in':
    case 'found':
      return 'text-warning';
    default:
      return 'text-text-muted';
  }
}

function rowHint(connector: Connector): string | null {
  if (connector.readiness === 'found_not_signed_in') {
    return notSignedInHint(connector.displayName);
  }
  return signInUncheckedHint(connector.id, connector.readiness);
}

function ConnectorStatusPanel({
  connectors,
  checkingAgain,
  onCheckAgain,
}: {
  connectors: Connector[];
  checkingAgain: boolean;
  onCheckAgain: () => void;
}) {
  return (
    <div className="space-y-3">
      <p className="font-body text-sm text-text-secondary">{INIT_COPY.noReady}</p>
      <div className="flex items-center justify-between gap-2">
        <h3 className="font-body text-sm font-medium text-bark-800">{INIT_COPY.agentClis}</h3>
        <Button
          type="button"
          variant="secondary"
          onClick={onCheckAgain}
          disabled={checkingAgain}
        >
          {checkingAgain ? INIT_COPY.checkingAgain : INIT_COPY.checkAgain}
        </Button>
      </div>
      <ul className="divide-y divide-border rounded-md border border-border">
        {connectors.map((connector) => {
          const label = readinessLabel(connector.readiness) ?? INIT_COPY.checkingAgain;
          const hint = rowHint(connector);
          return (
            <li key={connector.id} className="px-3 py-2">
              <div className="flex items-center gap-2">
                <span
                  aria-hidden
                  className={cn(
                    'h-2 w-2 shrink-0 rounded-full',
                    readinessDotClass(connector.readiness),
                  )}
                />
                <span className="min-w-0 flex-1 truncate font-body text-sm text-bark-900">
                  {connector.displayName}
                </span>
                <span
                  className={cn(
                    'shrink-0 font-body text-xs',
                    readinessStatusClass(connector.readiness),
                  )}
                >
                  {label}
                </span>
              </div>
              {hint && (
                <p className="mt-1 pl-4 font-body text-xs text-text-muted">{hint}</p>
              )}
            </li>
          );
        })}
      </ul>
      <p className="font-body text-xs">
        <a
          href={INSTALL_GUIDE_URL}
          target="_blank"
          rel="noreferrer"
          className="font-medium text-moss-700 underline-offset-2 hover:underline"
        >
          {INIT_COPY.installGuide}
        </a>
      </p>
    </div>
  );
}
