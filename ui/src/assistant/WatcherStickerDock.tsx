import { useEffect, useState } from 'react';
import {
  controlScopeWatcherCountdown,
  fetchScopeFindings,
  fetchScopeWatchers,
  runScopeWatcher,
} from '../api';
import type {
  WatcherCountdownAction,
  WatcherFinding,
  WatcherRunResponse,
  WatcherScopeView,
} from '../lib/types';
import { useAssistant } from './AssistantProvider';
import WatcherSticker from './WatcherSticker';
import { groupFindingsByWatcher, stagedWatcherPrompt } from './watcher';

/**
 * Mounts the watcher sticker outside the assistant drawer so live countdowns
 * and stop notices stay visible when the panel is closed. It owns the scope
 * watcher fetch/poll loop and actions; the sticker is pure presentation.
 */
export default function WatcherStickerDock({
  panelOpen,
  panelWidth,
  onOpenAssistant,
}: {
  panelOpen: boolean;
  panelWidth: number;
  onOpenAssistant?: () => void;
}) {
  const { scope, setQuestion } = useAssistant();
  const [rows, setRows] = useState<WatcherScopeView[]>([]);
  const [runs, setRuns] = useState<Record<string, WatcherRunResponse>>({});
  const [findings, setFindings] = useState<Record<string, WatcherFinding[]>>({});
  const [busy, setBusy] = useState<string | null>(null);
  const [control, setControl] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const scopeId = scope?.id ?? null;
  const compatibility = scope?.compatibility === true;

  // Watchers are project state: reload on scope switch and drop stale results.
  useEffect(() => {
    setRows([]);
    setRuns({});
    setFindings({});
    setError(null);
    if (!scope || compatibility) return undefined;
    const controller = new AbortController();
    fetchScopeWatchers(scope, controller.signal)
      .then((next) => {
        if (!controller.signal.aborted) setRows(next);
      })
      .catch(() => {
        // An older server has no watcher route; the sticker simply stays hidden.
        if (!controller.signal.aborted) setRows([]);
      });
    return () => controller.abort();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [scopeId, compatibility]);

  // Countdowns and stop notices are live even while the assistant panel is closed.
  useEffect(() => {
    if (!scope || compatibility) return undefined;
    const controller = new AbortController();
    const timer = window.setInterval(() => {
      fetchScopeWatchers(scope, controller.signal)
        .then((next) => {
          if (!controller.signal.aborted) setRows(next);
        })
        .catch(() => undefined);
    }, 1000);
    return () => {
      controller.abort();
      window.clearInterval(timer);
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [scopeId, compatibility]);

  // A persisted verdict/finding update (manual or automatic) refreshes details.
  const findingsKey = rows
    .map((row) => `${row.profile.id}:${row.lastFinding ?? ''}:${row.lastSessionId ?? ''}`)
    .join('|');
  useEffect(() => {
    if (!scope || compatibility) return undefined;
    if (!rows.length) {
      setFindings({});
      return undefined;
    }
    const controller = new AbortController();
    fetchScopeFindings(scope, undefined, controller.signal)
      .then((next) => {
        if (!controller.signal.aborted) setFindings(groupFindingsByWatcher(next));
      })
      .catch(() => undefined);
    return () => controller.abort();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [findingsKey, scopeId, compatibility]);

  async function runCheck(watcher: WatcherScopeView) {
    if (!scope || compatibility || busy) return;
    const id = watcher.profile.id;
    setBusy(id);
    setError(null);
    try {
      const run = await runScopeWatcher(scope, id);
      setRuns((previous) => ({ ...previous, [id]: run }));
      setFindings((previous) => ({ ...previous, [id]: run.findings }));
      void Promise.all([fetchScopeWatchers(scope), fetchScopeFindings(scope)])
        .then(([nextRows, nextFindings]) => {
          setRows(nextRows);
          setFindings(groupFindingsByWatcher(nextFindings));
        })
        .catch(() => undefined);
      // The open panel refreshes its session tree; the sticker owns only watcher state.
      window.dispatchEvent(new Event('fnscope:watcher-run'));
    } catch (caught) {
      setError(caught instanceof Error ? caught.message : String(caught));
    } finally {
      setBusy(null);
    }
  }

  async function controlCountdown(
    watcher: WatcherScopeView,
    action: WatcherCountdownAction
  ) {
    if (!scope || compatibility || control) return;
    const id = watcher.profile.id;
    setControl(`${id}:${action}`);
    setError(null);
    try {
      const result = await controlScopeWatcherCountdown(scope, id, action);
      if (action === 'take_over' && result.prompt) {
        setQuestion(result.prompt);
        onOpenAssistant?.();
      }
      const next = await fetchScopeWatchers(scope).catch(() => null);
      if (next) setRows(next);
    } catch (caught) {
      setError(caught instanceof Error ? caught.message : String(caught));
    } finally {
      setControl(null);
    }
  }

  function stageRun(run: WatcherRunResponse) {
    const prompt = stagedWatcherPrompt(run);
    if (!prompt) return;
    setQuestion(prompt);
    onOpenAssistant?.();
  }

  return (
    <WatcherSticker
      rows={rows}
      runs={runs}
      findingsByWatcher={findings}
      busy={busy}
      control={control}
      error={error}
      panelOpen={panelOpen}
      panelWidth={panelWidth}
      onRun={(row) => void runCheck(row)}
      onControl={(row, action) => void controlCountdown(row, action)}
      onStage={stageRun}
    />
  );
}
