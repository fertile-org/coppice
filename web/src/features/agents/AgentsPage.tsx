import { useEffect, useRef, useState } from 'react';
import { useSearchParams } from 'react-router-dom';
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogTitle,
} from '../../components/ui/dialog';
import { useToast } from '../../components/ToastProvider';
import { parseApiErrorMessage } from '../../lib/api';
import { turnedOnToast } from '../tools/connectorCopy';
import { isAssignable } from '../plugins/assignable';
import { usePlugins } from '../plugins/usePlugins';
import {
  AgentForm,
  agentToFormValues,
  listFromLines,
  type AgentFormValues,
  type PluginAssignmentState,
} from './AgentForm';
import {
  useAgentsRoster,
  useAgentPlugins,
  useConnectors,
  useSetAgentPlugins,
  useUpdateAgent,
  useUpdateAgentMutation,
  type Agent,
  type ConnectorOption,
} from './useAgents';
import { KnowledgeCompactionCard } from './KnowledgeCompactionCard';
import { useKnowledgeSettings } from '../settings/useKnowledgeSettings';
import { AGENT_COPY } from './copy';

function formatDate(iso: string): string {
  const date = new Date(iso);
  if (Number.isNaN(date.getTime())) return '';
  return date.toLocaleDateString(undefined, {
    month: 'short',
    day: 'numeric',
    year: 'numeric',
  });
}

function sameIds(a: string[], b: string[]): boolean {
  if (a.length !== b.length) return false;
  const set = new Set(a);
  return b.every((id) => set.has(id));
}

function HealthBadge({
  health,
  detail,
}: {
  health: Agent['health'];
  detail?: string | null;
}) {
  const labels = {
    unknown: { text: 'Unknown', className: 'bg-bark-100 text-bark-600' },
    healthy: { text: 'Healthy', className: 'bg-moss-100 text-moss-800' },
    missing_config: { text: 'Missing config', className: 'bg-amber-100 text-amber-900' },
    unhealthy: { text: 'Unhealthy', className: 'bg-danger-muted text-danger' },
  };
  const { text, className } = labels[health];
  return (
    <span
      title={detail ?? undefined}
      className={`inline-flex rounded-full px-2 py-0.5 font-body text-xs font-medium ${className}`}
    >
      {text}
    </span>
  );
}

function EditAgentDialog({
  open,
  agent,
  onClose,
  connectorOptions,
  preselectPluginId,
}: {
  open: boolean;
  agent: Agent;
  onClose: () => void;
  connectorOptions: ConnectorOption[];
  preselectPluginId?: string;
}) {
  const [values, setValues] = useState<AgentFormValues>(() =>
    agentToFormValues(agent),
  );
  const [error, setError] = useState<string | null>(null);
  const updateAgent = useUpdateAgent(agent.id);
  const toast = useToast();
  const {
    data: assignedPluginIds,
    error: assignedPluginsError,
    isSuccess: assignedPluginsLoaded,
  } = useAgentPlugins(agent.id);
  const setAgentPlugins = useSetAgentPlugins();
  const pluginAssignment: PluginAssignmentState = assignedPluginsLoaded
    ? { status: 'ready' }
    : assignedPluginsError
      ? {
          status: 'error',
          message: parseApiErrorMessage(assignedPluginsError, 'please try again.'),
        }
      : { status: 'loading' };

  const pluginsPrefilled = useRef(false);

  useEffect(() => {
    setValues((prev) => ({
      ...agentToFormValues(agent),
      pluginIds: prev.pluginIds,
    }));
    setError(null);
  }, [agent]);

  useEffect(() => {
    if (!assignedPluginIds || pluginsPrefilled.current) return;
    pluginsPrefilled.current = true;
    const pluginIds =
      preselectPluginId && !assignedPluginIds.includes(preselectPluginId)
        ? [...assignedPluginIds, preselectPluginId]
        : assignedPluginIds;
    setValues((prev) => ({ ...prev, pluginIds }));
  }, [assignedPluginIds, preselectPluginId]);

  async function handleSubmit(formValues: AgentFormValues) {
    setError(null);
    try {
      const agent = await updateAgent.mutateAsync({
        name: formValues.name.trim(),
        responsibilities: listFromLines(formValues.responsibilities),
        systemPrompt: formValues.systemPrompt,
        connector: formValues.connector,
        modelProvider: formValues.modelProvider.trim() ? formValues.modelProvider.trim() : null,
        model: formValues.model.trim() ? formValues.model.trim() : null,
        thinkingLevel: formValues.thinkingLevel || null,
        browserActionsEnabled: formValues.browserActionsEnabled,
        browserSiteAllowlist: formValues.browserSiteAllowlist,
        enabled: formValues.enabled,
      });
      if (agent.connectorTurnedOn?.displayName) {
        toast.success(turnedOnToast(agent.connectorTurnedOn.displayName));
      }
    } catch {
      setError('Unable to save agent.');
      return;
    }
    if (assignedPluginIds && !sameIds(assignedPluginIds, formValues.pluginIds)) {
      try {
        await setAgentPlugins.mutateAsync({
          agentId: agent.id,
          pluginIds: formValues.pluginIds,
        });
      } catch (err) {
        setError(
          `Agent saved, but plugins could not be updated: ${parseApiErrorMessage(
            err,
            'please try again.',
          )}`,
        );
        return;
      }
    }
    onClose();
  }

  return (
    <Dialog open={open} onOpenChange={(next) => !next && onClose()}>
      <DialogContent className="flex max-h-[90vh] max-w-3xl flex-col overflow-hidden">
        <AgentForm
          mode="edit"
          values={values}
          onChange={setValues}
          onSubmit={handleSubmit}
          onCancel={onClose}
          connectorOptions={connectorOptions}
          isPending={updateAgent.isPending || setAgentPlugins.isPending}
          error={error}
          pluginAssignment={pluginAssignment}
          focusPlugins={Boolean(preselectPluginId)}
          header={
            <>
              <DialogTitle>Edit agent</DialogTitle>
              <DialogDescription className="mt-1">
                Update {agent.name}&apos;s configuration. Role is fixed.
              </DialogDescription>
            </>
          }
        />
      </DialogContent>
    </Dialog>
  );
}

function PluginDeepLinkBanner({
  pluginName,
  onDone,
}: {
  pluginName: string | null;
  onDone: () => void;
}) {
  return (
    <div
      data-testid="plugin-deeplink-banner"
      className={[
        'mt-6 flex flex-wrap items-center justify-between gap-3 rounded-lg border px-4 py-3 font-body text-sm',
        pluginName
          ? 'border-accent-muted bg-accent-muted/40 text-text-primary'
          : 'border-warning-muted bg-warning-muted/30 text-text-secondary',
      ].join(' ')}
    >
      {pluginName ? (
        <p>
          Adding <span className="font-mono font-medium">{pluginName}</span>: click Edit on
          an agent, then Save.
        </p>
      ) : (
        <p>That plugin is not enabled or not available, so nothing is pre-selected.</p>
      )}
      <button
        type="button"
        onClick={onDone}
        className="rounded-md border border-border px-2.5 py-1 text-xs text-text-secondary transition-colors duration-fast hover:text-text-primary"
      >
        Done
      </button>
    </div>
  );
}

/** Model and thinking level under the connector name. The level shows only where it applies. */
function agentModelLine(agent: Agent, thinkingLevelApplies: boolean): string | null {
  const parts: string[] = [];
  if (agent.modelProvider && agent.model) parts.push(`${agent.modelProvider}/${agent.model}`);
  else if (agent.model) parts.push(agent.model);
  if (thinkingLevelApplies && agent.thinkingLevel) {
    parts.push(AGENT_COPY.thinkingLevelInTable.replaceAll('{level}', agent.thinkingLevel));
  }
  return parts.length > 0 ? parts.join(' · ') : null;
}

function AgentRow({
  agent,
  thinkingLevelApplies,
  isCompactor,
  onEdit,
  onToggleEnabled,
  toggling,
}: {
  agent: Agent;
  thinkingLevelApplies: boolean;
  isCompactor: boolean;
  onEdit: (agent: Agent) => void;
  onToggleEnabled: (agent: Agent) => void;
  toggling: boolean;
}) {
  const modelLine = agentModelLine(agent, thinkingLevelApplies);
  return (
    <tr
      tabIndex={0}
      aria-label={`Edit ${agent.role}`}
      onClick={() => onEdit(agent)}
      onKeyDown={(e) => {
        if (e.target === e.currentTarget && (e.key === 'Enter' || e.key === ' ')) {
          e.preventDefault();
          onEdit(agent);
        }
      }}
      className="cursor-pointer border-b border-border transition-colors duration-fast last:border-b-0 hover:bg-paper-100 focus-visible:bg-paper-100 focus-visible:outline-none"
    >
      <td className="px-4 py-3">
        <div className="flex flex-wrap items-center gap-2 font-body text-sm font-medium text-text-primary">
          {agent.role}
          {isCompactor && (
            <span className="inline-flex rounded-full bg-accent-muted px-2 py-0.5 font-body text-xs font-medium text-accent">
              Knowledge compactor
            </span>
          )}
        </div>
        {agent.presetSource && (
          <div className="mt-0.5 font-mono text-xs text-text-muted">
            {agent.presetSource}
          </div>
        )}
      </td>
      <td className="px-4 py-3 font-body text-sm text-text-secondary">
        <div>{agent.connector}</div>
        {modelLine && (
          <div className="mt-0.5 font-mono text-xs text-text-muted">{modelLine}</div>
        )}
      </td>
      <td className="px-4 py-3">
        <span
          className={[
            'inline-flex rounded-full px-2 py-0.5 font-body text-xs font-medium',
            agent.enabled
              ? 'bg-moss-100 text-moss-800'
              : 'bg-bark-100 text-bark-500',
          ].join(' ')}
        >
          {agent.enabled ? 'On' : 'Off'}
        </span>
      </td>
      <td className="px-4 py-3">
        {agent.enabled ? (
          <HealthBadge health={agent.health} detail={agent.healthDetail} />
        ) : (
          <span className="font-body text-sm text-text-muted">—</span>
        )}
      </td>
      <td className="px-4 py-3">
        <div className="flex items-center justify-end gap-2">
          <button
            type="button"
            onClick={(e) => {
              e.stopPropagation();
              onToggleEnabled(agent);
            }}
            disabled={toggling}
            className="rounded-md border border-border px-2.5 py-1 font-body text-xs text-text-secondary transition-colors duration-fast hover:text-text-primary disabled:opacity-50"
          >
            {agent.enabled ? 'Turn off' : 'Turn on'}
          </button>
          <button
            type="button"
            onClick={(e) => {
              e.stopPropagation();
              onEdit(agent);
            }}
            className="rounded-md border border-border px-2.5 py-1 font-body text-xs text-text-secondary transition-colors duration-fast hover:text-text-primary"
          >
            Edit
          </button>
        </div>
      </td>
    </tr>
  );
}

export function AgentsPage() {
  const { data: agentsData, isLoading, isError, refetch } = useAgentsRoster();
  const agents = agentsData?.items;
  const archived = agentsData?.archived ?? [];
  const { data: connectorOptions = [] } = useConnectors();
  const [editingAgent, setEditingAgent] = useState<Agent | null>(null);
  const [editOpen, setEditOpen] = useState(false);
  const [editSession, setEditSession] = useState(0);
  const [togglingId, setTogglingId] = useState<string | null>(null);
  const updateAgentMutation = useUpdateAgentMutation();
  const { data: knowledgeSettings } = useKnowledgeSettings();
  const compactorId = knowledgeSettings?.compactionAgentId ?? null;
  const [searchParams, setSearchParams] = useSearchParams();
  const deepLinkPluginId = searchParams.get('plugin');
  const { data: plugins, isLoading: pluginsLoading } = usePlugins();
  const deepLinkPlugin = deepLinkPluginId
    ? plugins?.find((p) => p.id === deepLinkPluginId && isAssignable(p))
    : undefined;

  function clearDeepLink() {
    setSearchParams(
      (prev) => {
        const next = new URLSearchParams(prev);
        next.delete('plugin');
        return next;
      },
      { replace: true },
    );
  }

  function openEdit(agent: Agent) {
    setEditingAgent(agent);
    setEditSession((n) => n + 1);
    setEditOpen(true);
  }

  async function toggleEnabled(agent: Agent) {
    setTogglingId(agent.id);
    try {
      await updateAgentMutation.mutateAsync({
        agentId: agent.id,
        body: { enabled: !agent.enabled },
      });
    } catch {
      // list refetches on success
    } finally {
      setTogglingId(null);
    }
  }

  return (
    <div>
      <div>
        <h1 className="font-display text-2xl font-semibold text-bark-900">
          Agents
        </h1>
        <p className="mt-2 max-w-xl font-body text-text-secondary">
          Your team has eight fixed roles. Choose each role&apos;s CLI, model and
          instructions, or turn a role off.
        </p>
      </div>

      {deepLinkPluginId && !pluginsLoading && (
        <PluginDeepLinkBanner
          pluginName={deepLinkPlugin?.name ?? null}
          onDone={clearDeepLink}
        />
      )}

      {isLoading && (
        <p className="mt-10 font-body text-sm text-text-muted">
          Loading agents…
        </p>
      )}

      {isError && (
        <div className="mt-10 rounded-lg border border-danger-muted bg-danger-muted/50 p-4">
          <p className="font-body text-sm text-danger">Couldn&apos;t load agents.</p>
          <button
            type="button"
            onClick={() => void refetch()}
            className="mt-2 font-body text-sm font-medium text-moss-700 underline-offset-2 hover:underline"
          >
            Try again
          </button>
        </div>
      )}

      {!isLoading && !isError && agents && (
        <KnowledgeCompactionCard agents={agents} />
      )}

      {!isLoading && !isError && agents && agents.length > 0 && (
        <div className="mt-8 overflow-hidden rounded-xl border border-border bg-surface-raised shadow-card">
          <table className="w-full text-left">
            <thead>
              <tr className="border-b border-border bg-paper-100">
                <th className="px-4 py-3 font-body text-xs font-medium uppercase tracking-wide text-text-muted">
                  Role
                </th>
                <th className="px-4 py-3 font-body text-xs font-medium uppercase tracking-wide text-text-muted">
                  CLI · model
                </th>
                <th className="px-4 py-3 font-body text-xs font-medium uppercase tracking-wide text-text-muted">
                  Status
                </th>
                <th className="px-4 py-3 font-body text-xs font-medium uppercase tracking-wide text-text-muted">
                  Health
                </th>
                <th className="px-4 py-3" />
              </tr>
            </thead>
            <tbody>
              {agents.map((agent) => (
                <AgentRow
                  key={agent.id}
                  agent={agent}
                  thinkingLevelApplies={
                    connectorOptions.find((option) => option.id === agent.connector)?.caps
                      ?.thinkingLevel === true
                  }
                  isCompactor={agent.id === compactorId}
                  onEdit={openEdit}
                  onToggleEnabled={(a) => void toggleEnabled(a)}
                  toggling={togglingId === agent.id}
                />
              ))}
            </tbody>
          </table>
        </div>
      )}

      {!isLoading && !isError && archived.length > 0 && (
        <details className="mt-8">
          <summary className="flex min-h-11 cursor-pointer items-center font-body text-sm text-text-secondary">
            Archived agents ({archived.length}): kept so old runs and chats still show who
            did the work
          </summary>
          <div className="mt-3 overflow-hidden rounded-xl border border-border bg-surface-raised shadow-card">
            <table className="w-full text-left">
              <tbody>
                {archived.map((agent) => (
                  <tr key={agent.id} className="border-b border-border last:border-b-0">
                    <td className="px-4 py-3">
                      <div className="font-body text-sm font-medium text-text-primary">
                        {agent.role}
                      </div>
                      <div className="mt-0.5 font-mono text-xs text-text-muted">
                        {agent.presetSource ?? 'custom'}
                        {agent.archivedAt ? ` · archived ${formatDate(agent.archivedAt)}` : ''}
                      </div>
                    </td>
                    <td className="px-4 py-3 font-body text-xs text-text-muted">Read-only</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </details>
      )}

      {editingAgent && (
        <EditAgentDialog
          key={`${editingAgent.id}:${editSession}`}
          open={editOpen}
          agent={editingAgent}
          onClose={() => setEditOpen(false)}
          connectorOptions={connectorOptions}
          preselectPluginId={deepLinkPlugin?.id}
        />
      )}
    </div>
  );
}
