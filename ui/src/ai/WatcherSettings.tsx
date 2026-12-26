/**
 * Watcher settings for the AI Settings dialog: flat hairline profile rows,
 * grouped read-only tool pills computed from the live registry, this project's
 * audit state and one sticky footer. It owns its requests; one failed route
 * never hides the rest.
 */
import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import {
  Check,
  ChevronDown,
  ChevronUp,
  Info,
  Loader2,
  Lock,
  Plus,
  RotateCcw,
  Trash2,
} from 'lucide-react';
import Button from '../components/Button';
import {
  createWatcherProfile,
  deleteWatcherProfile,
  fetchAgentCatalog,
  fetchAgentEngines,
  fetchScopeFindings,
  fetchScopeWatchers,
  fetchWatcherProfiles,
  resetScopeWatcher,
  runScopeWatcher,
  setScopeWatcherEnabled,
  updateWatcherProfile,
} from '../api';
import {
  READ_ONLY_WATCHER_TOOLS,
  WATCHER_MODES,
  countAllowedWatcherTools,
  toggleWatcherNamespace,
  toggleWatcherTool,
  watcherModeDimsSchedule,
  watcherModeLabel,
  watcherNamespaceAllowed,
  watcherRunNotice,
  watcherToolGroups,
  watcherVerdictLabel,
} from '../assistant/watcher';
import { thinkingOptions } from '../assistant/session';
import {
  REASONING_NOT_ADVERTISED,
  reasoningIsDefaultOnly,
  variantLabel,
} from './models';
import ModelCombobox from './ModelCombobox';
import type {
  AgentCatalogResponse,
  AgentEnginesResponse,
  ScopeDescriptor,
  ScopeFinding,
  WatcherMode,
  WatcherProfileView,
  WatcherRunResponse,
  WatcherScopeView,
} from '../lib/types';
import {
  AI_HELPER,
  AI_INPUT,
  AI_LABEL,
  AI_PILL_BUTTON,
  AI_TEXTAREA,
  Segmented,
  SettingsFooter,
  StatusBanners,
  Switch,
  TabIntro,
} from './settingsUi';
import {
  emptyWatcherDraft,
  watcherDraftDirty,
  watcherDraftFromProfile,
  watcherDraftPayload,
  type WatcherDraft,
} from './watcherDraft';

interface WatcherSettingsProps {
  /** Active project; null hides the per-project enablement section. */
  scope: ScopeDescriptor | null;
  /** Assistant model the watcher inherits when no override is set. */
  assistantModel?: string;
  /** Assistant reasoning level the watcher inherits when no override is set. */
  assistantThinking?: string;
}

interface EngineChoice {
  id: string;
  label: string;
  note: string;
  disabled: boolean;
}

export default function WatcherSettings({
  scope,
  assistantModel = '',
  assistantThinking = '',
}: WatcherSettingsProps) {
  const [profiles, setProfiles] = useState<WatcherProfileView[]>([]);
  const [scopeRows, setScopeRows] = useState<WatcherScopeView[]>([]);
  const [findings, setFindings] = useState<ScopeFinding[]>([]);
  const [engines, setEngines] = useState<AgentEnginesResponse | null>(null);
  const [catalog, setCatalog] = useState<AgentCatalogResponse | null>(null);
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [draft, setDraft] = useState<WatcherDraft>(emptyWatcherDraft);
  const [loading, setLoading] = useState(true);
  /** One action at a time: save, delete, `run:<id>`, `scope:<id>` or `reset:<id>`. */
  const [busy, setBusy] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [showTools, setShowTools] = useState(false);
  const [engineOpen, setEngineOpen] = useState(false);
  const [lastRun, setLastRun] = useState<
    { name: string; run: WatcherRunResponse } | null
  >(null);
  const engineRef = useRef<HTMLDivElement>(null);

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

  useEffect(() => {
    const controller = new AbortController();
    fetchAgentEngines(controller.signal)
      .then((list) => {
        if (!controller.signal.aborted) setEngines(list);
      })
      .catch(() => {
        if (!controller.signal.aborted) setEngines(null);
      });
    return () => controller.abort();
  }, []);

  useEffect(() => {
    const controller = new AbortController();
    fetchAgentCatalog(controller.signal)
      .then((loaded) => {
        if (!controller.signal.aborted) setCatalog(loaded);
      })
      .catch(() => {
        if (!controller.signal.aborted) setCatalog(null);
      });
    return () => controller.abort();
  }, []);

  const scopeId = scope?.id ?? null;
  const scopeCompatibility = scope?.compatibility === true;
  const canUseScope = Boolean(scope) && !scopeCompatibility;

  /** Re-reads this project's enablement after a toggle or run. */
  const refreshScopeRows = useCallback(async () => {
    if (!scope || scope.compatibility) return;
    try {
      setScopeRows(await fetchScopeWatchers(scope));
    } catch {
      setScopeRows([]);
    }
  }, [scope]);

  const refreshFindings = useCallback(async () => {
    if (!scope || scope.compatibility) {
      setFindings([]);
      return;
    }
    try {
      setFindings(await fetchScopeFindings(scope));
    } catch {
      setFindings([]);
    }
  }, [scope]);

  useEffect(() => {
    setScopeRows([]);
    setFindings([]);
    setLastRun(null);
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
    fetchScopeFindings(scope, undefined, controller.signal)
      .then((rows) => {
        if (!controller.signal.aborted) setFindings(rows);
      })
      .catch(() => {
        if (!controller.signal.aborted) setFindings([]);
      });
    return () => controller.abort();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [scopeId, scopeCompatibility]);

  useEffect(() => {
    if (!engineOpen) return undefined;
    const onPointerDown = (event: PointerEvent) => {
      if (!engineRef.current?.contains(event.target as Node)) setEngineOpen(false);
    };
    document.addEventListener('pointerdown', onPointerDown);
    return () => document.removeEventListener('pointerdown', onPointerDown);
  }, [engineOpen]);

  const selectedProfile = selectedId
    ? profiles.find((entry) => entry.id === selectedId) ?? null
    : null;
  const baseline = selectedProfile
    ? watcherDraftFromProfile(selectedProfile)
    : emptyWatcherDraft();
  const dirty = watcherDraftDirty(draft, baseline);
  const allowedCount = countAllowedWatcherTools(draft.allowedTools);
  const toolGroups = useMemo(() => watcherToolGroups(READ_ONLY_WATCHER_TOOLS), []);
  const auditOnly = watcherModeDimsSchedule(draft.mode);
  const activeEngine = engines?.engines.find((engine) => engine.active);
  // Watchers only run on Built-in in this phase, so the picker lists provider
  // models even when an active inherited engine is not Built-in.
  const watcherEngineId = draft.engineId.trim() || 'builtin';
  const inheritedModel = assistantModel.trim();
  const inheritedThinking = assistantThinking.trim();
  const effectiveModel = draft.model.trim() || inheritedModel;
  const effectiveModelOption = catalog?.models.find((option) => option.id === effectiveModel);
  const modelThinking = thinkingOptions(effectiveModelOption?.thinking);
  const reasoningDefaultOnly = reasoningIsDefaultOnly(modelThinking);
  const thinkingValue =
    draft.thinking && modelThinking.includes(draft.thinking) ? draft.thinking : 'default';

  const engineChoices: EngineChoice[] = useMemo(() => {
    const activeLabel = activeEngine ? `Active engine (${activeEngine.name})` : 'Active engine';
    const list: EngineChoice[] = [
      {
        id: 'builtin',
        label: 'Built-in',
        note: "fnscope's local agent loop",
        disabled: false,
      },
      {
        id: '',
        label: activeLabel,
        note: 'Inherits the assistant runtime; fails closed if it is not Built-in',
        disabled: false,
      },
    ];
    for (const engine of engines?.engines ?? []) {
      if (engine.id === 'builtin') continue;
      list.push({
        id: engine.id,
        label: engine.name,
        note: 'Blocked for watcher runs in this phase (D-75)',
        disabled: true,
      });
    }
    if (draft.engineId && !list.some((entry) => entry.id === draft.engineId)) {
      const extra = engines?.engines.find((engine) => engine.id === draft.engineId);
      list.push({
        id: draft.engineId,
        label: extra?.name ?? draft.engineId,
        note: 'Blocked for watcher runs in this phase (D-75)',
        disabled: true,
      });
    }
    return list;
  }, [engines, activeEngine, draft.engineId]);
  const selectedEngineChoice =
    engineChoices.find((entry) => entry.id === draft.engineId) ?? engineChoices[0];

  function clearBanners() {
    setError(null);
    setNotice(null);
  }

  function selectProfile(profile: WatcherProfileView) {
    setSelectedId(profile.id);
    setDraft(watcherDraftFromProfile(profile));
    setEngineOpen(false);
    clearBanners();
  }

  function startNew() {
    setSelectedId(null);
    setDraft(emptyWatcherDraft());
    setEngineOpen(false);
    clearBanners();
  }

  function updateDraft(patch: Partial<WatcherDraft>) {
    setDraft((previous) => ({ ...previous, ...patch }));
  }

  async function saveProfile() {
    const name = draft.name.trim();
    if (!name) {
      setError('Watcher name is required.');
      return;
    }
    if (busy) return;
    setBusy('save');
    clearBanners();
    const body = watcherDraftPayload(draft);
    try {
      const wasEditing = Boolean(selectedId);
      const saved = selectedId
        ? await updateWatcherProfile(selectedId, body)
        : await createWatcherProfile(body);
      setProfiles((previous) =>
        previous.some((profile) => profile.id === saved.id)
          ? previous.map((profile) => (profile.id === saved.id ? saved : profile))
          : [...previous, saved]
      );
      setSelectedId(saved.id);
      setDraft(watcherDraftFromProfile(saved));
      setNotice(`${wasEditing ? 'Saved' : 'Created'} ${saved.name}.`);
      if (canUseScope) void refreshScopeRows();
    } catch (caught) {
      setError(caught instanceof Error ? caught.message : String(caught));
    } finally {
      setBusy(null);
    }
  }

  async function deleteProfile(profile: WatcherProfileView) {
    if (busy) return;
    if (
      !window.confirm(
        `Delete watcher "${profile.name}"? Its project state and open findings go with it.`
      )
    ) {
      return;
    }
    setBusy(`delete:${profile.id}`);
    clearBanners();
    try {
      await deleteWatcherProfile(profile.id);
      setProfiles((previous) => previous.filter((entry) => entry.id !== profile.id));
      setScopeRows((previous) => previous.filter((row) => row.profile.id !== profile.id));
      if (selectedId === profile.id) {
        setSelectedId(null);
        setDraft(emptyWatcherDraft());
      }
      setNotice(`Deleted ${profile.name}.`);
      if (canUseScope) void refreshFindings();
    } catch (caught) {
      setError(caught instanceof Error ? caught.message : String(caught));
    } finally {
      setBusy(null);
    }
  }

  async function runCheck(profile: WatcherProfileView) {
    if (!scope || scope.compatibility || busy) return;
    setBusy(`run:${profile.id}`);
    clearBanners();
    try {
      const run = await runScopeWatcher(scope, profile.id);
      setLastRun({ name: profile.name, run });
      await Promise.all([refreshScopeRows(), refreshFindings()]);
      setNotice(watcherRunNotice(profile.name, run));
    } catch (caught) {
      setError(caught instanceof Error ? caught.message : String(caught));
    } finally {
      setBusy(null);
    }
  }

  async function toggleScopeWatcher(row: WatcherScopeView) {
    if (!scope || scope.compatibility || busy) return;
    setBusy(`scope:${row.profile.id}`);
    clearBanners();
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
    clearBanners();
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

  function handleLeftAction() {
    if (selectedProfile) {
      setDraft(watcherDraftFromProfile(selectedProfile));
      clearBanners();
      return;
    }
    startNew();
  }

  const creating = selectedProfile === null;
  const showNewHeaderButton = profiles.length > 0 || selectedId !== null;
  const runTarget = selectedProfile ?? profiles[0] ?? null;

  const auditStatus = (() => {
    if (!scope) return 'Open a project to track audit state.';
    if (scope.compatibility) return 'Watchers are unavailable for the compatibility scope.';
    if (findings.length > 0) {
      return `${findings.length} open finding${findings.length === 1 ? '' : 's'} recorded for this project.`;
    }
    return 'No watcher findings recorded for this project yet.';
  })();

  return (
    <div className="flex min-h-0 min-w-0 flex-1 flex-col" data-watcher-settings>
      <div className="min-h-0 flex-1 overflow-y-auto p-5">
        <TabIntro
          title="Watchers"
          description="Read-only background audit profiles for this project."
        />
        <StatusBanners error={error} notice={notice} />

        <section className="border-b border-line pb-4">
          <div className="flex items-center justify-between gap-3">
            <div className="min-w-0">
              <h4 className="text-[13px] font-medium text-ink">Saved profiles</h4>
              <p className={AI_HELPER}>Audit rules that never gain write access.</p>
            </div>
            {showNewHeaderButton ? (
              <button
                type="button"
                onClick={startNew}
                disabled={busy !== null}
                className={AI_PILL_BUTTON}
              >
                <Plus className="h-3.5 w-3.5" aria-hidden="true" />
                New watcher
              </button>
            ) : null}
          </div>

          {loading ? (
            <p className="mt-2 flex items-center gap-2 py-2 text-[12px] text-muted">
              <Loader2 className="h-3.5 w-3.5 animate-spin text-accent" aria-hidden="true" />
              Reading watchers…
            </p>
          ) : profiles.length > 0 ? (
            <ul className="mt-2 divide-y divide-line/70">
              {profiles.map((profile) => {
                const row = scopeRows.find((entry) => entry.profile.id === profile.id);
                const enabled = canUseScope ? Boolean(row?.enabled) : profile.enabled;
                const selected = profile.id === selectedId;
                return (
                  <li
                    key={profile.id}
                    className={`flex flex-wrap items-center gap-x-2.5 gap-y-1.5 py-2.5 ${
                      selected ? 'bg-active/25' : ''
                    }`}
                  >
                    <span
                      className={`h-1.5 w-1.5 shrink-0 rounded-full ${
                        enabled ? 'bg-ok' : 'bg-line-strong'
                      }`}
                      aria-hidden="true"
                    />
                    <span className="min-w-0 flex-1">
                      <span className="flex min-w-0 flex-wrap items-center gap-x-2 gap-y-0.5">
                        <span className="truncate text-[13px] font-medium text-ink">
                          {profile.name}
                        </span>
                        <span className="rounded border border-line bg-raised px-1.5 py-px text-[10.5px] text-muted">
                          {watcherModeLabel(profile.mode)}
                        </span>
                      </span>
                      <span className="mt-0.5 block truncate text-[11px] text-muted">
                        {canUseScope
                          ? enabled
                            ? 'Enabled for this project'
                            : 'Off for this project'
                          : profile.enabled
                            ? 'Enabled'
                            : 'Disabled'}
                        {row?.lastFinding ? ` · ${row.lastFinding}` : ''}
                      </span>
                    </span>
                    <div className="flex shrink-0 items-center gap-1">
                      {canUseScope ? (
                        <button
                          type="button"
                          role="switch"
                          aria-checked={Boolean(row?.enabled)}
                          aria-label={`Enable ${profile.name} for this project`}
                          title="Enabled for this project"
                          disabled={busy !== null}
                          onClick={() =>
                            row
                              ? void toggleScopeWatcher(row)
                              : (() => {
                                  /* row appears after the next scope refresh */
                                })()
                          }
                          className={`relative mr-1 h-4 w-7 shrink-0 rounded-full border transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 disabled:cursor-not-allowed disabled:opacity-40 ${
                            row?.enabled ? 'border-accent bg-accent' : 'border-line bg-raised'
                          }`}
                        >
                          <span
                            aria-hidden="true"
                            className={`absolute top-1/2 h-2.5 w-2.5 -translate-y-1/2 rounded-full transition-all ${
                              row?.enabled ? 'left-[15px] bg-accent-ink' : 'left-0.5 bg-faint'
                            }`}
                          />
                        </button>
                      ) : null}
                      <button
                        type="button"
                        disabled={busy !== null}
                        onClick={() => selectProfile(profile)}
                        className="rounded-md px-2 py-1 text-[11.5px] font-medium text-muted transition-colors hover:bg-raised hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 disabled:opacity-40"
                      >
                        Edit
                      </button>
                      <button
                        type="button"
                        disabled={busy !== null || !canUseScope}
                        title={
                          canUseScope
                            ? 'Run a manual read-only check'
                            : 'Open a project to run watchers'
                        }
                        onClick={() => void runCheck(profile)}
                        className="inline-flex items-center gap-1 rounded-md px-2 py-1 text-[11.5px] font-medium text-muted transition-colors hover:bg-raised hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 disabled:opacity-40"
                      >
                        {busy === `run:${profile.id}` ? (
                          <Loader2 className="h-3 w-3 animate-spin" aria-hidden="true" />
                        ) : null}
                        Run
                      </button>
                      {row?.lastSessionId ? (
                        <button
                          type="button"
                          aria-label={`Reset session for ${profile.name}`}
                          title="Clear the mapped session; the next run starts fresh"
                          disabled={busy !== null}
                          onClick={() => void resetSession(row)}
                          className="grid h-7 w-7 place-items-center rounded-md text-faint transition-colors hover:bg-raised hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 disabled:opacity-40"
                        >
                          {busy === `reset:${profile.id}` ? (
                            <Loader2 className="h-3.5 w-3.5 animate-spin" aria-hidden="true" />
                          ) : (
                            <RotateCcw className="h-3.5 w-3.5" aria-hidden="true" />
                          )}
                        </button>
                      ) : null}
                      <button
                        type="button"
                        aria-label={`Delete ${profile.name}`}
                        title="Delete watcher"
                        disabled={busy !== null}
                        onClick={() => void deleteProfile(profile)}
                        className="grid h-7 w-7 place-items-center rounded-md text-faint transition-colors hover:bg-err/10 hover:text-err focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 disabled:opacity-40"
                      >
                        {busy === `delete:${profile.id}` ? (
                          <Loader2 className="h-3.5 w-3.5 animate-spin" aria-hidden="true" />
                        ) : (
                          <Trash2 className="h-3.5 w-3.5" aria-hidden="true" />
                        )}
                      </button>
                    </div>
                  </li>
                );
              })}
            </ul>
          ) : (
            <div className="mt-2 flex items-start gap-2 border-t border-line/70 py-2.5">
              <Info className="mt-0.5 h-3.5 w-3.5 shrink-0 text-faint" aria-hidden="true" />
              <p className="text-[12px] text-muted">
                No watcher profiles yet. Create a profile below to audit this project without
                write access.
              </p>
            </div>
          )}
        </section>

        <section className="pt-4">
          <h4 className="text-[13px] font-medium text-ink">
            {selectedProfile ? 'Edit watcher' : 'New watcher'}
          </h4>

          <div className="mt-3 grid gap-3 sm:grid-cols-2">
            <label className="block">
              <span className={AI_LABEL}>Profile name</span>
              <input
                className={`${AI_INPUT} mt-1 font-sans`}
                value={draft.name}
                onChange={(event) => updateDraft({ name: event.target.value })}
                placeholder="Blueprint auditor"
                spellCheck={false}
              />
            </label>
            <div>
              <span className={AI_LABEL}>Mode</span>
              <Segmented<WatcherMode>
                className="mt-1"
                ariaLabel="Watcher mode"
                value={draft.mode}
                disabled={busy !== null}
                onChange={(mode) => updateDraft({ mode })}
                options={WATCHER_MODES.map((mode) => ({
                  value: mode,
                  label: watcherModeLabel(mode),
                }))}
              />
            </div>
          </div>

          <div className="mt-3 grid gap-3 sm:grid-cols-2">
            <div>
              <span className={AI_LABEL}>Supervisor engine</span>
              <div ref={engineRef} className="relative mt-1">
                <button
                  type="button"
                  aria-haspopup="listbox"
                  aria-expanded={engineOpen}
                  aria-label="Supervisor engine"
                  disabled={busy !== null}
                  onClick={() => setEngineOpen((value) => !value)}
                  className="flex h-9 w-full min-w-0 items-center gap-2 rounded-md border border-line bg-raised px-3 text-left transition-colors hover:border-line-strong focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/40 disabled:cursor-not-allowed disabled:opacity-50"
                >
                  <span className="h-1.5 w-1.5 shrink-0 rounded-full bg-accent" aria-hidden="true" />
                  <span className="min-w-0 flex-1 truncate font-mono text-[12px] text-ink">
                    {selectedEngineChoice.label}
                  </span>
                  <ChevronDown
                    className={`h-3.5 w-3.5 shrink-0 text-faint transition-transform ${
                      engineOpen ? 'rotate-180' : ''
                    }`}
                    aria-hidden="true"
                  />
                </button>
                {engineOpen ? (
                  <div
                    role="listbox"
                    aria-label="Supervisor engine choices"
                    className="absolute left-0 right-0 top-[calc(100%+4px)] z-30 overflow-hidden rounded-lg border border-line bg-panel p-1 shadow-2xl"
                  >
                    {engineChoices.map((choice) => {
                      const selected = choice.id === draft.engineId;
                      return (
                        <button
                          key={choice.id || 'active'}
                          type="button"
                          role="option"
                          aria-selected={selected}
                          disabled={choice.disabled}
                          onClick={() => {
                            if (choice.disabled) return;
                            updateDraft({ engineId: choice.id });
                            setEngineOpen(false);
                          }}
                          className={`flex w-full min-w-0 items-center gap-2 rounded-md px-2.5 py-1.5 text-left transition-colors focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-accent/50 disabled:cursor-not-allowed disabled:opacity-50 ${
                            selected ? 'bg-accent/10' : 'hover:bg-active/50'
                          }`}
                        >
                          <span className="min-w-0 flex-1">
                            <span className="block truncate font-mono text-[12px] text-ink">
                              {choice.label}
                            </span>
                            <span className="mt-0.5 block truncate text-[10.5px] text-muted">
                              {choice.note}
                            </span>
                          </span>
                          <span className="grid h-4 w-4 shrink-0 place-items-center">
                            {selected ? (
                              <Check className="h-3.5 w-3.5 text-accent" aria-hidden="true" />
                            ) : null}
                          </span>
                        </button>
                      );
                    })}
                  </div>
                ) : null}
              </div>
              <p className={`mt-1 ${AI_HELPER}`}>
                {engines ? 'Only Built-in can run watchers in this phase.' : 'Uses the selected engine.'}
              </p>
            </div>

            <div
              className={`grid grid-cols-2 gap-2.5 transition-opacity ${
                auditOnly ? 'opacity-50' : ''
              }`}
            >
              <label className="block">
                <span className={AI_LABEL}>Countdown</span>
                <span className="relative mt-1 block">
                  <input
                    type="number"
                    min={0}
                    disabled={auditOnly || busy !== null}
                    title={
                      auditOnly
                        ? 'Audit only never schedules a follow-up turn'
                        : 'Seconds before an automatic follow-up'
                    }
                    className={`${AI_INPUT} pr-7 disabled:cursor-not-allowed`}
                    value={draft.countdownSeconds}
                    onChange={(event) => updateDraft({ countdownSeconds: event.target.value })}
                  />
                  <span className="pointer-events-none absolute right-2.5 top-1/2 -translate-y-1/2 font-mono text-[11px] text-faint">
                    s
                  </span>
                </span>
              </label>
              <label className="block">
                <span className={AI_LABEL}>Max turns</span>
                <span className="relative mt-1 block">
                  <input
                    type="number"
                    min={1}
                    disabled={auditOnly || busy !== null}
                    title={
                      auditOnly
                        ? 'Audit only never schedules a follow-up turn'
                        : 'Hard cap on consecutive automatic turns'
                    }
                    className={`${AI_INPUT} pr-12 disabled:cursor-not-allowed`}
                    value={draft.maxConsecutiveTurns}
                    onChange={(event) =>
                      updateDraft({ maxConsecutiveTurns: event.target.value })
                    }
                  />
                  <span className="pointer-events-none absolute right-2.5 top-1/2 -translate-y-1/2 font-mono text-[11px] text-faint">
                    turn
                  </span>
                </span>
              </label>
            </div>
          </div>

          <div className="mt-3 grid gap-3 sm:grid-cols-2">
            <div>
              <div className="flex items-baseline justify-between gap-2">
                <span className={AI_LABEL}>Watcher model</span>
                {draft.model || draft.thinking ? (
                  <button
                    type="button"
                    disabled={busy !== null}
                    onClick={() => updateDraft({ model: '', thinking: '' })}
                    className="rounded px-1.5 py-0.5 text-[11px] font-medium text-muted transition-colors hover:bg-raised hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 disabled:opacity-40"
                  >
                    Use assistant model
                  </button>
                ) : null}
              </div>
              <div className="mt-1">
                <ModelCombobox
                  models={catalog?.models ?? []}
                  selectedModel={draft.model}
                  selectedThinking={draft.thinking || 'default'}
                  engineId={watcherEngineId}
                  disabled={busy !== null || catalog === null}
                  ariaLabel="Watcher model"
                  placeholder={catalog === null ? 'Loading models…' : 'Inherit assistant model'}
                  onChoose={(choice) =>
                    updateDraft({
                      model: choice.model,
                      thinking: choice.thinking === 'default' ? '' : choice.thinking,
                    })
                  }
                />
              </div>
              <p className={`mt-1 ${AI_HELPER}`}>
                {catalog === null
                  ? 'Reading the configured provider model catalog.'
                  : draft.model
                    ? 'Overrides the assistant model for watcher turns.'
                    : `Uses the assistant model${inheritedModel ? ` (${inheritedModel})` : ''}; pick one to override.`}
              </p>
            </div>

            <div>
              <span className={AI_LABEL}>Watcher reasoning</span>
              <div className="mt-1">
                {reasoningDefaultOnly ? (
                  <span className="inline-flex items-center rounded-full border border-line/70 bg-raised px-2.5 py-1 font-mono text-[11px] text-muted">
                    {catalog === null ? 'Loading…' : REASONING_NOT_ADVERTISED}
                  </span>
                ) : (
                  <Segmented
                    ariaLabel="Watcher reasoning effort"
                    value={thinkingValue}
                    disabled={busy !== null}
                    onChange={(value) =>
                      updateDraft({ thinking: value === 'default' ? '' : value })
                    }
                    options={modelThinking.map((option) => ({
                      value: option,
                      label: variantLabel(option),
                    }))}
                  />
                )}
              </div>
              <p className={`mt-1 ${AI_HELPER}`}>
                {draft.thinking
                  ? `Override: ${draft.thinking}.`
                  : `Default follows the assistant reasoning level${
                      inheritedThinking && inheritedThinking !== 'default'
                        ? ` (${inheritedThinking})`
                        : ''
                    }.`}
              </p>
            </div>
          </div>

          <div className="mt-3 flex flex-wrap items-center gap-2">
            <Switch
              checked={draft.presenceAware}
              disabled={auditOnly || busy !== null}
              onChange={(next) => updateDraft({ presenceAware: next })}
              label="Pause while typing"
            />
            <span
              className={`text-[12px] font-medium text-ink ${auditOnly ? 'opacity-50' : ''}`}
            >
              Pause while typing
            </span>
            <span className={`text-[11.5px] text-muted ${auditOnly ? 'opacity-50' : ''}`}>
              Countdown pauses while you are active
            </span>
          </div>

          <div className="mt-3">
            <div className="flex flex-wrap items-baseline justify-between gap-2">
              <label htmlFor="ai-watcher-instructions" className={AI_LABEL}>
                Standing instructions
              </label>
              <span className="text-[11.5px] text-muted">
                System prompt · survives context compaction
              </span>
            </div>
            <textarea
              id="ai-watcher-instructions"
              className={`${AI_TEXTAREA} mt-1 min-h-[76px] max-h-[160px] leading-5`}
              rows={3}
              value={draft.instructions}
              onChange={(event) => updateDraft({ instructions: event.target.value })}
              onInput={(event) => {
                const element = event.currentTarget;
                element.style.height = 'auto';
                element.style.height = `${Math.min(160, Math.max(76, element.scrollHeight))}px`;
              }}
              placeholder="Audit schema relations and draft edges after every change."
            />
          </div>

          <div className="mt-4 border-t border-line/70 pt-3.5">
            <div className="flex flex-wrap items-start justify-between gap-2">
              <div>
                <h5 className="text-[13px] font-medium text-ink">Allowed read tools</h5>
                <p className={`mt-0.5 flex items-center gap-1.5 ${AI_HELPER}`}>
                  <Lock className="h-3 w-3 shrink-0" aria-hidden="true" />
                  <span>
                    {allowedCount} tool{allowedCount === 1 ? '' : 's'} allowed · write access is
                    strictly blocked
                  </span>
                </p>
              </div>
              <button
                type="button"
                aria-expanded={showTools}
                onClick={() => setShowTools((value) => !value)}
                className="inline-flex items-center gap-1 rounded-md px-2 py-1 text-[11.5px] font-medium text-muted transition-colors hover:bg-raised hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
              >
                Customize tools
                {showTools ? (
                  <ChevronUp className="h-3.5 w-3.5" aria-hidden="true" />
                ) : (
                  <ChevronDown className="h-3.5 w-3.5" aria-hidden="true" />
                )}
              </button>
            </div>

            <div className="mt-2 flex flex-wrap gap-1.5">
              {toolGroups.map((group) => {
                const allOn = watcherNamespaceAllowed(draft.allowedTools, group.namespace);
                const partial = !allOn && group.tools.some((tool) => draft.allowedTools.includes(tool));
                return (
                  <button
                    key={group.namespace}
                    type="button"
                    aria-pressed={allOn}
                    disabled={busy !== null}
                    onClick={() =>
                      updateDraft({
                        allowedTools: toggleWatcherNamespace(
                          draft.allowedTools,
                          group.namespace
                        ),
                      })
                    }
                    title={`Toggle all ${group.namespace} read tools`}
                    className={`inline-flex items-center gap-1.5 rounded-full border px-2.5 py-1 font-mono text-[11px] transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 disabled:opacity-40 ${
                      allOn
                        ? 'border-accent/50 bg-accent/15 text-ink'
                        : partial
                          ? 'border-warn/40 bg-warn/10 text-ink'
                          : 'border-line bg-transparent text-muted hover:border-line-strong hover:text-ink'
                    }`}
                  >
                    <span
                      className={`h-1.5 w-1.5 shrink-0 rounded-full ${
                        allOn ? 'bg-accent' : partial ? 'bg-warn' : 'bg-line-strong'
                      }`}
                      aria-hidden="true"
                    />
                    <span>{group.label}</span>
                    <span className="text-faint">{group.count}</span>
                  </button>
                );
              })}
            </div>

            {showTools ? (
              <div className="mt-2.5 rounded-md border border-line bg-bg/40 p-2.5">
                <div className="grid grid-cols-2 gap-x-3 gap-y-1 sm:grid-cols-3">
                  {READ_ONLY_WATCHER_TOOLS.map((tool) => (
                    <label
                      key={tool}
                      className="flex min-w-0 cursor-pointer items-center gap-1.5 rounded px-1 py-0.5 text-[11px] text-muted hover:bg-raised/60"
                    >
                      <input
                        type="checkbox"
                        className="h-3 w-3 shrink-0 accent-accent"
                        checked={draft.allowedTools.includes(tool)}
                        onChange={() =>
                          updateDraft({
                            allowedTools: toggleWatcherTool(draft.allowedTools, tool),
                          })
                        }
                      />
                      <span className="min-w-0 truncate font-mono" title={tool}>
                        {tool}
                      </span>
                    </label>
                  ))}
                </div>
                <p className="mt-2 flex items-center gap-1.5 border-t border-line/60 pt-2 text-[10.5px] text-faint">
                  <Lock className="h-2.5 w-2.5 shrink-0" aria-hidden="true" />
                  Mutating tools are not available to watchers.
                </p>
              </div>
            ) : null}
          </div>
        </section>
      </div>

      <div
        className="flex shrink-0 flex-wrap items-center justify-between gap-2 border-t border-line px-5 py-2.5"
        data-project-audit-state
      >
        <div className="min-w-0">
          <p className="text-[12px] font-medium text-ink">Project audit state</p>
          <p className="mt-0.5 truncate text-[11.5px] text-muted">{auditStatus}</p>
          {lastRun ? (
            <p className="mt-0.5 truncate text-[11px] text-faint">
              Last run: {lastRun.name} → {watcherVerdictLabel(lastRun.run.verdict)}
              {lastRun.run.rationale ? ` · ${lastRun.run.rationale}` : ''}
            </p>
          ) : null}
        </div>
        <button
          type="button"
          disabled={busy !== null || !canUseScope || !runTarget}
          title={
            !scope
              ? 'Open a project to run watchers'
              : scope.compatibility
                ? 'Watchers are unavailable for the compatibility scope'
                : !runTarget
                  ? 'Create a watcher profile first'
                  : `Run a manual read-only check with ${runTarget.name}`
          }
          onClick={() => {
            if (runTarget) void runCheck(runTarget);
          }}
          className={AI_PILL_BUTTON}
        >
          {busy === `run:${runTarget?.id ?? ''}` ? (
            <Loader2 className="h-3.5 w-3.5 animate-spin" aria-hidden="true" />
          ) : null}
          Run check now
        </button>
      </div>

      <SettingsFooter
        leftLabel={creating ? 'Cancel' : 'Revert changes'}
        onLeft={handleLeftAction}
        leftDisabled={creating && !dirty}
        dirty={dirty}
        busy={busy !== null}
      >
        <Button
          type="button"
          variant="primary"
          size="sm"
          disabled={busy !== null}
          onClick={() => void saveProfile()}
        >
          {busy === 'save' ? (
            <Loader2 className="h-3.5 w-3.5 animate-spin" aria-hidden="true" />
          ) : (
            <Check className="h-3.5 w-3.5" aria-hidden="true" />
          )}
          {selectedProfile ? 'Save watcher' : 'Create watcher'}
        </Button>
      </SettingsFooter>
    </div>
  );
}
