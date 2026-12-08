import React, { useCallback, useEffect, useMemo, useRef, useState, useSyncExternalStore } from 'react';
import { FolderOpen, FolderPlus, Inbox, Plus } from 'lucide-react';
import { AiSettingsDialog } from './ai';
import { AssistantActionsProvider, AssistantPanel } from './assistant';
import type { AssistantMention } from './assistant';
import AppShell from './components/AppShell';
import Button from './components/Button';
import ConfirmDialog from './components/ConfirmDialog';
import type { Crumb } from './components/BreadcrumbBar';
import EmptyState from './components/EmptyState';
import ProvenanceStrip, { type ActivityState } from './components/ProvenanceStrip';
import { ErrorState, LoadingState } from './components/StatusState';
import { ThemeProvider } from './components/ThemeProvider';
import { ToastProvider, useToast } from './components/Toast';
import TopBar from './components/TopBar';
import { Explorer } from './explorer';
import type { ExplorerError } from './explorer';
import {
  appendCrumb,
  backTrail,
  crumbFor,
  currentCrumb,
  prependCrumb,
  startTrail,
  truncateTrail,
} from './explorer/trail';
import { InvokeDrawer } from './invoke';
import InvokeEmpty from './invoke/InvokeEmpty';
import { NewProjectDialog } from './projects';
import {
  fetchScopeGraph,
  fetchScopeList,
  openWorkspace,
  refreshWorkspace,
  removeScope as removeScopeRequest,
} from './api';
import { desktopInvoke, isDesktopShell } from './lib/desktop';
import { indexFunctions, resolveDefaultFunctionId } from './lib/graph';
import type { NodeDirection } from './lib/nodeView';
import { isTypingTarget, viewForShortcut } from './lib/shortcuts';
import type {
  FnGraph,
  ScopeDescriptor,
  ScopeList,
  ScopeListResult,
  ShellStatus,
  ViewId,
} from './lib/types';
import {
  clampSidebarWidth,
  clampTerminalHeight,
  getUiState,
  hydrateUiState,
  setUiState,
  subscribeUiState,
} from './state/uiState';
import { pickInitialScopeId, rememberScopeId } from './state/scope';
import { useInvocationVisual } from './state/useInvocationVisual';
import { useMediaQuery } from './state/useMediaQuery';
import Terminal from './terminal';
import CanvasViews from './views';

type Boot =
  | { status: 'loading' }
  | { status: 'error'; message: string; detail?: string }
  | {
      status: 'ready';
      list: ScopeList;
      compatibility: boolean;
      prefetched?: { scopeId: string; graph: FnGraph };
    };

type GraphLoad =
  | { status: 'idle' }
  | { status: 'loading' }
  | { status: 'ready'; scopeId: string; graph: FnGraph }
  | { status: 'error'; scopeId: string; message: string; detail?: string };

function errorMessage(error: unknown): string {
  if (error instanceof Error) return error.message;
  return String(error);
}

function isAbortError(error: unknown): boolean {
  return error instanceof DOMException && error.name === 'AbortError';
}

/** The shared server can gain or lose projects while the window is open. */
const LIVE_SCOPE_INTERVAL_MS = 3000;

/** Sorted ids: two registry snapshots with the same key need no state change. */
function scopeIdKey(scopes: { id: string }[]): string {
  return scopes
    .map((scope) => scope.id)
    .sort()
    .join(',');
}

function WorkspaceApp() {
  const { push } = useToast();
  const ui = useSyncExternalStore(subscribeUiState, getUiState, getUiState);
  const [hydrated, setHydrated] = useState(() => !isDesktopShell());
  const [boot, setBoot] = useState<Boot>({ status: 'loading' });
  const [reloadKey, setReloadKey] = useState(0);
  const [scopeId, setScopeId] = useState<string | null>(null);
  const [graphLoad, setGraphLoad] = useState<GraphLoad>({ status: 'idle' });
  const [view, setView] = useState<ViewId>(() => getUiState().view);
  const [nodeDirection, setNodeDirection] = useState<NodeDirection>(
    () => getUiState().nodeDirection
  );
  const [search, setSearch] = useState('');
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [trail, setTrail] = useState<Crumb[]>([]);
  const [sidebarOpen, setSidebarOpen] = useState(() => {
    if (typeof window === 'undefined') return true;
    return getUiState().sidebarOpen ?? window.innerWidth >= 980;
  });
  const [terminalCwd, setTerminalCwd] = useState<string | null>(null);
  const [openingFolder, setOpeningFolder] = useState(false);
  const [scanActivity, setScanActivity] = useState<ActivityState | null>(null);
  const [terminalActivity, setTerminalActivity] = useState<ActivityState | null>(null);
  const activity = scanActivity ?? terminalActivity;
  const [drawerOpen, setDrawerOpen] = useState(false);
  const [drawerExpanded, setDrawerExpanded] = useState(false);
  const [focusSearchRequested, setFocusSearchRequested] = useState(false);
  const [runSignal, setRunSignal] = useState(0);
  const { visual: runVisual, begin: beginRun, settle: settleRun, reset: resetRun } =
    useInvocationVisual();
  const [aiSettingsOpen, setAiSettingsOpen] = useState(false);
  const [aiRevision, setAiRevision] = useState(0);
  const [newProjectOpen, setNewProjectOpen] = useState(false);
  const [assistantOpen, setAssistantOpen] = useState(false);
  const [assistantMention, setAssistantMention] = useState<AssistantMention | null>(null);
  const assistantSeq = useRef(0);
  const [removingScopeId, setRemovingScopeId] = useState<string | null>(null);
  const [removeTarget, setRemoveTarget] = useState<ScopeDescriptor | null>(null);
  const searchRef = useRef<HTMLInputElement>(null);
  const graphRequest = useRef(0);
  const scopeIdRef = useRef<string | null>(null);
  scopeIdRef.current = scopeId;

  const narrowSidebar = useMediaQuery('(max-width: 979px)');
  const narrowDrawer = useMediaQuery('(max-width: 1179px)');

  // The durable copy lives in the Tauri shell; boot waits for it so a restored
  // scope and view are not replaced by defaults a frame later.
  useEffect(() => {
    let cancelled = false;
    void hydrateUiState().then(() => {
      if (cancelled) return;
      const saved = getUiState();
      setView(saved.view);
      setNodeDirection(saved.nodeDirection);
      setSidebarOpen(saved.sidebarOpen ?? window.innerWidth >= 980);
      setHydrated(true);
    });
    return () => {
      cancelled = true;
    };
  }, []);

  // One effect persists the values the rest of the shell owns.
  useEffect(() => {
    if (!hydrated) return;
    setUiState({
      view,
      nodeDirection,
      ...(narrowSidebar ? {} : { sidebarOpen }),
    });
  }, [hydrated, view, nodeDirection, sidebarOpen, narrowSidebar]);

  useEffect(() => {
    if (hydrated && scopeId) setUiState({ scopeId });
  }, [scopeId, hydrated]);

  useEffect(() => {
    if (narrowSidebar) setSidebarOpen(false);
  }, [narrowSidebar]);

  useEffect(() => {
    if (narrowDrawer) setDrawerOpen(false);
  }, [narrowDrawer]);

  useEffect(() => {
    if (!hydrated) return;
    let cancelled = false;
    const controller = new AbortController();
    setBoot({ status: 'loading' });
    setScopeId(null);
    setGraphLoad({ status: 'idle' });
    setSearch('');
    setSelectedId(null);
    setTrail([]);

    (async () => {
      try {
        const result = await fetchScopeList(controller.signal);
        if (cancelled) return;
        const initialId = pickInitialScopeId(
          result.list.scopes,
          result.list.defaultScope,
          getUiState().scopeId
        );
        if (!initialId && result.list.scopes.length > 0) {
          throw new Error('The workspace did not list an available scope.');
        }
        if (initialId) rememberScopeId(initialId);
        setBoot({
          status: 'ready',
          list: result.list,
          compatibility: result.compatibility,
          prefetched:
            result.prefetched && result.prefetchedScopeId
              ? { scopeId: result.prefetchedScopeId, graph: result.prefetched }
              : undefined,
        });
        setScopeId(initialId);
      } catch (error) {
        if (cancelled || isAbortError(error)) return;
        setBoot({
          status: 'error',
          message: 'Could not load the workspace',
          detail: errorMessage(error),
        });
      }
    })();

    return () => {
      cancelled = true;
      controller.abort();
    };
  }, [reloadKey, hydrated]);

  // Only the registry list changes here; the selected scope, function, trail and
  // loaded graph stay put. A legacy single-scope server has no list to refresh.
  useEffect(() => {
    if (boot.status !== 'ready' || boot.compatibility) return;
    let cancelled = false;
    let timer: number | undefined;
    let inFlight: AbortController | null = null;

    const applyLiveScopes = (result: ScopeListResult) => {
      const selected = scopeIdRef.current;
      setBoot((current) => {
        if (current.status !== 'ready') return current;
        if (scopeIdKey(current.list.scopes) === scopeIdKey(result.list.scopes)) return current;
        return { ...current, list: result.list, compatibility: result.compatibility };
      });
      if (!selected || result.list.scopes.some((entry) => entry.id === selected)) return;
      const next = pickInitialScopeId(result.list.scopes, result.list.defaultScope, '');
      if (next) rememberScopeId(next);
      setScopeId(next);
      setSelectedId(null);
      setTrail([]);
    };

    const refresh = () => {
      if (inFlight || document.visibilityState === 'hidden') return;
      const controller = new AbortController();
      inFlight = controller;
      fetchScopeList(controller.signal)
        .then((result) => {
          if (!cancelled) applyLiveScopes(result);
        })
        .catch(() => {
          // A background poll never reports; the next tick simply tries again.
        })
        .finally(() => {
          if (inFlight === controller) inFlight = null;
        });
    };

    const stop = () => {
      window.clearInterval(timer);
      timer = undefined;
      inFlight?.abort();
      inFlight = null;
    };

    const start = () => {
      if (timer !== undefined || document.visibilityState === 'hidden') return;
      timer = window.setInterval(refresh, LIVE_SCOPE_INTERVAL_MS);
    };

    const onVisibilityChange = () => {
      if (document.visibilityState === 'hidden') {
        stop();
        return;
      }
      start();
      refresh();
    };

    start();
    document.addEventListener('visibilitychange', onVisibilityChange);
    return () => {
      cancelled = true;
      document.removeEventListener('visibilitychange', onVisibilityChange);
      stop();
    };
  }, [boot.status, boot.compatibility]);

  // Narrow deps on purpose: a background list refresh must not refetch the loaded graph.
  const bootPrefetched = boot.status === 'ready' ? boot.prefetched : undefined;

  useEffect(() => {
    if (boot.status !== 'ready' || !scopeId) return;
    const scope = boot.list.scopes.find((entry) => entry.id === scopeId);
    if (!scope) {
      setGraphLoad({
        status: 'error',
        scopeId,
        message: `Unknown scope: ${scopeId}`,
        detail: 'The selected scope is not present in /api/scopes.',
      });
      return;
    }

    if (bootPrefetched && bootPrefetched.scopeId === scopeId) {
      setGraphLoad({ status: 'ready', scopeId, graph: bootPrefetched.graph });
      return;
    }

    const controller = new AbortController();
    const request = ++graphRequest.current;
    setGraphLoad({ status: 'loading' });

    fetchScopeGraph(scope, controller.signal)
      .then((graph) => {
        if (controller.signal.aborted || graphRequest.current !== request) return;
        setGraphLoad({ status: 'ready', scopeId, graph });
      })
      .catch((error) => {
        if (controller.signal.aborted || graphRequest.current !== request) return;
        setGraphLoad({
          status: 'error',
          scopeId,
          message: `Could not load ${scope.label}`,
          detail: errorMessage(error),
        });
      });

    return () => controller.abort();
  }, [boot.status, bootPrefetched, scopeId]);

  useEffect(() => {
    if (!focusSearchRequested) return;
    setSidebarOpen(true);
    const frame = window.requestAnimationFrame(() => {
      const input = searchRef.current;
      if (input) {
        input.focus();
        input.select();
      }
      setFocusSearchRequested(false);
    });
    return () => window.cancelAnimationFrame(frame);
  }, [focusSearchRequested]);

  const focusSearch = useCallback(() => setFocusSearchRequested(true), []);
  const requestReload = useCallback(() => setReloadKey((key) => key + 1), []);

  /** Terminal scans write to the shared store; refresh the registry before reloading. */
  const refreshAfterTerminal = useCallback(async () => {
    try {
      await refreshWorkspace();
    } catch {
      // An older server still reloads the current manifests below.
    }
    requestReload();
  }, [requestReload]);

  /** Native picker, server-side scan, then select the newly registered scope. */
  const openFolder = useCallback(async () => {
    if (!isDesktopShell() || openingFolder) return;
    setOpeningFolder(true);
    try {
      const path = await desktopInvoke<string | null>('pick_folder');
      if (!path) return;
      const folder = path.split(/[\\/]/).filter(Boolean).pop() ?? path;
      setScanActivity({
        label: 'Scanning folder',
        detail: folder,
        startedAt: Date.now(),
      });
      const newScopeId = await openWorkspace(path);
      if (newScopeId) {
        rememberScopeId(newScopeId);
        setUiState({ scopeId: newScopeId, selectedFnId: null });
      }
      setTerminalCwd(path);
      push(`Scanned ${path}`, 'info');
      requestReload();
    } catch (error) {
      push(errorMessage(error), 'error');
    } finally {
      setScanActivity(null);
      setOpeningFolder(false);
    }
  }, [openingFolder, push, requestReload]);

  /** Mirror the terminal's running command into the status bar. */
  const handleTerminalActivity = useCallback(
    (next: { command: string; startedAt: number } | null) => {
      setTerminalActivity(
        next
          ? { label: 'Running command', detail: next.command, startedAt: next.startedAt }
          : null
      );
    },
    []
  );
  const openAiSettings = useCallback(() => setAiSettingsOpen(true), []);
  const openNewProject = useCallback(() => setNewProjectOpen(true), []);
  /** A created project is selected at once; the reload then shows its empty canvas. */
  const newProjectCreated = useCallback(
    (createdId: string) => {
      rememberScopeId(createdId);
      setUiState({ scopeId: createdId, selectedFnId: null });
      setNewProjectOpen(false);
      setSelectedId(null);
      setTrail([]);
      push('Project created. Its blueprint is saved.', 'info');
      requestReload();
    },
    [push, requestReload]
  );
  const closeDrawer = useCallback(() => {
    setDrawerOpen(false);
    // A finished run stays on the canvas; an in-flight one is cancelled and cleared.
    if (runVisual?.phase === 'running' || runVisual?.phase === 'revealing') resetRun();
  }, [runVisual, resetRun]);
  const mention = useCallback((id: string, label: string, detail: string) => {
    assistantSeq.current += 1;
    setAssistantMention({ seq: assistantSeq.current, id, label, detail });
    setDrawerOpen(false);
    setAssistantOpen(true);
  }, []);
  const openAssistant = useCallback(() => {
    setDrawerOpen(false);
    setAssistantOpen(true);
  }, []);
  const toggleAssistant = useCallback(() => {
    setAssistantOpen((current) => {
      if (!current) setDrawerOpen(false);
      return !current;
    });
  }, []);
  const assistantActions = useMemo(
    () => ({ mention, openAssistant }),
    [mention, openAssistant]
  );
  const aiSettingsSaved = useCallback(() => setAiRevision((revision) => revision + 1), []);
  const requestRemoveScope = useCallback((target: ScopeDescriptor) => {
    if (target.removable) setRemoveTarget(target);
  }, []);
  const cancelRemoveScope = useCallback(() => {
    if (!removingScopeId) setRemoveTarget(null);
  }, [removingScopeId]);
  const confirmRemoveScope = useCallback(async () => {
    const target = removeTarget;
    if (!target || removingScopeId) return;
    setRemovingScopeId(target.id);
    try {
      await removeScopeRequest(target.id);
      push(`Removed ${target.label}`, 'info');
      requestReload();
    } catch (error) {
      push(errorMessage(error), 'error');
    } finally {
      setRemovingScopeId(null);
      setRemoveTarget(null);
    }
  }, [push, removeTarget, removingScopeId, requestReload]);

  const scopes = boot.status === 'ready' ? boot.list.scopes : [];
  const scope = scopes.find((entry) => entry.id === scopeId) || null;
  const graph =
    graphLoad.status === 'ready' && graphLoad.scopeId === scopeId ? graphLoad.graph : null;
  const graphError =
    graphLoad.status === 'error' && graphLoad.scopeId === scopeId ? graphLoad : null;
  const compatibility = boot.status === 'ready' ? boot.compatibility : false;

  // Wait for the graph so the boot's temporary null does not erase the saved function.
  useEffect(() => {
    if (hydrated && graph && selectedId) setUiState({ selectedFnId: selectedId });
  }, [selectedId, hydrated, graph]);

  const graphIndex = useMemo(() => (graph ? indexFunctions(graph) : null), [graph]);
  const selectedFn = selectedId && graphIndex ? (graphIndex.get(selectedId) ?? null) : null;

  // The visual replay belongs to the function that was run; a new selection
  // owns a fresh canvas.
  useEffect(() => {
    resetRun();
  }, [selectedId, scopeId, resetRun]);

  // A loaded manifest owns a fresh selection unless the saved function still exists.
  useEffect(() => {
    if (!graph) {
      setSelectedId(null);
      setTrail([]);
      return;
    }
    const preferred = getUiState().selectedFnId;
    const preferredFn =
      preferred && graph.functions.some((entry) => entry.id === preferred) ? preferred : null;
    const id = preferredFn ?? resolveDefaultFunctionId(graph, scope?.defaultFunctionId ?? null);
    const fn = id ? (graph.functions.find((entry) => entry.id === id) ?? null) : null;
    setSelectedId(id);
    setTrail(fn ? startTrail(crumbFor(fn)) : []);
  }, [graph, scope?.defaultFunctionId]);

  let status: ShellStatus = 'loading';
  if (boot.status === 'error') status = 'error';
  else if (boot.status === 'ready' && graphError) status = 'error';
  else if (graph) status = graph.functions.length > 0 ? 'ready' : 'empty';
  else if (boot.status === 'ready' && !scope) status = 'ready';

  const error: ExplorerError | null =
    boot.status === 'error'
      ? { message: boot.message, detail: boot.detail }
      : graphError
        ? { message: graphError.message, detail: graphError.detail }
        : null;

  const selectFunction = useCallback(
    (id: string) => {
      const fn = graphIndex?.get(id);
      if (!fn) return;
      setSelectedId(id);
      setTrail(startTrail(crumbFor(fn)));
    },
    [graphIndex]
  );

  const followCaller = useCallback(
    (id: string) => {
      const fn = graphIndex?.get(id);
      if (!fn) return;
      setSelectedId(id);
      setTrail((prev) => prependCrumb(prev, crumbFor(fn)));
    },
    [graphIndex]
  );

  const followCallee = useCallback(
    (id: string) => {
      const fn = graphIndex?.get(id);
      if (!fn) return;
      setSelectedId(id);
      setTrail((prev) => appendCrumb(prev, crumbFor(fn)));
    },
    [graphIndex]
  );

  const openStory = useCallback(
    (id: string) => {
      selectFunction(id);
      setView('story');
    },
    [selectFunction]
  );

  const selectTrail = useCallback(
    (index: number) => {
      const trimmed = truncateTrail(trail, index);
      if (trimmed === trail) return;
      setTrail(trimmed);
      setSelectedId(currentCrumb(trimmed)?.id ?? null);
    },
    [trail]
  );

  const goBack = useCallback(() => {
    if (trail.length <= 1) return;
    const next = backTrail(trail);
    setTrail(next);
    setSelectedId(currentCrumb(next)?.id ?? null);
  }, [trail]);

  const openInvoke = useCallback(() => {
    if (!selectedFn) {
      push('Select a function in the explorer, then open the invoke sandbox.', 'info');
      return;
    }
    setAssistantOpen(false);
    setDrawerOpen(true);
  }, [selectedFn, push]);

  const requestRun = useCallback(() => {
    if (!selectedFn) {
      push('Select a function in the explorer, then run it here.', 'info');
      return;
    }
    if (!drawerOpen) {
      setAssistantOpen(false);
      setDrawerOpen(true);
      return;
    }
    setRunSignal((signal) => signal + 1);
  }, [selectedFn, drawerOpen, push]);

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.defaultPrevented) return;
      const typing = isTypingTarget(event.target);
      const command = event.metaKey || event.ctrlKey;

      if (command && event.key.toLowerCase() === 'k') {
        event.preventDefault();
        focusSearch();
        return;
      }

      if (command && event.key.toLowerCase() === 'j') {
        event.preventDefault();
        setUiState({ terminalOpen: !getUiState().terminalOpen });
        return;
      }

      if (command && event.key === 'Enter') {
        event.preventDefault();
        requestRun();
        return;
      }

      if (event.altKey && event.key === 'ArrowLeft' && !typing) {
        event.preventDefault();
        goBack();
        return;
      }

      if (event.key === 'Escape') {
        if (drawerOpen) {
          event.preventDefault();
          closeDrawer();
          return;
        }
        if (searchRef.current && document.activeElement === searchRef.current) {
          searchRef.current.blur();
          return;
        }
        if (narrowSidebar && sidebarOpen) {
          event.preventDefault();
          setSidebarOpen(false);
        }
        return;
      }

      if (typing || command || event.altKey) return;

      if (event.key === '/') {
        event.preventDefault();
        focusSearch();
        return;
      }

      const nextView = viewForShortcut(event.key);
      if (nextView) {
        event.preventDefault();
        setView(nextView);
      }
    };

    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [drawerOpen, closeDrawer, sidebarOpen, narrowSidebar, focusSearch, requestRun, goBack]);

  const selectScope = useCallback(
    (nextId: string) => {
      if (boot.status !== 'ready') return;
      const next = boot.list.scopes.find((scopeEntry) => scopeEntry.id === nextId);
      if (!next) {
        push(`Unknown scope: ${nextId}`, 'error');
        return;
      }
      if (!next.available) {
        push(`${next.label} is unavailable${next.error ? `: ${next.error}` : ''}`, 'error');
        return;
      }
      if (nextId === scopeId) return;
      rememberScopeId(nextId);
      setScopeId(nextId);
      setView('story');
      setSearch('');
      setSelectedId(null);
      setTrail([]);
      push(`Switched to ${next.label}`, 'info');
    },
    [boot, scopeId, push]
  );

  return (
    <AssistantActionsProvider value={assistantActions}>
      <>
      <AppShell
        topBar={
        <TopBar
          scopes={scopes}
          activeScope={scope}
          onSelectScope={selectScope}
          onRemoveScope={requestRemoveScope}
          removingScopeId={removingScopeId}
          scopeMenuDisabled={boot.status !== 'ready'}
          view={view}
          onChangeView={setView}
          trail={trail}
          onSelectTrail={selectTrail}
          functions={graph?.functions ?? []}
          onSelectFunction={selectFunction}
          onBack={goBack}
          backDisabled={trail.length <= 1}
          sidebarOpen={sidebarOpen}
          onToggleSidebar={() => setSidebarOpen((open) => !open)}
          assistantOpen={assistantOpen}
          onToggleAssistant={toggleAssistant}
          terminalOpen={ui.terminalOpen}
          onToggleTerminal={() => setUiState({ terminalOpen: !ui.terminalOpen })}
          desktop={isDesktopShell()}
          openingFolder={openingFolder}
          onOpenFolder={openFolder}
          onNewProject={openNewProject}
        />
      }
      sidebar={
        <Explorer
          graph={graph}
          selectedId={selectedId}
          onSelect={selectFunction}
          search={search}
          onSearchChange={setSearch}
          searchRef={searchRef}
          status={status}
          scope={scope}
          error={error}
          onRetry={requestReload}
        />
      }
      canvas={
        graph && graph.functions.length > 0 ? (
          <CanvasViews
            key={`${scopeId}:${selectedId ?? 'none'}`}
            graph={graph}
            fn={selectedFn}
            view={view}
            onCaller={followCaller}
            onCallee={followCallee}
            onSelect={selectFunction}
            onOpenStory={openStory}
            onInvoke={openInvoke}
            trail={trail}
            run={runVisual}
            nodeDirection={nodeDirection}
            onNodeDirectionChange={setNodeDirection}
          />
        ) : (
          <CanvasStatus
            status={status}
            scope={scope}
            error={error}
            onRetry={requestReload}
            onNewProject={openNewProject}
            onOpenFolder={openFolder}
            openingFolder={openingFolder}
            desktop={isDesktopShell()}
          />
        )
      }
      assistant={
        scope && selectedFn && graph ? (
          <AssistantPanel
            key={scope.id}
            scope={scope}
            fn={selectedFn}
            graph={graph}
            open={assistantOpen}
            onClose={() => {
              setAssistantOpen(false);
              setAssistantMention(null);
            }}
            mention={assistantMention}
            aiRevision={aiRevision}
            onOpenSettings={openAiSettings}
          />
        ) : null
      }
      assistantOpen={assistantOpen && Boolean(scope && selectedFn && graph)}
      drawer={
        scope && selectedFn ? (
          <InvokeDrawer
            key={`${scope.id}:${selectedFn.id}`}
            scope={scope}
            fn={selectedFn}
            compatibility={compatibility}
            runSignal={runSignal}
            expanded={drawerExpanded}
            onToggleExpanded={() => setDrawerExpanded((value) => !value)}
            runVisual={runVisual}
            onRunStart={beginRun}
            onRunSettled={settleRun}
            onRunReset={resetRun}
            onClose={closeDrawer}
          />
        ) : (
          <InvokeEmpty
            scope={scope}
            compatibility={compatibility}
            status={status}
            onClose={closeDrawer}
          />
        )
      }
      provenance={
        <ProvenanceStrip
          status={status}
          scope={scope}
          graph={graph}
          compatibility={compatibility}
          activity={activity}
        />
      }
      terminal={
        <Terminal
          open={ui.terminalOpen}
          height={ui.terminalHeight}
          cwd={terminalCwd}
          onClose={() => setUiState({ terminalOpen: false })}
          onHeightChange={(height) => setUiState({ terminalHeight: clampTerminalHeight(height) })}
          onWorkspaceChanged={refreshAfterTerminal}
          onActivity={handleTerminalActivity}
        />
      }
        sidebarOpen={sidebarOpen}
        sidebarWidth={ui.sidebarWidth}
        onSidebarWidthChange={(width) => setUiState({ sidebarWidth: clampSidebarWidth(width) })}
        drawerOpen={drawerOpen}
        drawerExpanded={drawerExpanded}
        onCloseSidebar={() => setSidebarOpen(false)}
        onCloseDrawer={closeDrawer}
      />
      <AiSettingsDialog
        open={aiSettingsOpen}
        onClose={() => setAiSettingsOpen(false)}
        onSaved={aiSettingsSaved}
      />
      <NewProjectDialog
        open={newProjectOpen}
        onClose={() => setNewProjectOpen(false)}
        onCreated={newProjectCreated}
      />
      <ConfirmDialog
        open={Boolean(removeTarget)}
        title="Remove scanned scope?"
        body={
          <>
            Remove <span className="font-medium text-ink">{removeTarget?.label}</span> from
            fnscope? This deletes its stored graph. Source files and the remote cache are not
            deleted.
          </>
        }
        confirmLabel="Remove scope"
        busy={Boolean(removeTarget && removingScopeId === removeTarget.id)}
        onConfirm={() => void confirmRemoveScope()}
        onCancel={cancelRemoveScope}
      />
      </>
    </AssistantActionsProvider>
  );
}

interface CanvasStatusProps {
  status: ShellStatus;
  scope: ScopeDescriptor | null;
  error: ExplorerError | null;
  onRetry: () => void;
  onNewProject: () => void;
  onOpenFolder: () => void;
  openingFolder: boolean;
  desktop: boolean;
}

/** Canvas states that precede a loaded graph; no view can invent facts without it. */
function CanvasStatus({
  status,
  scope,
  error,
  onRetry,
  onNewProject,
  onOpenFolder,
  openingFolder,
  desktop,
}: CanvasStatusProps) {
  if (status === 'loading') {
    return (
      <LoadingState
        label={scope ? `Loading ${scope.label}` : 'Loading workspace'}
        detail="Reading the local manifest from the fnscope server."
      />
    );
  }

  if (status === 'error') {
    return (
      <ErrorState
        title="The manifest could not be loaded"
        message={error?.message}
        detail={error?.detail}
        onRetry={onRetry}
      />
    );
  }

  const newProjectAction = (
    <Button variant="primary" onClick={onNewProject}>
      <Plus className="h-3.5 w-3.5" aria-hidden="true" />
      New project
    </Button>
  );

  if (!scope) {
    return (
      <EmptyState
        icon={<FolderPlus className="h-4 w-4" aria-hidden="true" />}
        title="Welcome to fnscope"
        description="No projects are stored yet. Create one to save its intended stack and design it here, or open a folder that already has code."
        action={newProjectAction}
      />
    );
  }

  if (status === 'empty') {
    // The project already exists; offer the next step for this project, never a second create.
    const scanAction = desktop ? (
      <Button variant="primary" onClick={onOpenFolder} disabled={openingFolder}>
        <FolderOpen className="h-3.5 w-3.5" aria-hidden="true" />
        {openingFolder ? 'Scanning…' : 'Open folder and scan'}
      </Button>
    ) : undefined;
    return (
      <EmptyState
        icon={<Inbox className="h-4 w-4" aria-hidden="true" />}
        title="This scope is empty"
        description="The blueprint is saved. Add code to this folder, then scan it; functions will appear here. In a terminal you can run fnscope open <path>."
        action={scanAction}
      />
    );
  }

  return (
    <EmptyState
      icon={<Inbox className="h-4 w-4" aria-hidden="true" />}
      title="No scope selected"
      description="The workspace did not return an available scope."
    />
  );
}

/** App owns providers and the workspace state; main.tsx only mounts it. */
export default function App() {
  return (
    <ThemeProvider>
      <ToastProvider>
        <WorkspaceApp />
      </ToastProvider>
    </ThemeProvider>
  );
}
