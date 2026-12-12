import { useEffect, useState } from 'react';
import { Button } from '../../components/ui/button';
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogTitle,
} from '../../components/ui/dialog';
import { parseApiErrorMessage } from '../../lib/api';
import type { PluginTestResult, PluginTestTool } from '../../lib/schemas/plugin';
import { useAgents } from '../agents/useAgents';
import {
  COMPOSIO_MCP_PRESET,
  MCP_SERVER_COPY,
  PLUGIN_COPY,
} from './copy';
import {
  useCreateMcpServer,
  useSetPluginAgents,
  useSetPluginEnabled,
  useSetPluginSettingsById,
  useTestPluginById,
} from './usePlugins';

const SLUG_RE = /^[a-z0-9]+(?:-[a-z0-9]+)*$/;

type Step = 'connect' | 'test' | 'agents';

type HeaderRow = { id: string; name: string; value: string };

export type AddMcpServerMode = 'generic' | 'composio';

interface AddMcpServerDialogProps {
  open: boolean;
  mode: AddMcpServerMode;
  onClose: () => void;
  onEnabled: (pluginName: string, agentNames: string[]) => void;
}

function newHeaderRow(name = '', value = ''): HeaderRow {
  return { id: crypto.randomUUID(), name, value };
}

function isHttpUrl(value: string): boolean {
  try {
    const parsed = new URL(value);
    return parsed.protocol === 'https:' || parsed.protocol === 'http:';
  } catch {
    return false;
  }
}

function collectTools(result: PluginTestResult): PluginTestTool[] {
  return result.servers.flatMap((server) => server.tools);
}

function firstTestError(result: PluginTestResult): string | null {
  return result.servers.find((server) => server.status === 'error')?.error ?? null;
}

function settingKeyFromHeader(name: string): string {
  return name
    .toUpperCase()
    .replace(/[^A-Z0-9]+/g, '_')
    .replace(/^_|_$/g, '');
}

export function AddMcpServerDialog({
  open,
  mode,
  onClose,
  onEnabled,
}: AddMcpServerDialogProps) {
  const composio = mode === 'composio';
  const [step, setStep] = useState<Step>('connect');
  const [name, setName] = useState(composio ? COMPOSIO_MCP_PRESET.name : '');
  const [url, setUrl] = useState(composio ? COMPOSIO_MCP_PRESET.url : '');
  const [headers, setHeaders] = useState<HeaderRow[]>(() =>
    composio
      ? [newHeaderRow(COMPOSIO_MCP_PRESET.headerName, '')]
      : [newHeaderRow()],
  );
  const [composioKey, setComposioKey] = useState('');
  const [pluginId, setPluginId] = useState<string | null>(null);
  const [pluginName, setPluginName] = useState('');
  const [tools, setTools] = useState<PluginTestTool[]>([]);
  const [selectedAgentIds, setSelectedAgentIds] = useState<string[]>([]);
  const [fieldError, setFieldError] = useState<string | null>(null);
  const [nameInvalid, setNameInvalid] = useState(false);
  const [urlInvalid, setUrlInvalid] = useState(false);
  const [actionError, setActionError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const create = useCreateMcpServer();
  const setSettings = useSetPluginSettingsById();
  const testPlugin = useTestPluginById();
  const setEnabled = useSetPluginEnabled();
  const setAgents = useSetPluginAgents();
  const { data: agents, isLoading: agentsLoading, isError: agentsError } = useAgents({
    enabled: open && step === 'agents',
  });

  useEffect(() => {
    if (!open) return;
    setStep('connect');
    setName(composio ? COMPOSIO_MCP_PRESET.name : '');
    setUrl(composio ? COMPOSIO_MCP_PRESET.url : '');
    setHeaders(
      composio
        ? [newHeaderRow(COMPOSIO_MCP_PRESET.headerName, '')]
        : [newHeaderRow()],
    );
    setComposioKey('');
    setPluginId(null);
    setPluginName('');
    setTools([]);
    setSelectedAgentIds([]);
    setFieldError(null);
    setNameInvalid(false);
    setUrlInvalid(false);
    setActionError(null);
    setBusy(false);
  }, [open, composio]);

  const title = composio ? COMPOSIO_MCP_PRESET.dialogTitle : MCP_SERVER_COPY.addTitle;

  function headersObject(): Record<string, string> | null {
    if (composio) {
      const key = composioKey.trim();
      if (!key) {
        setFieldError(MCP_SERVER_COPY.keyRequired);
        return null;
      }
      return { [COMPOSIO_MCP_PRESET.headerName]: key };
    }
    const out: Record<string, string> = {};
    for (const row of headers) {
      const headerName = row.name.trim();
      const value = row.value;
      if (!headerName && !value.trim()) continue;
      if (!headerName) {
        setFieldError(MCP_SERVER_COPY.headerNameRequired);
        return null;
      }
      if (!value.trim()) {
        setFieldError(MCP_SERVER_COPY.headerValueRequired);
        return null;
      }
      out[headerName] = value;
    }
    return out;
  }

  function validateConnect(): boolean {
    setFieldError(null);
    setNameInvalid(false);
    setUrlInvalid(false);
    if (!composio) {
      if (!SLUG_RE.test(name.trim())) {
        setNameInvalid(true);
        setFieldError(MCP_SERVER_COPY.invalidName);
        return false;
      }
      if (!isHttpUrl(url.trim())) {
        setUrlInvalid(true);
        setFieldError(MCP_SERVER_COPY.invalidUrl);
        return false;
      }
    }
    return headersObject() !== null;
  }

  async function runTest(id: string): Promise<boolean> {
    setActionError(null);
    setStep('test');
    try {
      const result = await testPlugin.mutateAsync(id);
      const err = firstTestError(result);
      if (err) {
        setActionError(err);
        return false;
      }
      setTools(collectTools(result));
      setStep('agents');
      return true;
    } catch (err) {
      setActionError(parseApiErrorMessage(err, 'Test failed.'));
      return false;
    }
  }

  async function handleConnectAndTest() {
    if (!validateConnect()) return;
    const hdrs = headersObject();
    if (!hdrs) return;
    setBusy(true);
    setActionError(null);
    try {
      const created = await create.mutateAsync({
        name: (composio ? COMPOSIO_MCP_PRESET.name : name).trim(),
        url: (composio ? COMPOSIO_MCP_PRESET.url : url).trim(),
        headers: hdrs,
      });
      setPluginId(created.id);
      setPluginName(created.name);
      await runTest(created.id);
    } catch (err) {
      setActionError(parseApiErrorMessage(err, 'Unable to create the MCP server.'));
    } finally {
      setBusy(false);
    }
  }

  async function handleSaveAndTestAgain() {
    if (!pluginId) return;
    const hdrs = headersObject();
    if (!hdrs) return;
    setBusy(true);
    setActionError(null);
    try {
      const values: Record<string, string> = {};
      for (const [headerName, value] of Object.entries(hdrs)) {
        values[settingKeyFromHeader(headerName)] = value;
      }
      await setSettings.mutateAsync({ id: pluginId, values });
      await runTest(pluginId);
    } catch (err) {
      setActionError(parseApiErrorMessage(err, 'Unable to update settings.'));
    } finally {
      setBusy(false);
    }
  }

  async function handleEnable() {
    if (!pluginId) return;
    setBusy(true);
    setActionError(null);
    try {
      await setAgents.mutateAsync({
        id: pluginId,
        mode: 'explicit',
        agentIds: selectedAgentIds,
      });
      await setEnabled.mutateAsync({ id: pluginId, enabled: true });
      const names =
        agents
          ?.filter((agent) => selectedAgentIds.includes(agent.id))
          .map((agent) => agent.name) ?? [];
      onEnabled(pluginName || name, names);
      onClose();
    } catch (err) {
      setActionError(parseApiErrorMessage(err, 'Unable to enable the plugin.'));
    } finally {
      setBusy(false);
    }
  }

  function toggleAgent(id: string, checked: boolean) {
    setSelectedAgentIds((prev) =>
      checked ? [...prev, id] : prev.filter((existing) => existing !== id),
    );
  }

  const visibleTools = tools.slice(0, 2);
  const moreTools = tools.length - visibleTools.length;

  return (
    <Dialog
      open={open}
      onOpenChange={(next) => {
        if (!next && !busy) onClose();
      }}
    >
      <DialogContent className="max-w-lg" showCloseButton={!busy}>
        <DialogTitle>{title}</DialogTitle>
        <DialogDescription className="sr-only">{title}</DialogDescription>
        <div
          className="mt-3 flex flex-wrap gap-3 font-body text-sm text-text-muted"
          aria-label="Dialog steps"
        >
          <span className={step === 'connect' ? 'font-medium text-bark-900' : undefined}>
            {MCP_SERVER_COPY.stepConnect}
          </span>
          <span className={step === 'test' ? 'font-medium text-bark-900' : undefined}>
            {MCP_SERVER_COPY.stepTest}
          </span>
          <span className={step === 'agents' ? 'font-medium text-bark-900' : undefined}>
            {MCP_SERVER_COPY.stepAgents}
          </span>
        </div>

        {step === 'connect' && (
          <div className="mt-4 space-y-3">
            {composio ? (
              <>
                <p className="font-body text-sm text-text-secondary">
                  {COMPOSIO_MCP_PRESET.keyHelp}{' '}
                  <a
                    href={COMPOSIO_MCP_PRESET.dashboardUrl}
                    target="_blank"
                    rel="noreferrer"
                    className="font-medium text-moss-700 underline-offset-2 hover:underline"
                  >
                    ↗
                  </a>
                </p>
                <div>
                  <label
                    htmlFor="composio-api-key"
                    className="mb-1 block font-body text-sm font-medium text-bark-800"
                  >
                    {COMPOSIO_MCP_PRESET.keyLabel}
                  </label>
                  <input
                    id="composio-api-key"
                    type="password"
                    autoComplete="off"
                    value={composioKey}
                    onChange={(e) => setComposioKey(e.target.value)}
                    placeholder="Paste your key"
                    className="field-control w-full px-3 py-2 font-mono text-sm"
                  />
                </div>
                <details>
                  <summary className="cursor-pointer font-body text-sm text-text-muted">
                    Connection details
                  </summary>
                  <p className="mt-2 font-body text-sm text-text-muted">
                    Name <code>{COMPOSIO_MCP_PRESET.name}</code> · URL{' '}
                    <code>{COMPOSIO_MCP_PRESET.url}</code> · header{' '}
                    <code>{COMPOSIO_MCP_PRESET.headerName}</code>
                  </p>
                </details>
              </>
            ) : (
              <>
                <div>
                  <label
                    htmlFor="mcp-server-name"
                    className="mb-1 block font-body text-sm font-medium text-bark-800"
                  >
                    Name
                  </label>
                  <input
                    id="mcp-server-name"
                    value={name}
                    aria-invalid={nameInvalid || undefined}
                    onChange={(e) => setName(e.target.value)}
                    className={`field-control w-full px-3 py-2 font-mono text-sm${
                      nameInvalid ? ' border-danger' : ''
                    }`}
                  />
                  <p className="mt-1 font-body text-xs text-text-muted">
                    {MCP_SERVER_COPY.nameHelp}
                  </p>
                </div>
                <div>
                  <label
                    htmlFor="mcp-server-url"
                    className="mb-1 block font-body text-sm font-medium text-bark-800"
                  >
                    Server URL
                  </label>
                  <input
                    id="mcp-server-url"
                    value={url}
                    aria-invalid={urlInvalid || undefined}
                    onChange={(e) => setUrl(e.target.value)}
                    className={`field-control w-full px-3 py-2 font-mono text-sm${
                      urlInvalid ? ' border-danger' : ''
                    }`}
                  />
                </div>
                <div>
                  <p className="mb-1 font-body text-sm font-medium text-bark-800">
                    Headers{' '}
                    <span className="font-normal text-text-muted">(optional)</span>
                  </p>
                  <div className="space-y-2">
                    {headers.map((row) => (
                      <div key={row.id} className="flex flex-wrap gap-2">
                        <input
                          aria-label="Header name"
                          value={row.name}
                          onChange={(e) =>
                            setHeaders((prev) =>
                              prev.map((h) =>
                                h.id === row.id ? { ...h, name: e.target.value } : h,
                              ),
                            )
                          }
                          placeholder="Authorization"
                          className="field-control min-w-[8rem] flex-1 px-3 py-2 font-mono text-sm"
                        />
                        <input
                          aria-label="Header value"
                          type="password"
                          value={row.value}
                          onChange={(e) =>
                            setHeaders((prev) =>
                              prev.map((h) =>
                                h.id === row.id ? { ...h, value: e.target.value } : h,
                              ),
                            )
                          }
                          className="field-control min-w-[10rem] flex-[2] px-3 py-2 font-mono text-sm"
                        />
                        <Button
                          type="button"
                          variant="ghost"
                          aria-label="Remove header"
                          onClick={() =>
                            setHeaders((prev) =>
                              prev.length === 1
                                ? [newHeaderRow()]
                                : prev.filter((h) => h.id !== row.id),
                            )
                          }
                        >
                          ✕
                        </Button>
                      </div>
                    ))}
                  </div>
                  <button
                    type="button"
                    className="mt-2 font-body text-sm text-moss-700"
                    onClick={() => setHeaders((prev) => [...prev, newHeaderRow()])}
                  >
                    + Add header
                  </button>
                </div>
              </>
            )}
            {fieldError && (
              <p role="alert" className="font-body text-sm text-danger">
                {fieldError}
              </p>
            )}
            {actionError && (
              <p role="alert" className="font-body text-sm text-danger">
                {actionError}
              </p>
            )}
            <div className="flex justify-end gap-2 pt-2">
              <Button type="button" variant="secondary" disabled={busy} onClick={onClose}>
                Cancel
              </Button>
              <Button
                type="button"
                loading={busy}
                onClick={() => void handleConnectAndTest()}
              >
                {MCP_SERVER_COPY.connectAndTest}
              </Button>
            </div>
          </div>
        )}

        {step === 'test' && (
          <div className="mt-4 space-y-3">
            <p className="font-body text-sm text-text-secondary">
              {MCP_SERVER_COPY.listingTools(pluginName || name || COMPOSIO_MCP_PRESET.name)}
            </p>
            {actionError && (
              <p role="alert" className="font-body text-sm text-danger">
                {actionError}
              </p>
            )}
            {composio ? (
              <div>
                <label
                  htmlFor="composio-api-key-retry"
                  className="mb-1 block font-body text-sm font-medium text-bark-800"
                >
                  {COMPOSIO_MCP_PRESET.keyLabel}
                </label>
                <input
                  id="composio-api-key-retry"
                  type="password"
                  autoComplete="off"
                  value={composioKey}
                  onChange={(e) => setComposioKey(e.target.value)}
                  className="field-control w-full px-3 py-2 font-mono text-sm"
                />
              </div>
            ) : (
              <div className="space-y-2">
                {headers.map((row) => (
                  <div key={row.id} className="flex flex-wrap gap-2">
                    <input
                      aria-label="Header name"
                      value={row.name}
                      readOnly
                      className="field-control min-w-[8rem] flex-1 px-3 py-2 font-mono text-sm"
                    />
                    <input
                      aria-label="Header value"
                      type="password"
                      value={row.value}
                      onChange={(e) =>
                        setHeaders((prev) =>
                          prev.map((h) =>
                            h.id === row.id ? { ...h, value: e.target.value } : h,
                          ),
                        )
                      }
                      className="field-control min-w-[10rem] flex-[2] px-3 py-2 font-mono text-sm"
                    />
                  </div>
                ))}
              </div>
            )}
            <div className="flex justify-end gap-2 pt-2">
              <Button type="button" variant="secondary" disabled={busy} onClick={onClose}>
                {MCP_SERVER_COPY.closeFixLater}
              </Button>
              <Button
                type="button"
                loading={busy}
                onClick={() => void handleSaveAndTestAgain()}
              >
                {MCP_SERVER_COPY.saveAndTest}
              </Button>
            </div>
          </div>
        )}

        {step === 'agents' && (
          <div className="mt-4 space-y-3">
            <p className="font-body text-sm text-success">
              ✓ {MCP_SERVER_COPY.connected(tools.length)}
            </p>
            {tools.length > 0 && (
              <ul className="list-disc pl-5 font-body text-sm text-text-primary">
                {visibleTools.map((tool) => (
                  <li key={tool.exposedName}>{tool.name}</li>
                ))}
                {moreTools > 0 && (
                  <li className="text-text-muted">+{moreTools} more</li>
                )}
              </ul>
            )}
            <p className="font-body text-sm font-medium text-bark-900">
              {MCP_SERVER_COPY.whichAgents}
            </p>
            {agentsLoading && (
              <p className="font-body text-sm text-text-muted">{PLUGIN_COPY.loadingAgents}</p>
            )}
            {agentsError && (
              <p className="font-body text-sm text-danger">{PLUGIN_COPY.loadAgentsFailed}</p>
            )}
            {agents && agents.length === 0 && (
              <p className="font-body text-sm text-text-muted">{PLUGIN_COPY.noAgentsYet}</p>
            )}
            {agents && agents.length > 0 && (
              <ul className="space-y-1.5">
                {agents.map((agent) => (
                  <li key={agent.id}>
                    <label className="flex items-start gap-2">
                      <input
                        type="checkbox"
                        checked={selectedAgentIds.includes(agent.id)}
                        onChange={(e) => toggleAgent(agent.id, e.target.checked)}
                        className="mt-0.5 h-4 w-4 rounded border-border text-moss-600 focus:ring-moss-500"
                      />
                      <span className="font-body text-sm text-text-primary">{agent.name}</span>
                    </label>
                  </li>
                ))}
              </ul>
            )}
            {actionError && (
              <p role="alert" className="font-body text-sm text-danger">
                {actionError}
              </p>
            )}
            <div className="flex justify-end gap-2 pt-2">
              <Button type="button" loading={busy} onClick={() => void handleEnable()}>
                {MCP_SERVER_COPY.enablePlugin}
              </Button>
            </div>
          </div>
        )}
      </DialogContent>
    </Dialog>
  );
}
