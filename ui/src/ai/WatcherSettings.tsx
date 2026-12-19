/**
 * Watcher settings for the AI Settings dialog: profile create/edit/delete with
 * a locked mutating-tool catalog, plus this project's enablement and session
 * reset. It owns its requests; one failed route never hides the rest.
 */
import { useCallback, useEffect, useState } from 'react';
import {
  AlertCircle,
  CheckCircle2,
  Loader2,
  Lock,
  Plus,
  RotateCcw,
  Trash2,
} from 'lucide-react';
import Badge from '../components/Badge';
import Button from '../components/Button';
import { INPUT, LABEL, SMALL_INPUT, TEXTAREA } from '../components/formStyles';
import {
  createWatcherProfile,
  deleteWatcherProfile,
  fetchScopeWatchers,
  fetchWatcherProfiles,
  resetScopeWatcher,
  setScopeWatcherEnabled,
  updateWatcherProfile,
} from '../api';
import {
  MUTATING_WATCHER_TOOLS,
  READ_ONLY_WATCHER_TOOLS,
  watcherModeLabel,
} from '../assistant/watcher';
import type {
  ScopeDescriptor,
  WatcherMode,
  WatcherProfileUpdate,
  WatcherProfileView,
  WatcherScopeView,
} from '../lib/types';

const MODES: readonly WatcherMode[] = ['nudge', 'auto_continue', 'audit_only'];

/** One editable profile shape; numbers stay text so a half-typed value survives. */
interface WatcherDraft {
  name: string;
  instructions: string;
  mode: WatcherMode;
  countdownSeconds: string;
  presenceAware: boolean;
  maxConsecutiveTurns: string;
  allowedTools: string[];
}

/** New profiles start with every read-only tool and no mutating one. */
function emptyDraft(): WatcherDraft {
  return {
    name: '',
    instructions: '',
    mode: 'nudge',
    countdownSeconds: '20',
    presenceAware: false,
    maxConsecutiveTurns: '1',
    allowedTools: [...READ_ONLY_WATCHER_TOOLS],
  };
}

function draftFrom(profile: WatcherProfileView): WatcherDraft {
  return {
    name: profile.name,
    instructions: profile.instructions,
    mode: profile.mode,
    countdownSeconds: String(profile.countdownSeconds),
    presenceAware: profile.presenceAware,
    maxConsecutiveTurns: String(profile.maxConsecutiveTurns),
    // Only read-only tools are grantable; legacy mutating entries are dropped.
    allowedTools: profile.allowedTools.filter((tool) => READ_ONLY_WATCHER_TOOLS.includes(tool)),
  };
}

/** Clamps a free-typed whole number; blank or junk falls back. */
function wholeNumber(text: string, fallback: number, min: number): number {
  const parsed = Number.parseInt(text, 10);
  if (!Number.isFinite(parsed)) return fallback;
  return Math.max(min, parsed);
}

interface WatcherSettingsProps {
  /** Active project; null hides the per-project enablement section. */
  scope: ScopeDescriptor | null;
}

export default function WatcherSettings({ scope }: WatcherSettingsProps) {
  const [profiles, setProfiles] = useState<WatcherProfileView[]>([]);
  const [scopeRows, setScopeRows] = useState<WatcherScopeView[]>([]);
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [draft, setDraft] = useState<WatcherDraft>(emptyDraft);
  const [loading, setLoading] = useState(true);
  /** One action at a time: save, delete, `scope:<id>` or `reset:<id>`. */
  const [busy, setBusy] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);

  useEffect(() => {
    const controller = new AbortController();
    setLoading(true);
    fetchWatcherProfiles(controller.signal)
      .then((rows) => {
        if (!controller.signal.aborted) setProfiles(rows);
      })
      .catch((caught: unknown) => {
        if (controller.signal.aborted) return;
        setError(caught instanceof Error ? caught.message : String(caught));
      })
      .finally(() => {
        if (!controller.signal.aborted) setLoading(false);
      });
    return () => controller.abort();
  }, []);

  const scopeId = scope?.id ?? null;
  const scopeCompatibility = scope?.compatibility === true;
  const canUseScope = Boolean(scope) && !scopeCompatibility;

  /** Re-reads this project's enablement after a toggle or reset. */
  const refreshScopeRows = useCallback(async () => {
    if (!scope || scope.compatibility) return;
    try {
      setScopeRows(await fetchScopeWatchers(scope));
    } catch {
      setScopeRows([]);
    }
  }, [scope]);

  useEffect(() => {
    setScopeRows([]);
    if (!scope || scope.compatibility) return undefined;
    const controller = new AbortController();
    fetchScopeWatchers(scope, controller.signal)
      .then((rows) => {
        if (!controller.signal.aborted) setScopeRows(rows);
      })
      .catch(() => {
        // An older server has no watcher route; the section simply lists none.
        if (!controller.signal.aborted) setScopeRows([]);
      });
    return () => controller.abort();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [scopeId, scopeCompatibility]);

  function selectProfile(profile: WatcherProfileView) {
    setSelectedId(profile.id);
    setDraft(draftFrom(profile));
    setError(null);
    setNotice(null);
  }

  function startNew() {
    setSelectedId(null);
    setDraft(emptyDraft());
    setError(null);
    setNotice(null);
  }

  function toggleTool(tool: string) {
    setDraft((previous) => ({
      ...previous,
      allowedTools: previous.allowedTools.includes(tool)
        ? previous.allowedTools.filter((entry) => entry !== tool)
        : [...previous.allowedTools, tool],
    }));
  }

  async function saveProfile() {
    const name = draft.name.trim();
    if (!name) {
      setError('Watcher name is required.');
      return;
    }
    if (busy) return;
    setBusy('save');
    setError(null);
    setNotice(null);
    const body: WatcherProfileUpdate & { name: string } = {
      name,
      instructions: draft.instructions.trim(),
      mode: draft.mode,
      countdownSeconds: wholeNumber(draft.countdownSeconds, 0, 0),
      presenceAware: draft.presenceAware,
      maxConsecutiveTurns: wholeNumber(draft.maxConsecutiveTurns, 1, 1),
      allowedTools: [...draft.allowedTools],
    };
    try {
      const saved = selectedId
        ? await updateWatcherProfile(selectedId, body)
        : await createWatcherProfile(body);
      setProfiles((previous) =>
        previous.some((profile) => profile.id === saved.id)
          ? previous.map((profile) => (profile.id === saved.id ? saved : profile))
          : [...previous, saved]
      );
      setSelectedId(saved.id);
      setDraft(draftFrom(saved));
      setNotice(`${selectedId ? 'Saved' : 'Created'} ${saved.name}.`);
      if (canUseScope) void refreshScopeRows();
    } catch (caught) {
      setError(caught instanceof Error ? caught.message : String(caught));
    } finally {
      setBusy(null);
    }
  }

  async function deleteProfile() {
    if (!selectedId || busy) return;
    const profile = profiles.find((entry) => entry.id === selectedId);
    if (!profile) return;
    if (
      !window.confirm(
        `Delete watcher "${profile.name}"? Its project state and open findings go with it.`
      )
    ) {
      return;
    }
    setBusy('delete');
    setError(null);
    setNotice(null);
    try {
      await deleteWatcherProfile(selectedId);
      setProfiles((previous) => previous.filter((entry) => entry.id !== selectedId));
      setScopeRows((previous) => previous.filter((row) => row.profile.id !== selectedId));
      setSelectedId(null);
      setDraft(emptyDraft());
      setNotice(`Deleted ${profile.name}.`);
    } catch (caught) {
      setError(caught instanceof Error ? caught.message : String(caught));
    } finally {
      setBusy(null);
    }
  }

  async function toggleScopeWatcher(row: WatcherScopeView) {
    if (!scope || scope.compatibility || busy) return;
    setBusy(`scope:${row.profile.id}`);
    setError(null);
    setNotice(null);
    try {
      await setScopeWatcherEnabled(scope, row.profile.id, !row.enabled);
      await refreshScopeRows();
      setNotice(
        row.enabled
          ? `${row.profile.name} disabled for this project.`
          : `${row.profile.name} enabled for this project.`
      );
    } catch (caught) {
      setError(caught instanceof Error ? caught.message : String(caught));
    } finally {
      setBusy(null);
    }
  }

  async function resetSession(row: WatcherScopeView) {
    if (!scope || scope.compatibility || busy) return;
    if (
      !window.confirm(
        `Reset the session for "${row.profile.name}"? Its next run starts a fresh session.`
      )
    ) {
      return;
    }
    setBusy(`reset:${row.profile.id}`);
    setError(null);
    setNotice(null);
    try {
      await resetScopeWatcher(scope, row.profile.id);
      await refreshScopeRows();
      setNotice(`Session reset for ${row.profile.name}.`);
    } catch (caught) {
      setError(caught instanceof Error ? caught.message : String(caught));
    } finally {
      setBusy(null);
    }
  }

  return (
    <div className="space-y-4" data-watcher-settings>
      {error ? (
        <div
          role="alert"
          className="flex items-start gap-2 rounded-md border border-err/35 bg-err/10 px-2.5 py-2 text-[12px] leading-5 text-ink"
        >
          <AlertCircle className="mt-0.5 h-3.5 w-3.5 shrink-0 text-err" aria-hidden="true" />
          <span className="whitespace-pre-wrap">{error}</span>
        </div>
      ) : null}
      {notice ? (
        <div className="flex items-start gap-2 rounded-md border border-ok/35 bg-ok/10 px-2.5 py-2 text-[12px] leading-5 text-ink">
          <CheckCircle2 className="mt-0.5 h-3.5 w-3.5 shrink-0 text-ok" aria-hidden="true" />
          <span>{notice}</span>
        </div>
      ) : null}

      <div className="flex items-center justify-between gap-2">
        <div className="min-w-0">
          <p className="text-[9.5px] font-medium uppercase tracking-[0.14em] text-faint">
            Watchers
          </p>
          <p className="mt-0.5 text-[10.5px] leading-4 text-muted">
            Read-only profiles that audit this project on demand.
          </p>
        </div>
        <Button
          type="button"
          size="sm"
          variant="secondary"
          onClick={startNew}
          disabled={busy !== null}
          className="shrink-0"
        >
          <Plus className="h-3 w-3" aria-hidden="true" />
          New
        </Button>
      </div>

      {loading ? (
        <p className="flex items-center gap-2 text-[11.5px] text-muted">
          <Loader2 className="h-3 w-3 animate-spin text-accent" aria-hidden="true" />
          Reading watchers…
        </p>
      ) : profiles.length ? (
        <ul className="space-y-1">
          {profiles.map((profile) => {
            const selected = profile.id === selectedId;
            return (
              <li key={profile.id}>
                <button
                  type="button"
                  aria-pressed={selected}
                  onClick={() => selectProfile(profile)}
                  title={profile.instructions || profile.name}
                  className={`flex w-full min-w-0 items-center gap-1.5 rounded-md border px-2 py-1.5 text-left transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 ${
                    selected
                      ? 'border-accent/40 bg-accent/10'
                      : 'border-line bg-bg/40 hover:border-line-strong'
                  }`}
                >
                  <span className="min-w-0 flex-1 truncate text-[11.5px] font-medium text-ink">
                    {profile.name}
                  </span>
                  <span className="shrink-0 font-mono text-[9.5px] text-faint">
                    {watcherModeLabel(profile.mode)}
                  </span>
                  <span
                    className="max-w-[110px] shrink-0 truncate font-mono text-[9.5px] text-faint"
                    title={profile.model ?? 'engine default model'}
                  >
                    {profile.model || 'default'}
                  </span>
                  <Badge tone={profile.enabled ? 'ok' : 'neutral'}>
                    {profile.enabled ? 'on' : 'off'}
                  </Badge>
                </button>
              </li>
            );
          })}
        </ul>
      ) : (
        <p className="rounded border border-line bg-bg/40 px-2.5 py-2 text-[11px] leading-4 text-muted">
          No watcher profiles yet. Create one to audit this project without giving an agent
          write access.
        </p>
      )}

      <div className="space-y-2.5 rounded-lg border border-line bg-bg/30 p-3">
        <p className="text-[9.5px] font-medium uppercase tracking-[0.14em] text-faint">
          {selectedId ? 'Edit watcher' : 'New watcher'}
        </p>

        <div className="grid gap-2 sm:grid-cols-2">
          <label className="block">
            <span className={LABEL}>Name</span>
            <input
              className={INPUT}
              value={draft.name}
              onChange={(event) => setDraft({ ...draft, name: event.target.value })}
              placeholder="Blueprint auditor"
              spellCheck={false}
            />
          </label>
          <label className="block">
            <span className={LABEL}>Mode</span>
            <select
              className={`${INPUT} cursor-pointer`}
              value={draft.mode}
              onChange={(event) =>
                setDraft({ ...draft, mode: event.target.value as WatcherMode })
              }
            >
              {MODES.map((mode) => (
                <option key={mode} value={mode}>
                  {watcherModeLabel(mode)}
                </option>
              ))}
            </select>
          </label>
        </div>

        <label className="block">
          <span className={LABEL}>Standing instructions</span>
          <textarea
            className={`${TEXTAREA} min-h-[72px]`}
            rows={3}
            value={draft.instructions}
            onChange={(event) => setDraft({ ...draft, instructions: event.target.value })}
            placeholder="Audit schema relations and draft edges after every change."
          />
        </label>

        <div className="grid gap-2 sm:grid-cols-2">
          <label className="block">
            <span className={LABEL}>Countdown seconds</span>
            <input
              type="number"
              min={0}
              className={SMALL_INPUT}
              value={draft.countdownSeconds}
              onChange={(event) =>
                setDraft({ ...draft, countdownSeconds: event.target.value })
              }
            />
          </label>
          <label className="block">
            <span className={LABEL}>Max consecutive turns</span>
            <input
              type="number"
              min={1}
              className={SMALL_INPUT}
              value={draft.maxConsecutiveTurns}
              onChange={(event) =>
                setDraft({ ...draft, maxConsecutiveTurns: event.target.value })
              }
            />
          </label>
        </div>

        <label className="flex items-center gap-2">
          <input
            type="checkbox"
            className="h-3 w-3 shrink-0 accent-accent"
            checked={draft.presenceAware}
            onChange={(event) =>
              setDraft({ ...draft, presenceAware: event.target.checked })
            }
          />
          <span className="text-[11.5px] text-ink">Wait for the user to be present</span>
          <span className="text-[10px] text-faint">countdown pauses while you type</span>
        </label>

        <div>
          <p className={LABEL}>Allowed tools</p>
          <div className="max-h-[188px] overflow-y-auto overscroll-contain rounded border border-line bg-bg/40 p-1.5">
            <div className="grid grid-cols-2 gap-x-2 gap-y-0.5">
              {READ_ONLY_WATCHER_TOOLS.map((tool) => (
                <label
                  key={tool}
                  className="flex min-w-0 items-center gap-1.5 rounded px-1 py-0.5 hover:bg-raised/60"
                >
                  <input
                    type="checkbox"
                    className="h-3 w-3 shrink-0 accent-accent"
                    checked={draft.allowedTools.includes(tool)}
                    onChange={() => toggleTool(tool)}
                  />
                  <span
                    className="min-w-0 truncate font-mono text-[10px] text-muted"
                    title={tool}
                  >
                    {tool}
                  </span>
                </label>
              ))}
            </div>
            <p className="mt-1.5 flex items-center gap-1 border-t border-line/60 pt-1.5 font-mono text-[9px] uppercase tracking-[0.08em] text-faint">
              <Lock className="h-2.5 w-2.5 shrink-0" aria-hidden="true" />
              Locked · watchers never mutate
            </p>
            <div className="mt-1 grid grid-cols-2 gap-x-2 gap-y-0.5">
              {MUTATING_WATCHER_TOOLS.map((tool) => (
                <label
                  key={tool}
                  title="Mutating tool: a watcher is read-only"
                  className="flex min-w-0 cursor-not-allowed items-center gap-1.5 rounded px-1 py-0.5 opacity-50"
                >
                  <input type="checkbox" className="h-3 w-3 shrink-0" checked={false} disabled readOnly />
                  <Lock className="h-2.5 w-2.5 shrink-0 text-faint" aria-hidden="true" />
                  <span className="min-w-0 truncate font-mono text-[10px] text-faint">
                    {tool}
                  </span>
                </label>
              ))}
            </div>
          </div>
        </div>

        <div className="flex items-center justify-between gap-2 pt-0.5">
          {selectedId ? (
            <Button
              type="button"
              variant="danger"
              size="sm"
              onClick={() => void deleteProfile()}
              disabled={busy !== null}
            >
              {busy === 'delete' ? (
                <Loader2 className="h-3.5 w-3.5 animate-spin" aria-hidden="true" />
              ) : (
                <Trash2 className="h-3.5 w-3.5" aria-hidden="true" />
              )}
              Delete
            </Button>
          ) : (
            <span />
          )}
          <Button
            type="button"
            variant="primary"
            size="sm"
            onClick={() => void saveProfile()}
            disabled={busy !== null}
          >
            {busy === 'save' ? (
              <Loader2 className="h-3.5 w-3.5 animate-spin" aria-hidden="true" />
            ) : null}
            {selectedId ? 'Save watcher' : 'Create watcher'}
          </Button>
        </div>
      </div>

      <div className="space-y-2 border-t border-line/60 pt-3">
        <p className="text-[9.5px] font-medium uppercase tracking-[0.14em] text-faint">
          This project
        </p>
        {!scope ? (
          <p className="text-[10.5px] leading-4 text-muted">
            Open a project to enable watchers.
          </p>
        ) : scope.compatibility ? (
          <p className="text-[10.5px] leading-4 text-muted">
            Watchers are unavailable for the compatibility scope.
          </p>
        ) : scopeRows.length ? (
          <ul className="space-y-1">
            {scopeRows.map((row) => (
              <li
                key={row.profile.id}
                className="flex min-w-0 items-center gap-2 rounded border border-line bg-bg/40 px-2 py-1.5"
              >
                <span
                  className={`h-1.5 w-1.5 shrink-0 rounded-full ${row.enabled ? 'bg-ok' : 'bg-faint'}`}
                  aria-hidden="true"
                />
                <span
                  className="min-w-0 flex-1 truncate text-[11px] text-ink"
                  title={row.lastFinding || row.profile.name}
                >
                  {row.profile.name}
                </span>
                <span className="shrink-0 font-mono text-[9.5px] text-faint">
                  {row.consecutiveTurns} turns
                </span>
                <button
                  type="button"
                  role="switch"
                  aria-checked={row.enabled}
                  aria-label={`Enable ${row.profile.name} for this project`}
                  title="Enabled for this project"
                  disabled={busy !== null}
                  onClick={() => void toggleScopeWatcher(row)}
                  className={`relative h-4 w-7 shrink-0 rounded-full border transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 disabled:cursor-not-allowed disabled:opacity-40 ${
                    row.enabled ? 'border-accent bg-accent' : 'border-line bg-bg'
                  }`}
                >
                  <span
                    aria-hidden="true"
                    className={`absolute top-1/2 h-2.5 w-2.5 -translate-y-1/2 rounded-full transition-all ${
                      row.enabled ? 'left-[15px] bg-accent-ink' : 'left-0.5 bg-faint'
                    }`}
                  />
                </button>
                <button
                  type="button"
                  onClick={() => void resetSession(row)}
                  disabled={busy !== null || !row.lastSessionId}
                  title={
                    row.lastSessionId
                      ? 'Clear the mapped session; the next run starts fresh'
                      : 'No mapped session yet'
                  }
                  className="inline-flex shrink-0 items-center gap-1 rounded border border-line bg-surface px-1.5 py-0.5 text-[10px] font-medium text-muted transition-colors hover:border-line-strong hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 disabled:cursor-not-allowed disabled:opacity-40"
                >
                  {busy === `reset:${row.profile.id}` ? (
                    <Loader2 className="h-2.5 w-2.5 animate-spin" aria-hidden="true" />
                  ) : (
                    <RotateCcw className="h-2.5 w-2.5" aria-hidden="true" />
                  )}
                  Reset
                </button>
              </li>
            ))}
          </ul>
        ) : (
          <p className="text-[10.5px] leading-4 text-muted">
            No watcher state for this project yet.
          </p>
        )}
      </div>
    </div>
  );
}
