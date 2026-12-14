import { useQuery, useQueryClient } from '@tanstack/react-query';
import { useEffect, useId, useMemo, useRef, useState } from 'react';
import { Button } from '../../components/ui/button';
import { Input } from '../../components/ui/input';
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from '../../components/ui/select';
import { Switch } from '../../components/ui/switch';
import { ApiError, apiFetch, parseApiErrorMessage } from '../../lib/api';
import { cn } from '../../lib/utils';
import { publishKeybindings, readKeybindings } from '../keyboard/keybindings';

import {
  type ConfigUi,
  defaultText,
  listText,
  matches,
  readConfigUi,
  saveResultSchema,
  type Setting,
  SETTINGS_UI_COPY,
  SETTINGS_UI_QUERY_KEY,
  settingTitle,
  shortcutText,
  type TomlValue,
  valueText,
} from './settingsUiModel';

/**
 * Every config.toml setting as a form. Edits stay in a draft until Save on the
 * fixed bottom bar; one batch write bumps the revision once.
 */

type Draft = Record<string, TomlValue | null>;
type Banner =
  | { kind: 'ok' | 'warn' | 'error'; text: string }
  | null;

function valuesEqual(a: TomlValue | null | undefined, b: TomlValue | null | undefined): boolean {
  return JSON.stringify(a ?? null) === JSON.stringify(b ?? null);
}

export function SettingsUi({ search }: { search: string }) {
  const queryClient = useQueryClient();
  const [draft, setDraft] = useState<Draft>({});
  const draftRef = useRef(draft);
  draftRef.current = draft;
  const [banner, setBanner] = useState<Banner>(null);
  const [saving, setSaving] = useState(false);
  const saveLock = useRef(false);
  const query = useQuery({
    queryKey: SETTINGS_UI_QUERY_KEY,
    queryFn: readConfigUi,
    refetchInterval: () => (Object.keys(draftRef.current).length > 0 ? false : 2000),
  });

  const data = query.data;
  const dirtySettings = useMemo(() => {
    if (!data) return [];
    return data.settings.filter((setting) => Object.hasOwn(draft, setting.key));
  }, [data, draft]);
  const restartDirty = dirtySettings.filter((setting) => setting.restart);
  const hasDraft = dirtySettings.length > 0;

  const groups = useMemo(() => {
    const shown = (data?.settings ?? []).filter((setting) => matches(setting, search));
    const byGroup = new Map<string, Setting[]>();
    for (const setting of shown) {
      const list = byGroup.get(setting.group) ?? [];
      list.push(setting);
      byGroup.set(setting.group, list);
    }
    return [...byGroup.entries()];
  }, [data, search]);

  // shortcut: BrowserRouter has no useBlocker; warn on tab close/refresh only,
  // upgrade when the app moves to a data router for in-app leave confirms.
  useEffect(() => {
    if (!hasDraft) return;
    const onBeforeUnload = (event: BeforeUnloadEvent) => {
      event.preventDefault();
      event.returnValue = '';
    };
    window.addEventListener('beforeunload', onBeforeUnload);
    return () => window.removeEventListener('beforeunload', onBeforeUnload);
  }, [hasDraft]);

  function setDraftValue(setting: Setting, value: TomlValue | null) {
    setBanner(null);
    setDraft((current) => {
      const next = { ...current };
      if (valuesEqual(value, setting.value ?? null)) {
        delete next[setting.key];
      } else {
        next[setting.key] = value;
      }
      return next;
    });
  }

  function discard() {
    setDraft({});
    setBanner(null);
  }

  async function save() {
    if (!data || !hasDraft || saveLock.current) return;
    saveLock.current = true;
    setSaving(true);
    setBanner(null);
    try {
      const changes = dirtySettings.map((setting) => ({
        path: setting.path,
        value: draft[setting.key] ?? null,
      }));
      const response = await apiFetch('/api/settings/config/values', {
        method: 'PUT',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({
          changes,
          baseRevision: data.revision,
        }),
      });
      const saved = saveResultSchema.parse(await response.json());
      const draftSnapshot = { ...draft };
      queryClient.setQueryData<ConfigUi>(SETTINGS_UI_QUERY_KEY, (current) =>
        current
          ? {
              ...current,
              revision: saved.revision,
              backupAvailable: saved.backupAvailable ?? current.backupAvailable,
              settings: current.settings.map((item) =>
                Object.hasOwn(draftSnapshot, item.key)
                  ? { ...item, value: draftSnapshot[item.key] ?? null }
                  : item,
              ),
            }
          : current,
      );
      setDraft({});
      if (saved.restartRequired && saved.restartSettings.length > 0) {
        const names = saved.restartSettings.map((item) => item.label).join(', ');
        setBanner({
          kind: 'warn',
          text: SETTINGS_UI_COPY.savedRestart(names),
        });
      } else {
        setBanner({ kind: 'ok', text: SETTINGS_UI_COPY.savedApplied });
      }
      if (dirtySettings.some((setting) => setting.kind.type === 'shortcut')) {
        readKeybindings()
          .then((next) => publishKeybindings(next.overrides, next.warnings))
          .catch(() => {
            /* Saved; the open app keeps its previous shortcuts until reload. */
          });
      }
    } catch (error) {
      if (error instanceof ApiError && error.status === 409) {
        try {
          const body = JSON.parse(error.body) as { revision?: string };
          if (body.revision) {
            queryClient.setQueryData<ConfigUi>(SETTINGS_UI_QUERY_KEY, (current) =>
              current ? { ...current, revision: body.revision! } : current,
            );
          }
        } catch {
          /* keep draft; revision may still be stale until refetch */
        }
        setBanner({ kind: 'error', text: SETTINGS_UI_COPY.conflict });
      } else {
        setBanner({ kind: 'error', text: parseApiErrorMessage(error) });
      }
    } finally {
      saveLock.current = false;
      setSaving(false);
      void queryClient.invalidateQueries({ queryKey: SETTINGS_UI_QUERY_KEY });
    }
  }

  if (query.isLoading) {
    return <p className="font-body text-sm text-text-muted">Loading…</p>;
  }
  if (!data) {
    return (
      <p
        role="alert"
        className="rounded-md bg-danger-muted px-3 py-2 font-body text-sm text-danger"
      >
        {parseApiErrorMessage(query.error)}
      </p>
    );
  }

  return (
    <div className={cn('space-y-6', hasDraft && 'pb-24')}>
      {data.fileError && (
        <p
          role="alert"
          className="rounded-md bg-danger-muted px-3 py-2 font-body text-sm text-danger"
        >
          {SETTINGS_UI_COPY.fileError(data.fileError)}
        </p>
      )}
      {banner && (
        <p
          role={banner.kind === 'error' ? 'alert' : 'status'}
          className={cn(
            'rounded-md px-3 py-2 font-body text-sm',
            banner.kind === 'error' && 'bg-danger-muted text-danger',
            banner.kind === 'warn' && 'bg-warning-muted text-warning',
            banner.kind === 'ok' && 'bg-success-muted text-success',
          )}
        >
          {banner.text}
        </p>
      )}
      {groups.length === 0 ? (
        <p className="font-body text-sm text-text-muted">{SETTINGS_UI_COPY.noMatches}</p>
      ) : (
        groups.map(([group, settings]) => (
          <section key={group} aria-label={group} className="space-y-1">
            <h2 className="border-b border-border pb-2 font-display text-lg font-semibold text-text-primary">
              {group}
            </h2>
            <ul>
              {settings.map((setting) => {
                const dirty = Object.hasOwn(draft, setting.key);
                const draftValue = dirty ? draft[setting.key]! : undefined;
                const display: Setting = dirty
                  ? { ...setting, value: draftValue ?? null }
                  : setting;
                return (
                  <SettingRow
                    key={setting.key}
                    setting={display}
                    savedValue={setting.value}
                    dirty={dirty}
                    disabled={data.fileError != null || saving}
                    onChange={(value) => setDraftValue(setting, value)}
                  />
                );
              })}
            </ul>
          </section>
        ))
      )}
      {hasDraft && (
        <div
          className="fixed inset-x-0 bottom-0 z-20 border-t border-border bg-surface-elevated/95 backdrop-blur"
          role="region"
          aria-label={SETTINGS_UI_COPY.unsavedRegion}
        >
          <div className="mx-auto flex max-w-5xl flex-wrap items-center gap-3 px-4 py-3">
            <p className="grow font-body text-sm text-text-primary">
              {saving ? (
                SETTINGS_UI_COPY.saving(dirtySettings.length)
              ) : (
                <>
                  <strong>
                    {SETTINGS_UI_COPY.changeCount(dirtySettings.length)}
                  </strong>{' '}
                  {restartDirty.length > 0
                    ? SETTINGS_UI_COPY.restartCount(restartDirty.length)
                    : null}
                </>
              )}
            </p>
            <Button type="button" variant="secondary" disabled={saving} onClick={discard}>
              {SETTINGS_UI_COPY.discard}
            </Button>
            <Button type="button" disabled={saving} onClick={() => void save()}>
              {saving ? SETTINGS_UI_COPY.savingButton : SETTINGS_UI_COPY.save}
            </Button>
          </div>
        </div>
      )}
    </div>
  );
}

function SettingRow({
  setting,
  savedValue,
  dirty,
  disabled,
  onChange,
}: {
  setting: Setting;
  savedValue: TomlValue | null;
  dirty: boolean;
  disabled: boolean;
  onChange: (value: TomlValue | null) => void;
}) {
  const id = useId();
  const modified = setting.value != null;
  return (
    <li
      data-testid={`setting-${setting.key}`}
      className={cn(
        'border-l-2 py-3 pl-3',
        dirty || modified ? 'border-accent' : 'border-transparent',
      )}
    >
      <div className="flex flex-wrap items-baseline gap-x-2 gap-y-1">
        <label htmlFor={id} className="font-body text-sm font-medium text-text-primary">
          {settingTitle(setting)}
        </label>
        <code className="font-mono text-xs text-text-muted">{setting.key}</code>
        <span
          className={cn(
            'rounded px-1.5 py-0.5 font-body text-xs',
            setting.restart
              ? 'bg-warning-muted text-warning'
              : 'bg-success-muted text-success',
          )}
        >
          {setting.restart ? SETTINGS_UI_COPY.needsRestart : SETTINGS_UI_COPY.appliesLive}
        </span>
        {dirty && (
          <span className="font-body text-xs text-accent">{SETTINGS_UI_COPY.unsaved}</span>
        )}
        {!dirty && modified && (
          <span className="font-body text-xs text-accent">{SETTINGS_UI_COPY.modified}</span>
        )}
      </div>
      {setting.kind.type !== 'shortcut' && (
        <p className="mt-1 font-body text-sm text-text-secondary">{setting.description}</p>
      )}
      <div className="mt-2 flex flex-wrap items-center gap-3">
        <SettingControl id={id} setting={setting} disabled={disabled} onChange={onChange} />
        {dirty && savedValue != null && (
          <span className="font-body text-xs text-text-muted">
            {SETTINGS_UI_COPY.was(valueText(setting.kind, savedValue))}
          </span>
        )}
        {(modified || dirty) && (
          <>
            {!dirty && (
              <span className="font-body text-xs text-text-muted">
                {SETTINGS_UI_COPY.defaultIs(defaultText(setting))}
              </span>
            )}
            <Button
              type="button"
              variant="ghost"
              size="sm"
              disabled={disabled}
              onClick={() => onChange(null)}
              aria-label={`${SETTINGS_UI_COPY.reset} ${setting.key}`}
            >
              {SETTINGS_UI_COPY.reset}
            </Button>
          </>
        )}
      </div>
    </li>
  );
}

const UNSET = '__unset__';

function SettingControl({
  id,
  setting,
  disabled,
  onChange,
}: {
  id: string;
  setting: Setting;
  disabled: boolean;
  onChange: (value: TomlValue | null) => void;
}) {
  const current = setting.value ?? setting.default;
  const kind = setting.kind;
  switch (kind.type) {
    case 'bool':
      return (
        <Switch
          id={id}
          checked={current === true}
          disabled={disabled}
          onCheckedChange={(checked) => onChange(checked)}
        />
      );
    case 'optionalBool': {
      const selected = setting.value == null ? UNSET : setting.value ? 'on' : 'off';
      return (
        <Select
          value={selected}
          disabled={disabled}
          onValueChange={(next) => onChange(next === UNSET ? null : next === 'on')}
        >
          <SelectTrigger id={id} className="w-56">
            <SelectValue />
          </SelectTrigger>
          <SelectContent>
            <SelectItem value={UNSET}>{setting.defaultLabel ?? kind.unsetLabel}</SelectItem>
            <SelectItem value="on">{SETTINGS_UI_COPY.on}</SelectItem>
            <SelectItem value="off">{SETTINGS_UI_COPY.off}</SelectItem>
          </SelectContent>
        </Select>
      );
    }
    case 'integerChoice':
    case 'choice': {
      const options: (string | number)[] = kind.options;
      return (
        <Select
          value={current == null ? undefined : String(current)}
          disabled={disabled}
          onValueChange={(next) => onChange(kind.type === 'integerChoice' ? Number(next) : next)}
        >
          <SelectTrigger id={id} className="w-56">
            <SelectValue />
          </SelectTrigger>
          <SelectContent>
            {options.map((option) => (
              <SelectItem key={String(option)} value={String(option)}>
                {String(option)}
              </SelectItem>
            ))}
          </SelectContent>
        </Select>
      );
    }
    case 'stringList':
      if (kind.options) {
        return (
          <OptionList
            id={id}
            options={kind.options}
            selected={Array.isArray(current) ? current.map(String) : []}
            disabled={disabled}
            onChange={onChange}
          />
        );
      }
      return (
        <TextField
          id={id}
          value={listText(current)}
          hint={SETTINGS_UI_COPY.listHint}
          disabled={disabled}
          onCommit={(text) =>
            onChange(
              text
                .split(',')
                .map((part) => part.trim())
                .filter(Boolean),
            )
          }
        />
      );
    case 'shortcut':
      return (
        <TextField
          id={id}
          value={shortcutText(current)}
          hint={SETTINGS_UI_COPY.shortcutHint}
          disabled={disabled}
          onCommit={(text) => {
            const keys = text
              .split(/\s+or\s+/i)
              .map((part) => part.trim())
              .filter(Boolean);
            onChange(keys.length === 0 ? '' : keys.length === 1 ? (keys[0] ?? '') : keys);
          }}
        />
      );
    case 'integer':
      return (
        <TextField
          id={id}
          type="number"
          value={current == null ? '' : String(current)}
          min={kind.min ?? undefined}
          max={kind.max ?? undefined}
          disabled={disabled}
          onCommit={(text) => {
            const number = Number(text);
            if (text.trim() !== '' && Number.isInteger(number)) onChange(number);
          }}
        />
      );
    case 'string':
      return (
        <TextField
          id={id}
          value={current == null ? '' : String(current)}
          disabled={disabled}
          onCommit={(text) => onChange(text)}
        />
      );
  }
}

/** Commits on Enter or blur when the text changed; does not hit the API. */
function TextField({
  id,
  value,
  hint,
  type = 'text',
  min,
  max,
  disabled,
  onCommit,
}: {
  id: string;
  value: string;
  hint?: string;
  type?: 'text' | 'number';
  min?: number;
  max?: number;
  disabled: boolean;
  onCommit: (text: string) => void;
}) {
  const [local, setLocal] = useState<string | null>(null);
  const shown = local ?? value;
  function commit() {
    if (local != null && local !== value) onCommit(local);
    setLocal(null);
  }
  return (
    <div className="w-full max-w-md">
      <Input
        id={id}
        type={type}
        value={shown}
        min={min}
        max={max}
        disabled={disabled}
        onChange={(event) => setLocal(event.target.value)}
        onBlur={commit}
        onKeyDown={(event) => {
          if (event.key === 'Enter') {
            event.preventDefault();
            commit();
          } else if (event.key === 'Escape') {
            setLocal(null);
          }
        }}
      />
      {hint && <p className="mt-1 font-body text-xs text-text-muted">{hint}</p>}
    </div>
  );
}

function OptionList({
  id,
  options,
  selected,
  disabled,
  onChange,
}: {
  id: string;
  options: string[];
  selected: string[];
  disabled: boolean;
  onChange: (value: TomlValue) => void;
}) {
  return (
    <div id={id} role="group" className="flex flex-wrap gap-x-4 gap-y-2">
      {options.map((option) => (
        <label
          key={option}
          className="flex items-center gap-1.5 font-body text-sm text-text-primary"
        >
          <input
            type="checkbox"
            checked={selected.includes(option)}
            disabled={disabled}
            onChange={(event) =>
              onChange(
                event.target.checked
                  ? options.filter((item) => item === option || selected.includes(item))
                  : selected.filter((item) => item !== option),
              )
            }
          />
          <code className="font-mono text-xs">{option}</code>
        </label>
      ))}
    </div>
  );
}
