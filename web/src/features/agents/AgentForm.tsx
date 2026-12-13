import { useEffect, useRef, useState, type FormEvent, type ReactNode } from 'react';
import { Link } from 'react-router-dom';
import { Combobox, type ComboboxOption } from '../../components/ui/combobox';
import { DialogFooter } from '../../components/ui/dialog';
import { SignInHelpDialog } from '../connectors/SignInHelpDialog';
import { signedOutMessage } from '../connectors/signInHelp';
import {
  connectorDefaultModelLabel,
  INSTALL_GUIDE_URL,
  NO_READY_CONNECTOR_HINT,
  notOnPathHint,
  readinessLabel,
} from '../tools/connectorCopy';
import type {
  Agent,
  AgentPreset,
  ConnectorOption,
} from './useAgents';
import { NOT_COVERED_BY_PLAN } from '../runs/reportedModel';
import { useUncoveredModels } from '../tools/useUncoveredModels';
import { RefreshModelsButton } from './RefreshModelsButton';
import { useConnectorModels, type ModelGroup } from './useAgents';
import {
  decodeModelValue,
  encodeModelValue,
  CURSOR_MODELS_SIGN_IN,
  modelsFailureExtra,
  modelsUnavailableMessage,
  signedOutModelsConnectorName,
  turnedOffConnectorName,
} from './modelList';
import { AGENT_COPY } from './copy';
import { thinkingLevelSchema, type ThinkingLevel } from '../../lib/schemas/agent';
import { isAssignable } from '../plugins/assignable';
import { PLUGIN_COPY } from '../plugins/copy';
import { usePlugins } from '../plugins/usePlugins';

export interface AgentFormValues {
  name: string;
  role: string;
  responsibilities: string;
  systemPrompt: string;
  connector: string;
  modelProvider: string;
  model: string;
  /** `''` leaves the choice to the CLI. */
  thinkingLevel: ThinkingLevel | '';
  browserActionsEnabled: boolean;
  browserSiteAllowlist: string[];
  enabled: boolean;
  pluginIds: string[];
}

/** Whether the agent's current plugin assignment is known, so picks can be edited. */
export type PluginAssignmentState =
  | { status: 'ready' }
  | { status: 'loading' }
  | { status: 'error'; message: string };

function linesFromList(items: string[]): string {
  return items.join('\n');
}

function listFromLines(text: string): string[] {
  return text
    .split('\n')
    .map((line) => line.trim())
    .filter(Boolean);
}

export function agentToFormValues(agent: Agent): AgentFormValues {
  return {
    name: agent.name,
    role: agent.role,
    responsibilities: linesFromList(agent.responsibilities),
    systemPrompt: agent.systemPrompt,
    connector: agent.connector,
    modelProvider: agent.modelProvider?.trim() ?? '',
    model: agent.model?.trim() ?? '',
    thinkingLevel: agent.thinkingLevel ?? '',
    browserActionsEnabled: agent.browserActionsEnabled ?? false,
    browserSiteAllowlist: [...(agent.browserSiteAllowlist ?? [])],
    enabled: agent.enabled,
    pluginIds: [],
  };
}

export function presetToFormValues(
  preset: AgentPreset,
  name = '',
  connector = '',
): AgentFormValues {
  return {
    name,
    role: preset.role,
    responsibilities: linesFromList(preset.responsibilities),
    systemPrompt: preset.systemPromptTemplate,
    connector,
    modelProvider: '',
    model: '',
    thinkingLevel: '',
    browserActionsEnabled: false,
    browserSiteAllowlist: [],
    enabled: true,
    pluginIds: [],
  };
}

/** Normalize a site chip entry to a bare hostname, or null if unusable. */
export function normalizeBrowserSite(raw: string): string | null {
  const trimmed = raw.trim().toLowerCase();
  if (!trimmed) return null;
  const withoutScheme = trimmed.replace(/^https?:\/\//, '');
  const host = withoutScheme.split(/[/?#]/)[0]?.replace(/:\d+$/, '') ?? '';
  if (!host || !/^[a-z0-9.-]+$/.test(host) || host.startsWith('.') || host.endsWith('.')) {
    return null;
  }
  return host;
}

/** `cursor-agent login` in the Cursor sign-in line is inline code, not backtick characters. */
function cursorSignInLine(line: string) {
  const parts = line.split('`');
  return parts.map((part, index) =>
    index % 2 === 1 ? <code key={index}>{part}</code> : part,
  );
}

function modelPickerOptions({
  defaultLabel,
  groups,
  showGroups,
  modelProvider,
  model,
  uncoveredIds,
}: {
  defaultLabel: string;
  groups: ModelGroup[];
  showGroups: boolean;
  modelProvider: string;
  model: string;
  uncoveredIds: ReadonlySet<string>;
}): ComboboxOption[] {
  const hintFor = (modelId: string) =>
    uncoveredIds.has(modelId) ? NOT_COVERED_BY_PLAN : undefined;
  const options: ComboboxOption[] = [{ value: '', label: defaultLabel }];
  for (const group of groups) {
    for (const entry of group.models) {
      if (!entry.id) continue;
      options.push({
        value: encodeModelValue(group.provider, entry.id),
        label: entry.name || entry.id,
        group: showGroups ? group.provider : undefined,
        hint: hintFor(entry.id),
      });
    }
  }
  const saved = model ? encodeModelValue(modelProvider, model) : '';
  if (saved && !options.some((option) => option.value === saved)) {
    options.push({
      value: saved,
      label: model,
      group: showGroups && modelProvider ? modelProvider : undefined,
      hint: hintFor(model),
    });
  }
  return options;
}

function thinkingLevelPickerOptions(defaultLabel: string): ComboboxOption[] {
  return [
    { value: '', label: defaultLabel },
    ...thinkingLevelSchema.options.map((value) => ({
      value,
      label: AGENT_COPY.thinkingLevelNames[value],
    })),
  ];
}

function connectorOptionLabel(option: ConnectorOption): string {
  const name = option.displayName ?? option.id;
  const status =
    option.enabled === false && (option.readiness === 'ready' || option.readiness === 'found')
      ? 'Turned off'
      : option.enabled === false && option.readiness == null
        ? 'Checking…'
        : readinessLabel(option.readiness);
  return status ? `${name} — ${status}` : name;
}

/**
 * Connectors that can run come first. The rest stay pickable with their status:
 * saving an agent turns its connector on, and a run works once the CLI is set up.
 */
function connectorPickerOptions(connectorOptions: ConnectorOption[]): ComboboxOption[] {
  const usable = connectorOptions.filter((option) => option.enabled !== false);
  const unusable = connectorOptions.filter((option) => option.enabled === false);
  return [...usable, ...unusable].map((option) => ({
    value: option.id,
    label: connectorOptionLabel(option),
  }));
}

function ConnectorHints({
  values,
  connectorOptions,
  onHowToSignIn,
}: {
  values: AgentFormValues;
  connectorOptions: ConnectorOption[];
  onHowToSignIn?: () => void;
}) {
  const selected = connectorOptions.find((option) => option.id === values.connector);
  const name = selected?.displayName ?? selected?.id ?? '';
  const stillChecking = connectorOptions.some(
    (option) => option.id !== 'mock' && option.readiness == null,
  );
  const noneReady =
    connectorOptions.length > 0 &&
    !stillChecking &&
    !connectorOptions.some((option) => option.readiness === 'ready');

  return (
    <>
      {noneReady && (
        <p className="mt-2 font-body text-xs text-text-secondary">{NO_READY_CONNECTOR_HINT}</p>
      )}
      {selected?.readiness === 'not_on_path' && (
        <p className="mt-2 font-body text-xs text-text-secondary">
          {notOnPathHint(name)}{' '}
          <a
            href={INSTALL_GUIDE_URL}
            target="_blank"
            rel="noreferrer"
            className="font-medium text-moss-700 underline-offset-2 hover:underline"
          >
            Install guide
          </a>
        </p>
      )}
      {selected?.readiness === 'found_not_signed_in' && (
        <p className="mt-2 font-body text-xs text-text-secondary">
          {signedOutMessage(name)}
          {selected.signInCommand && onHowToSignIn ? (
            <>
              {' '}
              <button
                type="button"
                className="font-medium text-moss-700 underline-offset-2 hover:underline"
                onClick={onHowToSignIn}
              >
                How to sign in
              </button>
            </>
          ) : null}
        </p>
      )}
    </>
  );
}

interface AgentFormProps {
  mode: 'create' | 'edit';
  values: AgentFormValues;
  onChange: (values: AgentFormValues) => void;
  onSubmit: (values: AgentFormValues) => void | Promise<void>;
  onCancel: () => void;
  connectorOptions: ConnectorOption[];
  isPending?: boolean;
  error?: string | null;
  submitLabel?: string;
  pluginAssignment?: PluginAssignmentState;
  /** Scrolls to and highlights the plugin picker (plugin deep link). */
  focusPlugins?: boolean;
  /** Title / preset controls rendered above the fields in the scroll body. */
  header?: ReactNode;
}

export function AgentForm({
  mode,
  values,
  onChange,
  onSubmit,
  onCancel,
  connectorOptions,
  isPending = false,
  error = null,
  submitLabel,
  pluginAssignment = { status: 'ready' },
  focusPlugins = false,
  header,
}: AgentFormProps) {
  const [localError, setLocalError] = useState<string | null>(null);
  const [signInOpen, setSignInOpen] = useState(false);
  const [siteDraft, setSiteDraft] = useState('');
  const pluginsRef = useRef<HTMLFieldSetElement>(null);
  const showModelFields = values.connector !== 'mock';
  const {
    groups: modelGroups,
    isLoading: modelsLoading,
    isFetching: modelsFetching,
    isError: modelsError,
    detail: modelsErrorDetail,
    errorMessage: modelsErrorMessage,
    refresh: refreshModels,
  } = useConnectorModels(showModelFields ? values.connector : undefined);
  const uncovered = useUncoveredModels(showModelFields ? values.connector : undefined);
  const uncoveredIds = new Set(uncovered.data ?? []);
  const selectedUncovered =
    values.model.trim().length > 0 && uncoveredIds.has(values.model.trim());
  const groupsWithModels = modelGroups.filter((group) =>
    group.models.some((model) => model.id),
  );
  const showModelGroups = groupsWithModels.length > 1;
  const selectedConnector = connectorOptions.find((option) => option.id === values.connector);
  const connectorName =
    selectedConnector?.displayName ?? selectedConnector?.id ?? values.connector;
  const defaultModelLabel = connectorDefaultModelLabel(connectorName);
  const showThinkingLevel = selectedConnector?.caps?.thinkingLevel === true;
  const modelsFailureLine = modelsFailureExtra(values.connector, modelsErrorDetail);
  const turnedOffName = turnedOffConnectorName(modelsErrorMessage);
  const signedOutModelsName = signedOutModelsConnectorName(modelsErrorMessage);
  const { data: plugins, isLoading: pluginsLoading } = usePlugins();
  const assignablePlugins = (plugins ?? []).filter(isAssignable);
  const assignableIds = new Set(assignablePlugins.map((p) => p.id));
  const unavailableAssigned = plugins
    ? values.pluginIds
        .filter((id) => !assignableIds.has(id))
        .map((id) => ({ id, name: plugins.find((p) => p.id === id)?.name ?? id }))
    : [];

  useEffect(() => {
    setLocalError(null);
  }, [values]);

  useEffect(() => {
    if (focusPlugins) pluginsRef.current?.scrollIntoView?.({ block: 'center' });
  }, [focusPlugins]);

  function updateField<K extends keyof AgentFormValues>(
    key: K,
    value: AgentFormValues[K],
  ) {
    onChange({ ...values, [key]: value });
  }

  function handleConnectorChange(connector: string) {
    onChange({ ...values, connector, modelProvider: '', model: '' });
  }

  function handleModelChange(encoded: string) {
    if (!encoded) {
      onChange({ ...values, model: '', modelProvider: '' });
      return;
    }
    const picked = decodeModelValue(encoded);
    if (!picked) return;
    onChange({
      ...values,
      model: picked.model,
      modelProvider: picked.provider,
    });
  }

  function togglePlugin(id: string, checked: boolean) {
    const pluginIds = checked
      ? [...values.pluginIds, id]
      : values.pluginIds.filter((existing) => existing !== id);
    onChange({ ...values, pluginIds });
  }

  async function handleSubmit(e: FormEvent) {
    e.preventDefault();
    if (!values.name.trim()) {
      setLocalError('Name is required.');
      return;
    }
    if (mode === 'edit' && !values.role.trim()) {
      setLocalError('Role is required.');
      return;
    }
    if (!values.connector) {
      setLocalError('Choose a connector.');
      return;
    }
    setLocalError(null);
    const pluginIds = plugins
      ? values.pluginIds.filter((id) => assignableIds.has(id))
      : values.pluginIds;
    // A hidden level would be saved without the user seeing it (the server
    // drops it too). Keep it while the connector list is still loading.
    const thinkingLevel = selectedConnector && !showThinkingLevel ? '' : values.thinkingLevel;
    await onSubmit({ ...values, pluginIds, thinkingLevel });
  }

  const displayError = error ?? localError;
  const signInCommand = selectedConnector?.signInCommand ?? null;
  const signInName =
    signedOutModelsName ??
    (selectedConnector?.readiness === 'found_not_signed_in' ? connectorName : null);

  return (
    <>
    <form
      onSubmit={(e) => void handleSubmit(e)}
      className="flex min-h-0 flex-1 flex-col"
    >
      <div className="min-h-0 flex-1 space-y-4 overflow-y-auto">
        {header}
      <div>
        <label
          htmlFor="agent-name"
          className="mb-1 block font-body text-sm font-medium text-bark-800"
        >
          Name
        </label>
        <input
          id="agent-name"
          type="text"
          required
          value={values.name}
          onChange={(e) => updateField('name', e.target.value)}
          placeholder="e.g. PM Bot"
          className="field-control w-full px-3 py-2 font-body text-sm"
        />
      </div>

      <div>
        <label
          htmlFor="agent-role"
          className="mb-1 block font-body text-sm font-medium text-bark-800"
        >
          Role
        </label>
        <input
          id="agent-role"
          type="text"
          value={values.role}
          onChange={(e) => updateField('role', e.target.value)}
          readOnly
          className="field-control w-full px-3 py-2 font-body text-sm read-only:bg-paper-100 read-only:text-text-secondary"
        />
      </div>

      <fieldset
        ref={pluginsRef}
        disabled={pluginAssignment.status !== 'ready'}
        className={
          focusPlugins ? 'rounded-md p-2 ring-2 ring-accent ring-offset-2' : undefined
        }
      >
        <legend className="mb-1 block font-body text-sm font-medium text-bark-800">
          {AGENT_COPY.skillsHeading}
          <span className="ml-1 font-normal text-text-muted">{AGENT_COPY.skillsHint}</span>
        </legend>
        {pluginAssignment.status === 'loading' && (
          <p className="mb-1.5 font-body text-sm text-text-muted">
            Loading assigned plugins…
          </p>
        )}
        {pluginAssignment.status === 'error' && (
          <p className="mb-1.5 font-body text-sm text-danger">
            Plugin changes are unavailable. Could not load this agent&apos;s
            plugins: {pluginAssignment.message}
          </p>
        )}
        {pluginsLoading ? (
          <p className="font-body text-sm text-text-muted">Loading plugins…</p>
        ) : assignablePlugins.length === 0 && unavailableAssigned.length === 0 ? (
          <p className="font-body text-sm text-text-muted">
            No enabled plugins. Enable plugins on the{' '}
            <Link
              to="/settings/plugins"
              className="font-medium text-moss-700 underline-offset-2 hover:underline"
            >
              Plugins
            </Link>{' '}
            page.
          </p>
        ) : (
          <ul className="space-y-1.5">
            {assignablePlugins.map((plugin) => {
              const skillCount = plugin.skills.filter((skill) => skill.enabled).length;
              return (
                <li key={plugin.id}>
                  <label className="flex items-start gap-2">
                    <input
                      type="checkbox"
                      checked={values.pluginIds.includes(plugin.id)}
                      onChange={(e) => togglePlugin(plugin.id, e.target.checked)}
                      className="mt-0.5 h-4 w-4 rounded border-border text-moss-600 focus:ring-moss-500"
                    />
                    <span className="font-body text-sm text-text-primary">
                      {plugin.name}
                      {skillCount > 0 && (
                        <span className="ml-1 text-text-muted">
                          ({skillCount} {skillCount === 1 ? 'skill' : 'skills'})
                        </span>
                      )}
                    </span>
                  </label>
                </li>
              );
            })}
            {unavailableAssigned.map((plugin) => (
              <li key={plugin.id}>
                <label className="flex items-start gap-2 opacity-70">
                  <input
                    type="checkbox"
                    checked
                    disabled
                    className="mt-0.5 h-4 w-4 rounded border-border"
                  />
                  <span className="font-body text-sm text-text-secondary">
                    {plugin.name}
                    <span className="ml-1 text-amber-900">
                      — unavailable; will be removed on save
                    </span>
                  </span>
                </label>
              </li>
            ))}
          </ul>
        )}
        <p className="mt-2 font-body text-xs text-text-muted">{PLUGIN_COPY.nextRun}</p>
      </fieldset>

      <div>
        <label
          htmlFor="agent-responsibilities"
          className="mb-1 block font-body text-sm font-medium text-bark-800"
        >
          Responsibilities
          <span className="ml-1 font-normal text-text-muted">(one per line)</span>
        </label>
        <textarea
          id="agent-responsibilities"
          rows={3}
          value={values.responsibilities}
          onChange={(e) => updateField('responsibilities', e.target.value)}
          readOnly={mode === 'create'}
          className="field-control w-full resize-y px-3 py-2 font-body text-sm"
        />
      </div>

      <div>
        <label
          htmlFor="agent-system-prompt"
          className="mb-1 block font-body text-sm font-medium text-bark-800"
        >
          System prompt
        </label>
        <textarea
          id="agent-system-prompt"
          rows={20}
          value={values.systemPrompt}
          onChange={(e) => updateField('systemPrompt', e.target.value)}
          className="field-control w-full resize-y px-3 py-2 font-mono text-sm leading-relaxed"
        />
      </div>

      <div>
        <label
          htmlFor="agent-connector"
          className="mb-1 block font-body text-sm font-medium text-bark-800"
        >
          Connector
        </label>
        <Combobox
          id="agent-connector"
          value={values.connector}
          onValueChange={handleConnectorChange}
          searchPlaceholder="Search connectors…"
          options={connectorPickerOptions(connectorOptions)}
        />
        <ConnectorHints
          values={values}
          connectorOptions={connectorOptions}
          onHowToSignIn={
            selectedConnector?.signInCommand ? () => setSignInOpen(true) : undefined
          }
        />
      </div>

      {showModelFields && (
        <div>
          <div className="mb-1 flex items-baseline justify-between gap-3">
            <label
              htmlFor="agent-model"
              className="font-body text-sm font-medium text-bark-800"
            >
              Model
            </label>
            <RefreshModelsButton
              onClick={() => {
                void refreshModels();
              }}
              disabled={modelsLoading || modelsFetching}
            />
          </div>
          <Combobox
            id="agent-model"
            value={
              values.model
                ? encodeModelValue(values.modelProvider, values.model)
                : ''
            }
            onValueChange={handleModelChange}
            disabled={modelsLoading}
            placeholder={modelsLoading ? 'Loading…' : defaultModelLabel}
            searchPlaceholder="Search models…"
            options={modelPickerOptions({
              defaultLabel: defaultModelLabel,
              groups: groupsWithModels,
              showGroups: showModelGroups,
              modelProvider: values.modelProvider,
              model: values.model,
              uncoveredIds,
            })}
          />
          {selectedUncovered && (
            <p className="mt-1 font-body text-xs text-text-muted">{NOT_COVERED_BY_PLAN}</p>
          )}
          {turnedOffName && !modelsLoading && (
            <p className="mt-2 font-body text-xs text-text-secondary">
              {turnedOffName} is turned off. Turn it on in{' '}
              <Link to="/system/connectors" className="font-medium text-moss-700 underline-offset-2 hover:underline">
                Connectors
              </Link>
              .
            </p>
          )}
          {signedOutModelsName &&
            !modelsLoading &&
            selectedConnector?.readiness !== 'found_not_signed_in' && (
            <p className="mt-2 font-body text-xs text-text-secondary">
              {signedOutMessage(signedOutModelsName)}
              {selectedConnector?.signInCommand ? (
                <>
                  {' '}
                  <button
                    type="button"
                    className="font-medium text-moss-700 underline-offset-2 hover:underline"
                    onClick={() => setSignInOpen(true)}
                  >
                    How to sign in
                  </button>
                </>
              ) : null}
            </p>
          )}
          {!turnedOffName &&
            !signedOutModelsName &&
            modelsError &&
            !modelsLoading &&
            groupsWithModels.length === 0 && (
            <div className="mt-2">
              <p className="font-body text-xs text-text-secondary">
                {modelsUnavailableMessage(connectorName)}
              </p>
              {modelsFailureLine && (
                <p className="mt-1 font-body text-xs text-text-muted">
                  {modelsFailureLine === CURSOR_MODELS_SIGN_IN
                    ? cursorSignInLine(modelsFailureLine)
                    : modelsFailureLine}
                </p>
              )}
            </div>
          )}
        </div>
      )}

      {showThinkingLevel && (
        <div>
          <label
            htmlFor="agent-thinking-level"
            className="mb-1 block font-body text-sm font-medium text-bark-800"
          >
            {AGENT_COPY.thinkingLevelLabel}
          </label>
          <Combobox
            id="agent-thinking-level"
            value={values.thinkingLevel}
            onValueChange={(value) =>
              updateField('thinkingLevel', value as AgentFormValues['thinkingLevel'])
            }
            placeholder={defaultModelLabel}
            options={thinkingLevelPickerOptions(defaultModelLabel)}
          />
        </div>
      )}

      <fieldset className="rounded-lg border border-border bg-surface p-3.5">
        <legend className="px-1 font-body text-sm font-medium text-bark-800">
          {AGENT_COPY.browserActionsHeading}
        </legend>
        <div className="flex min-h-11 items-center justify-between gap-3">
          <div>
            <p className="font-body text-sm font-medium text-bark-800">
              {AGENT_COPY.browserActionsToggle}
            </p>
            <p className="font-body text-xs text-text-secondary">
              {values.browserActionsEnabled
                ? AGENT_COPY.browserActionsHintOn
                : AGENT_COPY.browserActionsHintOff}
            </p>
          </div>
          <button
            type="button"
            role="switch"
            aria-checked={values.browserActionsEnabled}
            aria-label={AGENT_COPY.browserActionsToggle}
            onClick={() =>
              updateField('browserActionsEnabled', !values.browserActionsEnabled)
            }
            className={`relative h-[26px] w-11 shrink-0 rounded-full transition-colors duration-fast ${
              values.browserActionsEnabled ? 'bg-moss-600' : 'bg-bark-200'
            }`}
          >
            <span
              className={`absolute top-[3px] h-5 w-5 rounded-full bg-white transition-[left,right] duration-fast ${
                values.browserActionsEnabled ? 'right-[3px]' : 'left-[3px]'
              }`}
            />
          </button>
        </div>
        {values.browserActionsEnabled && (
          <div className="mt-3 space-y-2">
            <div className="flex flex-wrap gap-1.5">
              {values.browserSiteAllowlist.map((host) => (
                <span
                  key={host}
                  className="inline-flex items-center gap-1.5 rounded-full border border-border bg-white py-0.5 pl-2.5 pr-1 font-body text-sm text-bark-800"
                >
                  {host}
                  <button
                    type="button"
                    aria-label={AGENT_COPY.browserSiteRemove.replace('{host}', host)}
                    onClick={() =>
                      updateField(
                        'browserSiteAllowlist',
                        values.browserSiteAllowlist.filter((h) => h !== host),
                      )
                    }
                    className="flex h-8 w-8 items-center justify-center rounded-full text-text-secondary hover:bg-bark-100 hover:text-bark-800"
                  >
                    ×
                  </button>
                </span>
              ))}
            </div>
            <div className="flex flex-wrap items-center gap-2">
              <input
                aria-label={AGENT_COPY.browserSiteAdd}
                value={siteDraft}
                onChange={(e) => setSiteDraft(e.target.value)}
                onKeyDown={(e) => {
                  if (e.key !== 'Enter') return;
                  e.preventDefault();
                  const host = normalizeBrowserSite(siteDraft);
                  if (!host) return;
                  if (!values.browserSiteAllowlist.includes(host)) {
                    updateField('browserSiteAllowlist', [
                      ...values.browserSiteAllowlist,
                      host,
                    ]);
                  }
                  setSiteDraft('');
                }}
                placeholder={AGENT_COPY.browserSitePlaceholder}
                className="min-h-11 min-w-[10rem] flex-1 rounded-lg border border-border bg-white px-2.5 font-body text-sm text-bark-800"
              />
              <button
                type="button"
                onClick={() => {
                  const host = normalizeBrowserSite(siteDraft);
                  if (!host) return;
                  if (!values.browserSiteAllowlist.includes(host)) {
                    updateField('browserSiteAllowlist', [
                      ...values.browserSiteAllowlist,
                      host,
                    ]);
                  }
                  setSiteDraft('');
                }}
                className="min-h-11 rounded-lg border border-border bg-surface px-4 font-body text-sm font-medium text-bark-800 hover:border-bark-300"
              >
                {AGENT_COPY.browserSiteAdd}
              </button>
            </div>
            <p className="font-body text-xs text-text-secondary">
              {AGENT_COPY.browserSiteSubdomains}
            </p>
          </div>
        )}
      </fieldset>

      {mode === 'edit' && (
        <label className="flex items-center gap-2">
          <input
            type="checkbox"
            checked={values.enabled}
            onChange={(e) => updateField('enabled', e.target.checked)}
            className="h-4 w-4 rounded border-border text-moss-600 focus:ring-moss-500"
          />
          <span className="font-body text-sm text-text-primary">Enabled</span>
        </label>
      )}

      {displayError && (
        <p
          role="alert"
          className="rounded-md bg-danger-muted px-3 py-2 font-body text-sm text-danger"
        >
          {displayError}
        </p>
      )}
      </div>

      <DialogFooter>
        <button
          type="button"
          onClick={onCancel}
          disabled={isPending}
          className="rounded-md border border-border px-4 py-2 font-body text-sm text-text-secondary transition-colors duration-fast hover:border-bark-300 hover:text-text-primary disabled:opacity-60"
        >
          Cancel
        </button>
        <button
          type="submit"
          disabled={isPending}
          className="rounded-md bg-moss-600 px-4 py-2 font-body text-sm font-medium text-paper-50 transition-colors duration-fast hover:bg-moss-700 disabled:opacity-60"
        >
          {isPending
            ? 'Saving…'
            : submitLabel ?? (mode === 'create' ? 'Create agent' : 'Save changes')}
        </button>
      </DialogFooter>
    </form>
    {signInOpen && signInName && signInCommand && (
      <SignInHelpDialog
        open
        onOpenChange={setSignInOpen}
        connectorId={values.connector}
        displayName={signInName}
        command={signInCommand}
        onSignedIn={() => {
          void refreshModels();
        }}
      />
    )}
    </>
  );
}

export { listFromLines };
