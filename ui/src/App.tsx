import React, { useCallback, useEffect, useMemo, useRef, useState, useSyncExternalStore } from 'react';
import { AiSettingsDialog, broadcastAiSettingsChanged } from './ai';
import { AssistantActionsProvider, AssistantPanel, AssistantProvider, LiveOperatorHud } from './assistant';
import TasksStickerDock from './assistant/TasksStickerDock';
import { WatchersDialog, WatcherStickerDock } from './watchers';
import { AnnotationsProvider } from './annotations/AnnotationsContext';
import { buildScreenSnapshot } from './assistant/screenSnapshot';
import type { AssistantMention } from './assistant';
import { terminalShowState } from './assistant/actions';
import { buildContextHeader } from './assistant/contextHeader';
import { UiBridgeClient } from './platform/uiBridge';
import { captureViewport } from './vision';
import AppShell from './components/AppShell';
import DetachablePanel from './components/DetachablePanel';
import DetachedWindowStatusBar from './components/DetachedWindowStatusBar';
import CanvasStatus from './components/CanvasStatus';
import ConfirmDialog from './components/ConfirmDialog';
import FileEditor from './components/FileEditor';
import type { Crumb } from './components/BreadcrumbBar';
import ProvenanceStrip, { type ActivityState } from './components/ProvenanceStrip';
import { ThemeProvider } from './components/ThemeProvider';
import { ToastProvider, useToast } from './components/Toast';
import TopBar from './components/TopBar';
import ScopeTrailBar from './components/ScopeTrailBar';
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
import {
  boundaryTrail,
  resolveScopeBoundary,
  zoomInBoundary,
  zoomOutBoundary,
  type ScopeBoundaryView,
  type ScopeLevel,
} from './scope/scopeBoundary';
import { InvokeDrawer } from './invoke';
import InvokeEmpty from './invoke/InvokeEmpty';
import { useFileWorkspace } from './files/useFileWorkspace';
import { revealForFunction } from './files/editorReveal';
import FileEditorSurface from './files/FileEditorSurface';
import { useDrawerClearance } from './assistant/useDrawerClearance';
import { useTerminalHeightClamp } from './state/useTerminalHeightClamp';
import { terminalAgentApi } from './terminal/agentApi';
import { NewProjectDialog } from './projects';
import { GoalDialog, type WorkspaceTab } from './goals';
import type { BlueprintDraft } from './blueprints/blueprint';
import {
  applyBlueprintPatch,
  createDraft,
  createSchema,
  deleteDraft as deleteDraftRequest,
  deleteSchema as deleteSchemaRequest,
  fetchBlueprintCheck,
  fetchDrafts,
  fetchProjectChanges,
  fetchScopeGraph,
  fetchScopeList,
  fetchSchemaLinks,
  fetchSchemas,
  generateCode,
  invokeFunction,
  openWorkspace,
  openWorkspaceDetailed,
  refreshWorkspace,
  removeScope as removeScopeRequest,
  scopeEventsUrl,
  updateDraft,
  updateSchema,
} from './api';
import {
  buildDraftPayload,
  draftsEqual,
  newDraftEdge,
  normalizeDraftRecord,
} from './drafts/index';
import { generatedFnIds as planFnIds, type GeneratePlan } from './blueprints/codegen';
import {
  mergeSeverities,
  type BlueprintFinding,
  type BlueprintPatch,
  type BlueprintSeverity,
} from './blueprints/blueprintCheck';
import {
  closePanelWindow,
  createPanelWindow,
  desktopInvoke,
  focusPanelWindow,
  isDesktopShell,
  listenPanelClosed,
  listPanelWindows,
} from './platform/desktop';
import { ApiWorkspaceWindow } from './apiworkbench/workspaceWindow';
import {
  API_WORKSPACE,
  PANEL_SCOPE,
  PANEL_SELECTION,
  PANEL_WINDOW,
  panelIdFromWindowLabel,
  panelWindowLabel, panelWindowTitle,
  reconcilePanelModes,
} from './state/panelRecovery';
import { indexFunctions, resolveDefaultFunctionId } from './graph/graph';
import { SourceControlHost, useCanvasChangeSync, useSourceControlHost, changeMarksFromEvent,
  changeSourceLabel, clearJustUpdated, marksFromChanges, mergeChangeMarks,
  parseGraphChanged, type ChangeMark } from './source-control';
import type { NodeDirection } from './views/nodeViewModel';
import { buildSchemaPayload, normalizeSchemaRecord, schemaListsEqual } from './schemas/schema';
import type { FunctionSchemaLink } from './schemas/schemaLinks';
import { flushSync } from 'react-dom';
import type { CanvasSelection } from './state/selection';
import { normalizeViewId } from './lib/viewId';
import { workspaceLabel, workspaceWindowTitle } from './scope/workspaceIdentity';
import { useNativeShell } from './platform/useNativeShell';
import { isTypingTarget, viewForShortcut } from './state/shortcuts';
import type {
  ContextRef,
  DraftFnRecord,
  FnGraph,
  FnRecord,
  FnSchemaEdge,
  SchemaRecord,
  SchemaRelation,
  ScopeDescriptor,
  ScopeList,
  ScopeListResult,
  ShellStatus,
  ViewId,
} from './types/index';
import DraftInspector from './drafts/DraftInspector';
import GenerateDialog from './views/codegen/GenerateDialog';
import SchemaInspector from './schemas/SchemaInspector';
import {
  clampAssistantWidth,
  clampSidebarWidth,
  clampTerminalHeight,
  getUiState,
  hydrateUiState,
  setUiState,
  subscribeUiState,
  type PanelBounds,
  type PanelId,
  type PanelMode,
} from './state/uiState';
import { useWorkspacePanelBridge } from './state/useWorkspacePanelBridge';
import { useDetachedWindowSync, noteDetachedWindowOpened, noteDetachedWindowClosed } from './state/useDetachedWindows';
import { useShortcutEvents } from './state/useShortcutEvents';
import { useQuoteRevealTarget } from './state/useQuoteRevealTarget';
import { pickInitialScopeId, rememberScopeId, scopeIdKey } from './state/scope';
import { errorMessage, isAbortError } from './state/errors';
import { useInvocationVisual } from './state/useInvocationVisual';
import { useMediaQuery } from './state/useMediaQuery';
import Terminal from './terminal';
import {
  readTerminalTail,
  runTerminalCommand,
  sendTerminalBytes,
} from './terminal/agent';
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

/** The shared server can gain or lose projects while the window is open. */
const LIVE_SCOPE_INTERVAL_MS = 3000;

/** How long a changed node keeps its pulse before settling into a calm badge. */
const CHANGE_PULSE_MS = 3000;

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
  /** Unreviewed live change marks by function id; the ledger seeds, SSE merges. */
  const [recentChanges, setRecentChanges] = useState<Map<string, ChangeMark>>(() => new Map());
  const [trail, setTrail] = useState<Crumb[]>([]);
  /** Explicit five-level boundary chosen by a click, zoom control or agent. */
  const [scopeLevel, setScopeLevel] = useState<ScopeLevel>('project');
  const [scopeTarget, setScopeTarget] = useState('');
  const [sidebarOpen, setSidebarOpen] = useState(() => {
    if (typeof window === 'undefined') return true;
    return getUiState().sidebarOpen ?? window.innerWidth >= 980;
  });
  const [terminalCwd, setTerminalCwd] = useState<{ path: string; scopeId: string | null } | null>(null);
  const [openingFolder, setOpeningFolder] = useState(false);
  const [scanActivity, setScanActivity] = useState<ActivityState | null>(null);
  const [terminalActivity, setTerminalActivity] = useState<ActivityState | null>(null);
  const activity = scanActivity ?? terminalActivity;
  const [drawerOpen, setDrawerOpen] = useState(false);
  const [drawerExpanded, setDrawerExpanded] = useState(false);
  /** Frontend tool handlers for the UI bridge; arguments were validated server-side. */
  const actionHandlersRef = useRef<Record<string, (args: Record<string, unknown>) => unknown>>({});
  const uiBridgeClient = useMemo(() => new UiBridgeClient(), []);

  // Desktop dispatch comes over native Tauri IPC events; the browser lane gets
  // the same window event from the SSE listener in AssistantProvider.
  useEffect(
    () =>
      uiBridgeClient.subscribe((command) => {
        window.dispatchEvent(new CustomEvent('fnscope:app-command', { detail: command }));
      }),
    [uiBridgeClient]
  );
  const [focusSearchRequested, setFocusSearchRequested] = useState(false);
  const [runSignal, setRunSignal] = useState(0);
  const { visual: runVisual, begin: beginRun, settle: settleRun, reset: resetRun } =
    useInvocationVisual();
  const [aiSettingsOpen, setAiSettingsOpen] = useState(false);
  const [aiSettingsTab, setAiSettingsTab] = useState<'model' | 'provider'>('model');
  const [watchersOpen, setWatchersOpen] = useState(false);
  const [watchersInitialId, setWatchersInitialId] = useState<string | null>(null);
  const [aiRevision, setAiRevision] = useState(0);
  const [newProjectOpen, setNewProjectOpen] = useState(false);
  const [goalOpen, setGoalOpen] = useState(false);
  const [goalInitialTab, setGoalInitialTab] = useState<WorkspaceTab>('annotations');
  /** Optional stack prefill from the assistant's ui.newProject action. */
  const [newProjectDraft, setNewProjectDraft] = useState<Partial<BlueprintDraft> | null>(null);
  const [assistantOpen, setAssistantOpen] = useState(false);
  const [assistantMention, setAssistantMention] = useState<AssistantMention | null>(null);
  const [assistantHighlightSeq, setAssistantHighlightSeq] = useState<number | null>(null);
  const [invokeOverride, setInvokeOverride] = useState<'simulate' | 'live' | null>(null);
  const [appHighlight, setAppHighlight] = useState<{
    nodeIds: string[];
    edgeIds: string[];
    file?: string;
    line?: number;
    reason?: string;
  } | null>(null);
  const assistantSeq = useRef(0);
  const [removingScopeId, setRemovingScopeId] = useState<string | null>(null);
  const [removeTarget, setRemoveTarget] = useState<ScopeDescriptor | null>(null);
  const [schemas, setSchemas] = useState<SchemaRecord[]>([]);
  const [schemaLinks, setSchemaLinks] = useState<FunctionSchemaLink[]>([]);
  const [schemasLoaded, setSchemasLoaded] = useState(false);
  const [schemaSelectedId, setSchemaSelectedId] = useState<string | null>(null);
  const [schemaSelectedIds, setSchemaSelectedIds] = useState<string[]>([]);
  const [schemaEditor, setSchemaEditor] = useState<{
    mode: 'create' | 'edit';
    schemaId: string | null;
  } | null>(null);
  const [schemaRefreshKey, setSchemaRefreshKey] = useState(0);
  const schemaEditorRef = useRef<typeof schemaEditor>(null);
  schemaEditorRef.current = schemaEditor;
  const schemasLoadedRef = useRef(false);
  schemasLoadedRef.current = schemasLoaded;
  const schemaScopeRef = useRef<string | null>(null);
  const schemaNodePinned = useRef<string | null>(null);
  const [drafts, setDrafts] = useState<DraftFnRecord[]>([]);
  const [draftsLoaded, setDraftsLoaded] = useState(false);
  const [blueprintFindings, setBlueprintFindings] = useState<BlueprintFinding[]>([]);
  const [draftSelectedIds, setDraftSelectedIds] = useState<string[]>([]);
  const [draftEditor, setDraftEditor] = useState<{
    mode: 'create' | 'edit';
    fnId: string | null;
  } | null>(null);
  const [draftRefreshKey, setDraftRefreshKey] = useState(0);
  const draftEditorRef = useRef<typeof draftEditor>(null);
  draftEditorRef.current = draftEditor;
  const draftsLoadedRef = useRef(false);
  draftsLoadedRef.current = draftsLoaded;
  const draftScopeRef = useRef<string | null>(null);
  const [generatePlan, setGeneratePlan] = useState<GeneratePlan | null>(null);
  const [generateOverwrite, setGenerateOverwrite] = useState(false);
  const [generatedFnIds, setGeneratedFnIds] = useState<string[]>([]);
  const searchRef = useRef<HTMLInputElement>(null);
  const pendingOpenRef = useRef<{ scopeId: string; file: string } | null>(null);
  const graphRequest = useRef(0);
  const scopeIdRef = useRef<string | null>(null);
  scopeIdRef.current = scopeId;
  // The event subscription is long-lived; it reads the latest selection and
  // index through refs instead of reconnecting on every graph render.
  const selectedIdRef = useRef<string | null>(null);
  selectedIdRef.current = selectedId;
  const graphIndexRef = useRef<Map<string, FnRecord> | null>(null);
  const selectFunctionRef = useRef<(id: string) => void>(() => {});
  const pulseTimer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const { files: workspaceFiles, directories: workspaceDirectories, filesTruncated, openFile, editorReveal, changeSignal: fileChangeSignal, openFileAt, syncFileTarget, closeFile, confirmDiscard: confirmFileDiscard, setFileDirty, notifyWorkspacePaths, createFile, createFolder, renameFile, deleteFile } = useFileWorkspace({
    scopeId,
    onNotify: push,
    onOpenFile: () => {
      setAssistantOpen(false);
      if (schemaEditor) setSchemaRefreshKey((key) => key + 1);
      setSchemaEditor(null); setSchemaSelectedId(null); setSchemaSelectedIds([]);
      if (draftEditor) setDraftRefreshKey((key) => key + 1);
      setDraftEditor(null); setDraftSelectedIds([]);
      setDrawerOpen(true); setDrawerExpanded(true);
    },
  });
  const panels = ui.panels;
  const stickerClearance = useDrawerClearance(Boolean(openFile && drawerOpen));
  const canPopOut = isDesktopShell();
  const updatePanel = useCallback((panelId: PanelId, patch: Partial<{ mode: PanelMode; bounds: PanelBounds }>) => {
    const currentPanels = getUiState().panels; const wasWindow = currentPanels[panelId].mode === 'window';
    setUiState({ panels: { ...currentPanels, [panelId]: { ...currentPanels[panelId], ...patch } } });
    if (patch.mode === 'window') noteDetachedWindowOpened(panelWindowLabel(panelId));
    else if (patch.mode && patch.mode !== 'window' && wasWindow) noteDetachedWindowClosed(panelWindowLabel(panelId));
  }, []);
  const setPanelMode = useCallback(
    (panelId: PanelId, mode: PanelMode) => updatePanel(panelId, { mode }),
    [updatePanel]
  );
  const setPanelBounds = useCallback(
    (panelId: PanelId, bounds: PanelBounds) => updatePanel(panelId, { bounds }),
    [updatePanel]
  );
  const reconcileOrphanedPanels = useCallback(async () => {
    if (PANEL_WINDOW) return;
    const openLabels = await listPanelWindows();
    const reconciled = reconcilePanelModes(getUiState().panels, openLabels);
    if (reconciled.changed) { setUiState({ panels: reconciled.panels }); reconciled.recoveredIds.forEach((id) => noteDetachedWindowClosed(panelWindowLabel(id))); }
  }, []);

  const ensurePanelReachable = useCallback(
    async (panelId: PanelId): Promise<'focused' | 'docked'> => {
      if (PANEL_WINDOW || getUiState().panels[panelId].mode !== 'window') return 'docked';
      const label = panelWindowLabel(panelId);
      const openLabels = await listPanelWindows();
      if (openLabels.includes(label) && (await focusPanelWindow(label))) {
        return 'focused';
      }
      updatePanel(panelId, { mode: 'docked' });
      return 'docked';
    },
    [updatePanel]
  );

  const popOutPanel = useCallback(
    async (panelId: PanelId) => {
      if (!canPopOut) return;
      const label = panelWindowLabel(panelId);
      const openLabels = await listPanelWindows();
      if (openLabels.includes(label) && (await focusPanelWindow(label))) {
        updatePanel(panelId, { mode: 'window' });
        return;
      }
      const url = new URL(`${window.location.origin}/`);
      url.searchParams.set('panel', panelId);
      if (scopeId) url.searchParams.set('scope', scopeId);
      if (panelId === 'inspector') {
        if (openFile) {
          url.searchParams.set('kind', 'file');
          url.searchParams.set('id', openFile);
        } else if (draftSelectedIds[0]) {
          url.searchParams.set('kind', 'draft');
          url.searchParams.set('id', draftSelectedIds[0]);
        } else if (schemaSelectedIds[0]) {
          url.searchParams.set('kind', 'schema');
          url.searchParams.set('id', schemaSelectedIds[0]);
        } else if (selectedId) {
          url.searchParams.set('kind', 'fn');
          url.searchParams.set('id', selectedId);
        }
      }
      const scopeLabel = boot.status === 'ready'
        ? boot.list.scopes.find((entry) => entry.id === scopeId)?.label : undefined;
      const opened = await createPanelWindow(
        label,
        url.toString(),
        panelWindowTitle(panelId, scopeLabel)
      );
      if (opened) updatePanel(panelId, { mode: 'window' });
    },
    [canPopOut, scopeId, draftSelectedIds, schemaSelectedIds, selectedId, openFile, updatePanel, boot]
  );

  // A pop-out window renders one panel only; the data hooks still run.
  useEffect(() => {
    if (!PANEL_WINDOW) return;
    const root = document.documentElement;
    root.dataset.panelWindow = PANEL_WINDOW;
    if (PANEL_SCOPE) {
      setScopeId(PANEL_SCOPE);
      rememberScopeId(PANEL_SCOPE);
    }
    if (PANEL_WINDOW === 'assistant') setAssistantOpen(true);
    if (PANEL_WINDOW === 'terminal') {
      setUiState({ terminalOpen: true, terminalMaximized: false, terminalTab: 'pty' });
    }
    if (PANEL_WINDOW === 'inspector') {
      setDrawerOpen(true);
      if (PANEL_SELECTION?.kind === 'draft') {
        setDraftEditor({ mode: 'edit', fnId: PANEL_SELECTION.id });
        setDraftSelectedIds([PANEL_SELECTION.id]);
      } else if (PANEL_SELECTION?.kind === 'schema') {
        setSchemaEditor({ mode: 'edit', schemaId: PANEL_SELECTION.id });
        setSchemaSelectedIds([PANEL_SELECTION.id]);
      } else if (PANEL_SELECTION?.kind === 'fn') {
        setSelectedId(PANEL_SELECTION.id);
      }
    }
    return () => {
      delete root.dataset.panelWindow;
    };
  }, []);

  // A panel whose pop-out vanished (crash, shutdown, force-quit) must come back
  // to the dock — wait for hydration so Tauri's ui-state.json is checked, not
  // the empty initial localStorage snapshot. Also re-check when the main window
  // regains focus so an orphaned window-mode panel never stays hidden.
  useEffect(() => {
    if (PANEL_WINDOW || !hydrated) return;
    void reconcileOrphanedPanels();
    const onFocus = () => void reconcileOrphanedPanels();
    window.addEventListener('focus', onFocus);
    return () => window.removeEventListener('focus', onFocus);
  }, [hydrated, reconcileOrphanedPanels]);

  // Native window destruction also docks the panel in case WebView2 skips
  // beforeunload or drops BroadcastChannel during OS close.
  useEffect(() => {
    if (PANEL_WINDOW) return;
    let dispose: (() => void) | null = null;
    let cancelled = false;
    void listenPanelClosed((panelId) => {
      const resolved =
        panelId === 'assistant' || panelId === 'terminal' || panelId === 'inspector'
          ? panelId
          : panelIdFromWindowLabel(panelId);
      if (resolved) updatePanel(resolved, { mode: 'docked' });
    }).then((unlisten) => {
      if (cancelled) unlisten();
      else dispose = unlisten;
    });
    return () => {
      cancelled = true;
      dispose?.();
    };
  }, [updatePanel]);

  // Re-apply the pop-out target once the scope data arrives; boot may clear an
  // editor that was requested before the schema/draft list existed.
  useEffect(() => {
    if (PANEL_WINDOW !== 'inspector' || PANEL_SELECTION?.kind !== 'file' || !scopeId) return;
    openFileAt(PANEL_SELECTION.id);
  }, [scopeId, openFileAt]);

  useEffect(() => {
    if (!PANEL_WINDOW || !PANEL_SELECTION) return;
    if (PANEL_SELECTION.kind === 'schema' && schemas.some((schema) => schema.id === PANEL_SELECTION.id)) {
      setSchemaSelectedIds([PANEL_SELECTION.id]);
      setSchemaEditor((current) =>
        current?.schemaId === PANEL_SELECTION.id ? current : { mode: 'edit', schemaId: PANEL_SELECTION.id }
      );
      setDrawerOpen(true);
    } else if (
      PANEL_SELECTION.kind === 'draft' &&
      drafts.some((draft) => draft.id === PANEL_SELECTION.id)
    ) {
      setDraftSelectedIds([PANEL_SELECTION.id]);
      setDraftEditor((current) =>
        current?.fnId === PANEL_SELECTION.id ? current : { mode: 'edit', fnId: PANEL_SELECTION.id }
      );
      setDrawerOpen(true);
    }
  }, [schemas, drafts]);

  useTerminalHeightClamp();
  useDetachedWindowSync();
  useWorkspacePanelBridge({
    panelWindow: PANEL_WINDOW,
    scopeId,
    selectedId,
    draftSelectedIds,
    schemaSelectedIds,
    view,
    theme: ui.theme, openFile, reveal: editorReveal, liveOperatorEnabled: ui.liveOperatorEnabled, liveOperatorPos: ui.liveOperatorPos,
    scopeIdRef,
    selectedIdRef,
    graphIndexRef,
    onScopeId: (id) => {
      setScopeId(id);
      rememberScopeId(id);
    },
    onView: (next) => setView(next),
    onTheme: (theme) => setUiState({ theme }),
    onSelected: (id, fn) => {
      if (!id) {
        setSelectedId(null);
        setTrail([]);
        setScopeLevel('project');
        setScopeTarget('');
        return;
      }
      setSelectedId(id);
      if (!fn) return;
      setTrail(startTrail(crumbFor(fn)));
      setScopeLevel('function');
      setScopeTarget(id);
    },
    setDraftSelectedIds,
    setSchemaSelectedIds,
    setSchemaSelectedId,
    onOpenRemoteFile: (path, reveal) => {
      syncFileTarget(path, reveal);
      setDrawerOpen(true);
    },
    onPanelClosed: (panel) => {
      if (!PANEL_WINDOW && (panel === 'assistant' || panel === 'terminal' || panel === 'inspector')) {
        updatePanel(panel, { mode: 'docked' });
      }
    },
  });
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

  // An audit belongs to one project snapshot; a scope switch must not leak badges.
  useEffect(() => {
    setBlueprintFindings([]);
  }, [scopeId]);

  // Generated chips belong to one project's last apply; a scope switch clears both.
  useEffect(() => {
    setGeneratePlan(null);
    setGeneratedFnIds([]);
  }, [scopeId]);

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
        const initialId = pickInitialScopeId(result.list.scopes, result.list.defaultScope, PANEL_SCOPE ?? getUiState().scopeId);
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
      if (!confirmFileDiscard()) return;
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
  }, [boot.status, boot.compatibility, confirmFileDiscard]);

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
          message: `Could not load ${workspaceLabel(scope)}`,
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
  const requestReload = useCallback(() => { if (!confirmFileDiscard()) return; setReloadKey((key) => key + 1); }, [confirmFileDiscard]);

  /**
   * Re-read the active manifest without a loading state, so an apply that adds
   * generated functions keeps the Node canvas mounted and its zoom/pan intact.
   */
  const refreshGraph = useCallback(async (target: ScopeDescriptor) => {
    const request = ++graphRequest.current;
    try {
      const next = await fetchScopeGraph(target);
      if (graphRequest.current !== request) return;
      setGraphLoad({ status: 'ready', scopeId: target.id, graph: next });
    } catch {
      // Generation succeeded; keep the last good manifest instead of blanking it.
    }
  }, []);

  /** Terminal scans write to the shared store; refresh the registry before reloading. */
  const refreshAfterTerminal = useCallback(async () => {
    try {
      await refreshWorkspace();
    } catch {
      // An older server still reloads the current manifests below.
    }
    requestReload();
  }, [requestReload]);

  // Once a scope opened from OS argv/dialog/drag-drop is active, reveal its file.
  useEffect(() => {
    const pending = pendingOpenRef.current;
    if (!pending || !scopeId || scopeId !== pending.scopeId) return;
    pendingOpenRef.current = null;
    openFileAt(pending.file);
  }, [scopeId, openFileAt]);

  /** Open one folder or file path from argv, drag-drop or the native file dialog. */
  const openPathFromOs = useCallback(
    async (path: string) => {
      const target = String(path || '').trim();
      if (!target || !closeFile()) return;
      try {
        const opened = await openWorkspaceDetailed(target);
        if (!opened.scopeId) return;
        rememberScopeId(opened.scopeId);
        setUiState({ scopeId: opened.scopeId, selectedFnId: null });
        setTerminalCwd({ path: opened.folderPath || target, scopeId: opened.scopeId });
        if (opened.file) pendingOpenRef.current = { scopeId: opened.scopeId, file: opened.file };
        push(`Opened ${target}`, 'info');
        requestReload();
      } catch (error) {
        push(errorMessage(error), 'error');
      }
    },
    [closeFile, push, requestReload]
  );
  const pickOpenFile = useCallback(async () => {
    if (!isDesktopShell()) return;
    try {
      const path = await desktopInvoke<string | null>('pick_file');
      if (path) await openPathFromOs(path);
    } catch (error) {
      push(errorMessage(error), 'error');
    }
  }, [openPathFromOs, push]);

  /** Native picker, server-side scan, then select the newly registered scope. */
  const openFolder = useCallback(async () => {
    if (!isDesktopShell() || openingFolder) return;
    if (!closeFile()) return;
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
      setTerminalCwd({ path, scopeId: newScopeId });
      push(`Opened ${folder}`, 'info');
      requestReload();
    } catch (error) {
      push(errorMessage(error), 'error');
    } finally {
      setScanActivity(null);
      setOpeningFolder(false);
    }
  }, [openingFolder, push, requestReload, closeFile]);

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
  const openAiSettings = useCallback((tab: 'model' | 'provider' = 'model') => {
    setWatchersOpen(false);
    setWatchersInitialId(null);
    setAiSettingsTab(tab);
    setAiSettingsOpen(true);
  }, []);
  /** Opens the dedicated watcher workspace, optionally on one profile. */
  const openWatchersDialog = useCallback((watcherId?: string | null) => {
    const id = typeof watcherId === 'string' ? watcherId.trim() : '';
    setWatchersInitialId(id || null);
    setAiSettingsOpen(false);
    setGoalOpen(false);
    setWatchersOpen(true);
  }, []);
  const openNewProject = useCallback(() => {
    setNewProjectDraft(null);
    setNewProjectOpen(true);
  }, []);
  /** Opens the same dialog with the assistant's stack suggestion applied. */
  const openNewProjectWith = useCallback((prefill: Partial<BlueprintDraft>) => {
    setNewProjectDraft(prefill);
    setNewProjectOpen(true);
  }, []);
  /** File creation from the canvas or native menu: reveal the explorer, then open its input. */
  const openExplorerCreate = useCallback((kind: 'file' | 'folder') => {
    setSidebarOpen(true);
    window.dispatchEvent(new CustomEvent(`fnscope:explorer-new-${kind}`));
  }, []);
  /** A created project is selected at once; the reload opens its folder workspace. */
  const newProjectCreated = useCallback(
    (createdId: string) => {
      if (!closeFile()) return;
      rememberScopeId(createdId);
      setUiState({ scopeId: createdId, selectedFnId: null });
      setNewProjectOpen(false);
      setNewProjectDraft(null);
      setSelectedId(null);
      setTrail([]);
      setSidebarOpen(true);
      setSchemaEditor(null); setSchemaSelectedId(null); setSchemaSelectedIds([]);
      setDraftEditor(null); setDraftSelectedIds([]);
      push('Project folder ready. Files appear in the explorer.', 'info');
      requestReload();
    },
    [push, requestReload, closeFile]
  );
  const closeDrawer = useCallback(() => {
    if (PANEL_WINDOW === 'inspector') { void closePanelWindow(); return; }
    if (!closeFile()) return;
    setDrawerOpen(false);
    if (schemaEditor) setSchemaRefreshKey((key) => key + 1);
    setSchemaEditor(null);
    setSchemaSelectedId(null);
    setSchemaSelectedIds([]);
    if (draftEditor) setDraftRefreshKey((key) => key + 1);
    setDraftEditor(null);
    setDraftSelectedIds([]);
    // A finished run stays on the canvas; an in-flight one is cancelled and cleared.
    if (runVisual?.phase === 'running' || runVisual?.phase === 'revealing') resetRun();
  }, [closeFile, schemaEditor, draftEditor, runVisual, resetRun]);
  const mention = useCallback((id: string, label: string, detail: string) => {
    if (!closeFile()) return;
    assistantSeq.current += 1;
    setAssistantMention({ seq: assistantSeq.current, id, label, detail });
    if (schemaEditor) setSchemaRefreshKey((key) => key + 1);
    setDrawerOpen(false);
    setSchemaEditor(null);
    if (draftEditor) setDraftRefreshKey((key) => key + 1);
    setDraftEditor(null);
    void ensurePanelReachable('assistant').then((outcome) => {
      if (outcome === 'docked') setAssistantOpen(true);
    });
  }, [schemaEditor, draftEditor, ensurePanelReachable, closeFile]);
  const openAssistantAt = useCallback((seq: number | null) => {
    if (!closeFile()) return;
    if (schemaEditor) setSchemaRefreshKey((key) => key + 1);
    setDrawerOpen(false);
    setSchemaEditor(null);
    if (draftEditor) setDraftRefreshKey((key) => key + 1);
    setDraftEditor(null);
    setAssistantHighlightSeq(seq);
    // Sending from the Goal or Watchers workspace modal must reveal the
    // assistant, not leave it behind the dialog.
    setGoalOpen(false);
    setWatchersOpen(false);
    setWatchersInitialId(null);
    void ensurePanelReachable('assistant').then((outcome) => {
      if (outcome === 'docked') setAssistantOpen(true);
    });
  }, [schemaEditor, draftEditor, ensurePanelReachable, closeFile]);
  const openAssistant = useCallback(() => openAssistantAt(null), [openAssistantAt]);
  /** Reveal Live Operator when enabled, otherwise the reachable Assistant panel. */
  const revealQuoteTarget = useQuoteRevealTarget({
    liveOperatorEnabled: ui.liveOperatorEnabled, assistantOpen, setAssistantOpen,
    ensureAssistantReachable: () => ensurePanelReachable('assistant'),
    setGoalOpen, setWatchersOpen, setWatchersInitialId,
  });
  /** Watchers workspace hand-off: close the dialog, then reveal the assistant. */
  const openAssistantFromWatchers = useCallback(() => {
    setWatchersOpen(false);
    setWatchersInitialId(null);
    openAssistant();
  }, [openAssistant]);
  const toggleAssistant = useCallback(() => {
    if (getUiState().panels.assistant.mode === 'window') {
      void ensurePanelReachable('assistant').then((outcome) => {
        if (outcome === 'docked') setAssistantOpen(true);
      });
      return;
    }
    if (!assistantOpen && !closeFile()) return;
    setAssistantOpen((current) => {
      if (!current) {
        if (schemaEditor) setSchemaRefreshKey((key) => key + 1);
        setDrawerOpen(false);
        setSchemaEditor(null);
        if (draftEditor) setDraftRefreshKey((key) => key + 1);
        setDraftEditor(null);
      }
      return !current;
    });
  }, [schemaEditor, draftEditor, ensurePanelReachable, assistantOpen, closeFile]);
  /** The status-bar pill owns the persisted on/off switch for the HUD. */
  const toggleLiveOperator = useCallback(() => {
    setUiState({ liveOperatorEnabled: !getUiState().liveOperatorEnabled });
  }, []);
  /** Both assistant surfaces share the one persisted auto-speak preference. */
  const setAutoSpeakPreference = useCallback((value: boolean) => {
    setUiState({ liveOperatorSpeakReplies: value });
  }, []);
  const assistantActions = useMemo(
    () => ({ mention, openAssistant }),
    [mention, openAssistant]
  );
  const aiSettingsSaved = useCallback(() => { broadcastAiSettingsChanged(); setAiRevision((revision) => revision + 1); }, []);
  const requestRemoveScope = useCallback((target: ScopeDescriptor) => {
    if (target.removable) setRemoveTarget(target);
  }, []);
  const cancelRemoveScope = useCallback(() => {
    if (!removingScopeId) setRemoveTarget(null);
  }, [removingScopeId]);
  const confirmRemoveScope = useCallback(async () => {
    const target = removeTarget;
    if (!target || removingScopeId || !closeFile()) return;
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
  }, [push, removeTarget, removingScopeId, requestReload, closeFile]);
  const scopes = boot.status === 'ready' ? boot.list.scopes : [];
  const scope = scopes.find((entry) => entry.id === scopeId) || null;
  const graph =
    graphLoad.status === 'ready' && graphLoad.scopeId === scopeId ? graphLoad.graph : null;
  const graphError =
    graphLoad.status === 'error' && graphLoad.scopeId === scopeId ? graphLoad : null;
  const compatibility = boot.status === 'ready' ? boot.compatibility : false;
  const sourceControl = useSourceControlHost(scope);
  useShortcutEvents({ panelWindow: PANEL_WINDOW, apiScope: scope ? { id: scope.id, label: scope.label } : null, onToggleLiveOperator: toggleLiveOperator });
  const { reviewChange, clearChanges } = useCanvasChangeSync(scope, setRecentChanges, push);
  const openWorkspaceTab = (tab: WorkspaceTab) => {
    if (!scope || scope.compatibility) return;
    setGoalInitialTab(tab);
    setGoalOpen(true);
  };
  const toggleTerminal = useCallback(() => {
    if (getUiState().panels.terminal.mode === 'window') {
      void ensurePanelReachable('terminal').then((outcome) => {
        if (outcome === 'docked') setUiState({ terminalOpen: true });
      });
      return;
    }
    setUiState({ terminalOpen: !getUiState().terminalOpen });
  }, [ensurePanelReachable]);
  const requestRenameActiveFile = useCallback(() => {
    if (!openFile) {
      push('Open a file first.', 'info');
      return;
    }
    window.dispatchEvent(new CustomEvent('fnscope:explorer-rename-open'));
  }, [openFile, push]);
  const requestDeleteActiveFile = useCallback(() => {
    if (!openFile) {
      push('Open a file first.', 'info');
      return;
    }
    window.dispatchEvent(new CustomEvent('fnscope:explorer-delete-open'));
  }, [openFile, push]);
  useNativeShell({
    enabled: !PANEL_WINDOW && isDesktopShell(),
    title: workspaceWindowTitle(scope),
    onOpenPath: openPathFromOs,
    actions: {
      newProject: openNewProject,
      openFolder,
      openFile: () => void pickOpenFile(),
      newFile: () => openExplorerCreate('file'),
      newFolder: () => openExplorerCreate('folder'),
      searchProject: focusSearch,
      renameActiveFile: requestRenameActiveFile,
      deleteActiveFile: requestDeleteActiveFile,
      onChangeView: setView,
      toggleExplorer: () => setSidebarOpen((open) => !open),
      toggleTerminal,
      toggleAssistant,
    },
  });

  // Goals live inside projects: dropping the last project closes the goal dialog.
  useEffect(() => {
    if (!scope && goalOpen) setGoalOpen(false);
  }, [scope, goalOpen]);

  // In-view annotation popovers open the workspace overview when asked.
  useEffect(() => {
    const openOverview = () => {
      if (!scope || scope.compatibility) return;
      setGoalInitialTab('annotations');
      setGoalOpen(true);
    };
    const openTypes = () => {
      if (!scope || scope.compatibility) return;
      setGoalInitialTab('types');
      setGoalOpen(true);
    };
    window.addEventListener('fnscope:open-annotations', openOverview);
    window.addEventListener('fnscope:open-types', openTypes);
    return () => {
      window.removeEventListener('fnscope:open-annotations', openOverview);
      window.removeEventListener('fnscope:open-types', openTypes);
    };
  }, [scope]);

  /** A server-owned write in #sN changed files; reload the graph and keyed views. */
  useEffect(() => {
    const handler = (event: Event) => {
      if (!scope) return;
      const detail = (event as CustomEvent<{ paths?: unknown }>).detail;
      const paths = Array.isArray(detail?.paths)
        ? detail.paths.filter((value): value is string => typeof value === 'string')
        : [];
      setDraftRefreshKey((key) => key + 1);
      setSchemaRefreshKey((key) => key + 1);
      notifyWorkspacePaths(paths);
      void refreshGraph(scope);
    };
    window.addEventListener('fnscope:workspace-changed', handler);
    return () => window.removeEventListener('fnscope:workspace-changed', handler);
  }, [scope, refreshGraph, notifyWorkspacePaths]);

  /** Hydrate the unreviewed change badges from the durable ledger on scope load. */
  useEffect(() => {
    setRecentChanges(new Map());
    if (!scope || scope.compatibility) return;
    const controller = new AbortController();
    fetchProjectChanges(scope, true, controller.signal)
      .then((response) => {
        if (controller.signal.aborted) return;
        const marks = marksFromChanges(response);
        // Merge, don't replace: an SSE mark that arrived mid-fetch keeps its pulse.
        setRecentChanges((current) => mergeChangeMarks(current, marks, false));
      })
      .catch(() => {
        // An older server without the changes route leaves the map empty.
      });
    return () => controller.abort();
  }, [scope]);

  /**
   * Live sync: every `GraphChanged` frame merges its ids into the change map,
   * reloads the manifest, refills line counts from the ledger and fades the
   * pulse after 3 s. The existing workspace-changed flow stays untouched.
   */
  useEffect(() => {
    if (PANEL_WINDOW || !scope || scope.compatibility || typeof EventSource === 'undefined') return;
    const source = new EventSource(scopeEventsUrl(scope));
    let disposed = false;

    /** Rows carry the lines, diff and changed step ids the event lacks. */
    const refillFromLedger = () => {
      fetchProjectChanges(scope, true)
        .then((response) => {
          if (disposed) return;
          const rows = marksFromChanges(response);
          if (rows.size) setRecentChanges((current) => mergeChangeMarks(current, rows, false));
        })
        .catch(() => {
          // The event marks already render; a missing ledger keeps them.
        });
    };

    const onGraph = (data: string) => {
      const changed = parseGraphChanged(data);
      if (!changed) return;
      notifyWorkspacePaths(changed.changedPaths);
      const marks = changeMarksFromEvent(changed);
      setRecentChanges((current) => mergeChangeMarks(current, marks, true));
      void refreshGraph(scope);
      refillFromLedger();
      window.dispatchEvent(new CustomEvent('fnscope:source-control-changed'));
      if (pulseTimer.current) clearTimeout(pulseTimer.current);
      pulseTimer.current = setTimeout(() => {
        pulseTimer.current = null;
        setRecentChanges(clearJustUpdated);
      }, CHANGE_PULSE_MS);

      // One jump toast per event, only for a live function that is not selected.
      const selected = selectedIdRef.current;
      const index = graphIndexRef.current;
      for (const [id, mark] of marks) {
        if (id === selected || mark.kind === 'removed' || !index?.has(id)) continue;
        const name = index.get(id)?.name ?? id;
        push(`${name} updated · ${changeSourceLabel(mark.source)}`, 'info', {
          label: 'Jump',
          onClick: () => selectFunctionRef.current(id),
        });
        break;
      }
    };

    source.addEventListener('graph', (event) => {
      onGraph((event as MessageEvent<string>).data);
    });
    return () => {
      disposed = true;
      source.close();
      if (pulseTimer.current) {
        clearTimeout(pulseTimer.current);
        pulseTimer.current = null;
      }
    };
  }, [scope, refreshGraph, push, notifyWorkspacePaths]);

  /** A shell block asks the terminal dock to focus its session id. */
  useEffect(() => {
    const handler = (event: Event) => {
      const sessionId = (event as CustomEvent<{ sessionId?: string }>).detail?.sessionId;
      if (!sessionId) return;
      setUiState({
        terminalOpen: true,
        terminalTab: 'pty',
        terminalSessionId: sessionId,
      });
    };
    window.addEventListener('fnscope:open-terminal', handler);
    return () => window.removeEventListener('fnscope:open-terminal', handler);
  }, []);

  // Schema list is a separate poll so a graph refresh never resets zoom or selection.
  useEffect(() => {
    // The legacy compatibility lane has no scoped schema routes; a store-backed
    // `default` scope does and must keep polling.
    if (!scope || scope.compatibility) {
      setSchemas([]);
      setSchemaLinks([]);
      setSchemasLoaded(false);
      setSchemaSelectedId(null);
      setSchemaSelectedIds([]);
      setSchemaEditor(null);
      schemaScopeRef.current = null;
      return;
    }
    if (schemaScopeRef.current !== scope.id) {
      schemaScopeRef.current = scope.id;
      setSchemas([]);
      setSchemaLinks([]);
      setSchemasLoaded(false);
      setSchemaSelectedId(null);
      setSchemaSelectedIds([]);
    }
    let cancelled = false;
    let timer: number | undefined;
    let inFlight: AbortController | null = null;

    const load = () => {
      // A draft must never be replaced by a background write.
      if (inFlight || document.visibilityState === 'hidden' || schemaEditorRef.current) return;
      const controller = new AbortController();
      inFlight = controller;
      // Links poll with the schemas: an editor pauses both, a scope change clears both.
      Promise.allSettled([
        fetchSchemas(scope, controller.signal),
        fetchSchemaLinks(scope, controller.signal),
      ])
        .then(([schemaResult, linkResult]) => {
          if (cancelled) return;
          if (schemaResult.status === 'fulfilled') {
            const list = schemaResult.value;
            setSchemas((current) => (schemaListsEqual(current, list) ? current : list));
            setSchemasLoaded(true);
            setSchemaSelectedId((current) =>
              current && list.some((schema) => schema.id === current) ? current : null
            );
            setSchemaSelectedIds((current) =>
              current.filter((id) => list.some((schema) => schema.id === id))
            );
            setSchemaEditor((current) =>
              current?.mode === 'edit' &&
              current.schemaId &&
              !list.some((schema) => schema.id === current.schemaId)
                ? null
                : current
            );
          } else if (!schemasLoadedRef.current) {
            // Keep the last good list; only the first failure ends the loading state.
            setSchemas([]);
            setSchemasLoaded(true);
          }
          if (linkResult.status === 'fulfilled') {
            const links = linkResult.value;
            setSchemaLinks((current) =>
              current.length === links.length &&
              current.every(
                (link, index) =>
                  link.fnId === links[index].fnId &&
                  link.schemaId === links[index].schemaId &&
                  link.kind === links[index].kind
              )
                ? current
                : links
            );
          }
          // A failed links fetch keeps the last good list, same as the schema list.
        })
        .finally(() => {
          if (inFlight === controller) inFlight = null;
        });
    };

    const start = () => {
      if (timer !== undefined || document.visibilityState === 'hidden') return;
      timer = window.setInterval(load, LIVE_SCOPE_INTERVAL_MS);
    };
    const stop = () => {
      window.clearInterval(timer);
      timer = undefined;
      inFlight?.abort();
      inFlight = null;
    };
    const onVisibilityChange = () => {
      if (document.visibilityState === 'hidden') {
        stop();
        return;
      }
      start();
      load();
    };

    load();
    start();
    document.addEventListener('visibilitychange', onVisibilityChange);
    return () => {
      cancelled = true;
      document.removeEventListener('visibilitychange', onVisibilityChange);
      stop();
    };
  }, [scope, schemaRefreshKey]);

  // Draft list polls on the same 3 s cadence; an open editor pauses the refresh.
  useEffect(() => {
    if (!scope || scope.compatibility) {
      setDrafts([]);
      setDraftsLoaded(true);
      setDraftSelectedIds([]);
      setDraftEditor(null);
      draftScopeRef.current = null;
      return;
    }
    if (draftScopeRef.current !== scope.id) {
      draftScopeRef.current = scope.id;
      setDrafts([]);
      setDraftsLoaded(false);
      setDraftSelectedIds([]);
      setDraftEditor(null);
    }
    let cancelled = false;
    let timer: number | undefined;
    let inFlight: AbortController | null = null;

    const load = () => {
      // The editor holds a private copy; a background write must not replace it.
      if (inFlight || document.visibilityState === 'hidden' || draftEditorRef.current) return;
      const controller = new AbortController();
      inFlight = controller;
      fetchDrafts(scope, controller.signal)
        .then((list) => {
          if (cancelled) return;
          setDrafts((current) => (draftsEqual(current, list) ? current : list));
          setDraftsLoaded(true);
          setDraftSelectedIds((current) =>
            current.filter((id) => list.some((draft) => draft.id === id))
          );
          setDraftEditor((current) =>
            current?.mode === 'edit' &&
            current.fnId &&
            !list.some((draft) => draft.id === current.fnId)
              ? null
              : current
          );
        })
        .catch(() => {
          if (cancelled) return;
          // Keep the last good list; only the first failure ends the loading state.
          if (!draftsLoadedRef.current) {
            setDrafts([]);
            setDraftsLoaded(true);
          }
        })
        .finally(() => {
          if (inFlight === controller) inFlight = null;
        });
    };

    const start = () => {
      if (timer !== undefined || document.visibilityState === 'hidden') return;
      timer = window.setInterval(load, LIVE_SCOPE_INTERVAL_MS);
    };
    const stop = () => {
      window.clearInterval(timer);
      timer = undefined;
      inFlight?.abort();
      inFlight = null;
    };
    const onVisibilityChange = () => {
      if (document.visibilityState === 'hidden') {
        stop();
        return;
      }
      start();
      load();
    };

    load();
    start();
    document.addEventListener('visibilitychange', onVisibilityChange);
    return () => {
      cancelled = true;
      document.removeEventListener('visibilitychange', onVisibilityChange);
      stop();
    };
  }, [scope, draftRefreshKey]);

  useEffect(() => {
    if (!scope || !graph) return;
    if (schemaNodePinned.current === scope.id) return;
    if (graph.functions.length === 0 && (schemas.length > 0 || drafts.length > 0)) {
      schemaNodePinned.current = scope.id;
      if (view !== 'node') setView('node');
    }
  }, [graph, schemas.length, drafts.length, scope, view]);

  // Wait for the graph so the boot's temporary null does not erase the saved function.
  useEffect(() => {
    if (hydrated && graph && selectedId) setUiState({ selectedFnId: selectedId });
  }, [selectedId, hydrated, graph]);

  const graphIndex = useMemo(() => (graph ? indexFunctions(graph) : null), [graph]);
  graphIndexRef.current = graphIndex;
  const selectedFn = selectedId && graphIndex ? (graphIndex.get(selectedId) ?? null) : null;
  const selectedChange = selectedFn ? recentChanges.get(selectedFn.id) : undefined;
  /** Steps the ledger says were inserted, so the story view can accent them. */
  const changedStepIds = useMemo(
    () => new Set(selectedChange?.changedStepIds ?? []),
    [selectedChange]
  );
  /** The active boundary is explicit; a stale target falls back to project. */
  const scopeBoundary = useMemo<ScopeBoundaryView | null>(() => {
    if (!graph) return null;
    try {
      return resolveScopeBoundary(graph, scopeLevel, scopeTarget);
    } catch {
      return resolveScopeBoundary(graph, 'project', '');
    }
  }, [graph, scopeLevel, scopeTarget]);
  const scopeTrail = useMemo(
    () => (scopeBoundary ? boundaryTrail(scopeBoundary) : []),
    [scopeBoundary]
  );
  const editorSchema = schemaEditor?.schemaId
    ? schemas.find((schema) => schema.id === schemaEditor.schemaId) ?? null
    : null;
  const editorDraft = draftEditor?.fnId
    ? drafts.find((draft) => draft.id === draftEditor.fnId) ?? null
    : null;

  // Worst severity per card; one badge per card, never one per finding.
  const blueprintSeverities = useMemo(
    () => mergeSeverities(blueprintFindings, schemas, drafts),
    [blueprintFindings, schemas, drafts]
  );
  const schemaSeverities = useMemo(() => {
    const map: Record<string, BlueprintSeverity> = {};
    for (const schema of schemas) {
      const severity = blueprintSeverities[schema.id];
      if (severity) map[schema.id] = severity;
    }
    return map;
  }, [blueprintSeverities, schemas]);
  const draftSeverities = useMemo(() => {
    const map: Record<string, BlueprintSeverity> = {};
    for (const draft of drafts) {
      const severity = blueprintSeverities[draft.id];
      if (severity) map[draft.id] = severity;
    }
    return map;
  }, [blueprintSeverities, drafts]);

  useEffect(() => {
    // An inspector with no record left must not fall through to the invoke empty state.
    if (!schemaEditor && !draftEditor && !openFile && drawerOpen && !selectedFn) setDrawerOpen(false);
  }, [schemaEditor, draftEditor, openFile, drawerOpen, selectedFn]);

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
      setScopeLevel('project');
      setScopeTarget('');
      return;
    }
    const current = selectedIdRef.current;
    const currentFn =
      current && graph.functions.some((entry) => entry.id === current) ? current : null;
    const preferred = getUiState().selectedFnId;
    const preferredFn =
      preferred && graph.functions.some((entry) => entry.id === preferred) ? preferred : null;
    const id =
      currentFn ??
      preferredFn ??
      resolveDefaultFunctionId(graph, scope?.defaultFunctionId ?? null);
    const fn = id ? (graph.functions.find((entry) => entry.id === id) ?? null) : null;
    setSelectedId(id);
    setTrail(fn ? startTrail(crumbFor(fn)) : []);
    setScopeLevel(fn ? 'function' : 'project');
    setScopeTarget(fn ? fn.id : '');
  }, [graph, scope?.defaultFunctionId]);

  let status: ShellStatus = 'loading';
  if (boot.status === 'error') status = 'error';
  else if (boot.status === 'ready' && graphError) status = 'error';
  else if (graph) {
    if (graph.functions.length > 0) status = 'ready';
    else if (!schemasLoaded) status = 'loading';
    else status = schemas.length > 0 || drafts.length > 0 || workspaceFiles.length > 0 || workspaceDirectories.length > 0 ? 'ready' : 'empty';
  } else if (boot.status === 'ready' && !scope) status = 'ready';

  const error: ExplorerError | null =
    boot.status === 'error'
      ? { message: boot.message, detail: boot.detail }
      : graphError
        ? { message: graphError.message, detail: graphError.detail }
        : null;

  const effectiveInvokeMode: 'simulate' | 'live' =
    invokeOverride ??
    (scope?.invokeMode === 'simulate' ? 'simulate' : 'live');
  const screenSnapshot = useMemo(
    () =>
      buildScreenSnapshot({
        view,
        theme: ui.theme,
        terminalOpen: ui.terminalOpen,
        terminalTab: ui.terminalTab,
        terminalSessionId: ui.terminalSessionId,
        fn: selectedFn
          ? { id: selectedFn.id, name: selectedFn.name, filePath: selectedFn.filePath }
          : null,
        schemaIds: schemaSelectedIds,
        draftIds: draftSelectedIds,
        edgeIds: appHighlight?.edgeIds ?? [],
        assistantOpen,
        drawerOpen,
        inspectorOpen: Boolean(schemaEditor || draftEditor),
        hasBlueprint: schemas.length > 0 || drafts.length > 0,
        invokeMode: effectiveInvokeMode,
        panelModes: {
          assistant: panels.assistant.mode,
          terminal: panels.terminal.mode,
          inspector: panels.inspector.mode,
        },
        boundary: scopeBoundary,
        highlight: appHighlight,
        error: error?.message ?? null,
      }),
    [
      view,
      ui.theme,
      ui.terminalOpen,
      ui.terminalTab,
      ui.terminalSessionId,
      selectedFn,
      schemaSelectedIds,
      draftSelectedIds,
      appHighlight,
      assistantOpen,
      drawerOpen,
      schemaEditor,
      draftEditor,
      effectiveInvokeMode,
      schemas,
      drafts,
      panels,
      scopeBoundary,
      error?.message,
    ]
  );

  const screenSnapshotRef = useRef(screenSnapshot);
  screenSnapshotRef.current = screenSnapshot;

  // The primary target is derivable state: a function wins, then a schema, then a draft.
  const primaryDraftId = draftSelectedIds[0] ?? null;
  const selection: CanvasSelection = selectedFn
    ? { kind: 'fn', id: selectedFn.id }
    : schemaSelectedId
      ? { kind: 'schema', id: schemaSelectedId }
      : primaryDraftId
        ? { kind: 'draft', id: primaryDraftId }
        : null;

  /** Drop every block selection; used when a function becomes the primary target. */
  const clearBlockSelection = useCallback(() => {
    setSchemaSelectedId(null);
    setSchemaSelectedIds([]);
    setDraftSelectedIds([]);
  }, []);

  const clearSelection = useCallback(() => {
    setSelectedId(null);
    setTrail([]);
    setScopeLevel('project');
    setScopeTarget('');
    clearBlockSelection();
  }, [clearBlockSelection]);

  const selectFunction = useCallback(
    (id: string) => {
      const fn = graphIndex?.get(id);
      if (!fn) return;
      setSelectedId(id);
      setTrail(startTrail(crumbFor(fn)));
      setScopeLevel('function');
      setScopeTarget(id);
      clearBlockSelection();
    },
    [graphIndex, clearBlockSelection]
  );
  selectFunctionRef.current = selectFunction;

  /** Double-click opens the function's file at its exact highlighted line span. */
  const openFunctionInEditor = useCallback(
    (id: string) => {
      const fn = graphIndex?.get(id);
      if (!fn) return;
      selectFunction(id);
      openFileAt(fn.filePath, revealForFunction(fn));
    },
    [graphIndex, selectFunction, openFileAt]
  );

  /**
   * Move to an explicit five-level boundary. The resolver canonicalizes names,
   * ids and paths, then the canvas shows internal symbols with boundary pins.
   */
  const applyScopeFocus = useCallback(
    (level: ScopeLevel, target: string) => {
      if (!graph) return false;
      let next: ScopeBoundaryView;
      try {
        next = resolveScopeBoundary(graph, level, target);
      } catch {
        return false;
      }
      setScopeLevel(next.level);
      setScopeTarget(next.level === 'project' ? '' : next.id);
      if (next.level === 'project') {
        setSelectedId(null);
        setTrail([]);
        clearBlockSelection();
        setView('map');
        return true;
      }
      if (next.level === 'function') {
        const fn = graphIndex?.get(next.id);
        if (fn) {
          setSelectedId(fn.id);
          setTrail(startTrail(crumbFor(fn)));
          clearBlockSelection();
        }
        setView('node');
        return true;
      }
      if (selectedId && !next.functions.includes(selectedId)) {
        setSelectedId(null);
        setTrail([]);
      }
      setView('node');
      return true;
    },
    [graph, graphIndex, selectedId, clearBlockSelection]
  );

  const zoomScope = useCallback(
    (direction: 'in' | 'out') => {
      if (!graph || !scopeBoundary) return;
      const next =
        direction === 'out'
          ? zoomOutBoundary(graph, scopeBoundary)
          : zoomInBoundary(graph, scopeBoundary, selectedId);
      setScopeLevel(next.level);
      setScopeTarget(next.level === 'project' ? '' : next.id);
      if (next.level === 'project') {
        setSelectedId(null);
        setTrail([]);
        clearBlockSelection();
        setView('map');
      } else {
        setView('node');
      }
    },
    [graph, scopeBoundary, selectedId, clearBlockSelection]
  );
  const followCaller = useCallback(
    (id: string) => {
      const fn = graphIndex?.get(id);
      if (!fn) return;
      setSelectedId(id);
      setTrail((prev) => prependCrumb(prev, crumbFor(fn)));
      setScopeLevel('function');
      setScopeTarget(id);
      clearBlockSelection();
    },
    [graphIndex, clearBlockSelection]
  );

  const followCallee = useCallback(
    (id: string) => {
      const fn = graphIndex?.get(id);
      if (!fn) return;
      setSelectedId(id);
      setTrail((prev) => appendCrumb(prev, crumbFor(fn)));
      setScopeLevel('function');
      setScopeTarget(id);
      clearBlockSelection();
    },
    [graphIndex, clearBlockSelection]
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
      const current = currentCrumb(trimmed);
      setSelectedId(current?.id ?? null);
      setScopeLevel(current ? 'function' : 'project');
      setScopeTarget(current?.id ?? '');
      clearBlockSelection();
    },
    [trail, clearBlockSelection]
  );

  const goBack = useCallback(() => {
    if (trail.length <= 1) return;
    const next = backTrail(trail);
    setTrail(next);
    const current = currentCrumb(next);
    setSelectedId(current?.id ?? null);
    setScopeLevel(current ? 'function' : 'project');
    setScopeTarget(current?.id ?? '');
    clearBlockSelection();
  }, [trail, clearBlockSelection]);

  const openInvoke = useCallback(() => {
    if (!selectedFn) {
      push('Select a function in the explorer, then open the invoke sandbox.', 'info');
      return;
    }
    if (!closeFile()) return;
    if (schemaEditor) setSchemaRefreshKey((key) => key + 1);
    setAssistantOpen(false);
    setSchemaEditor(null);
    if (draftEditor) setDraftRefreshKey((key) => key + 1);
    setDraftEditor(null);
    setDrawerOpen(true);
  }, [selectedFn, schemaEditor, draftEditor, push, closeFile]);

  const openSchemaEditor = useCallback((schemaId: string) => {
    if (!closeFile()) return;
    setSelectedId(null);
    setTrail([]);
    setSchemaSelectedId(schemaId);
    setSchemaSelectedIds([schemaId]);
    setSchemaEditor({ mode: 'edit', schemaId });
    if (draftEditor) setDraftRefreshKey((key) => key + 1);
    setDraftEditor(null);
    setDraftSelectedIds([]);
    setAssistantOpen(false);
    setDrawerOpen(true);
    setDrawerExpanded(true);
  }, [draftEditor, closeFile]);

  const focusSchema = useCallback((schemaId: string) => {
    setSelectedId(null);
    setTrail([]);
    setSchemaSelectedId(schemaId);
    setSchemaSelectedIds([schemaId]);
    setDraftSelectedIds([]);
    if (draftEditor) {
      setDraftEditor(null);
      setDrawerOpen(false);
      setDraftRefreshKey((key) => key + 1);
    }
    if (schemaEditor) {
      setSchemaEditor(null);
      setDrawerOpen(false);
      setSchemaRefreshKey((key) => key + 1);
    }
  }, [schemaEditor, draftEditor]);

  const selectSchema = useCallback(
    (schemaId: string, additive: boolean) => {
      setSelectedId(null);
      setTrail([]);
      if (!additive) {
        setSchemaSelectedId(schemaId);
        setSchemaSelectedIds([schemaId]);
        setDraftSelectedIds([]);
        return;
      }
      const next = schemaSelectedIds.includes(schemaId)
        ? schemaSelectedIds.filter((id) => id !== schemaId)
        : [...schemaSelectedIds, schemaId];
      setSchemaSelectedIds(next);
      setSchemaSelectedId((current) =>
        current && next.includes(current) ? current : next[0] ?? null
      );
    },
    [schemaSelectedIds]
  );

  const moveSchemas = useCallback(
    (positions: Record<string, { x: number; y: number }>) => {
      if (!scope) return;
      const scoped = ui.schemaPositions[scope.id] ?? {};
      setUiState({
        schemaPositions: {
          ...ui.schemaPositions,
          [scope.id]: { ...scoped, ...positions },
        },
      });
    },
    [scope, ui.schemaPositions]
  );

  const resizeSchemas = useCallback(
    (schemaId: string, size: { width: number; height: number }) => {
      if (!scope) return;
      const scoped = ui.schemaSizes[scope.id] ?? {};
      setUiState({
        schemaSizes: {
          ...ui.schemaSizes,
          [scope.id]: { ...scoped, [schemaId]: size },
        },
      });
    },
    [scope, ui.schemaSizes]
  );

  const addSchema = useCallback(() => {
    if (!scope || scope.compatibility) return;
    if (!closeFile()) return;
    setSelectedId(null);
    setTrail([]);
    setSchemaSelectedId(null);
    setSchemaSelectedIds([]);
    setSchemaEditor({ mode: 'create', schemaId: null });
    if (draftEditor) setDraftRefreshKey((key) => key + 1);
    setDraftEditor(null);
    setDraftSelectedIds([]);
    setAssistantOpen(false);
    setDrawerOpen(true);
    setDrawerExpanded(true);
  }, [scope, draftEditor, closeFile]);

  const closeSchemaEditor = useCallback(() => {
    setSchemaEditor(null);
    setSchemaSelectedId(null);
    setSchemaSelectedIds([]);
    setDrawerOpen(false);
    setSchemaRefreshKey((key) => key + 1);
  }, []);

  const persistSchema = useCallback(
    async (previous: SchemaRecord, next: SchemaRecord) => {
      if (!scope) return;
      // Optimistic: the canvas shows the change now; a rejection restores this snapshot.
      setSchemas((current) =>
        current.map((entry) => (entry.id === next.id ? next : entry))
      );
      try {
        const saved = await updateSchema(scope, next.id, buildSchemaPayload(next));
        setSchemas((current) =>
          current.map((entry) => (entry.id === saved.id ? saved : entry))
        );
      } catch (error) {
        setSchemas((current) =>
          current.map((entry) => (entry.id === previous.id ? previous : entry))
        );
        push(errorMessage(error), 'error');
      }
    },
    [scope, push]
  );

  const changeRelations = useCallback(
    (sourceId: string, update: (relations: SchemaRelation[]) => SchemaRelation[]) => {
      const source = schemas.find((schema) => schema.id === sourceId);
      if (!source) return;
      void persistSchema(source, {
        ...source,
        relations: update(source.relations),
      });
    },
    [schemas, persistSchema]
  );

  const rerouteRelation = useCallback(
    (sourceId: string, relation: SchemaRelation, targetId: string) => {
      changeRelations(sourceId, (relations) =>
        relations.map((entry) =>
          entry.id === relation.id ? { ...entry, targetSchemaId: targetId } : entry
        )
      );
    },
    [changeRelations]
  );

  const addRelation = useCallback(
    (sourceId: string, targetId: string, kind: string, label?: string) => {
      changeRelations(sourceId, (relations) => [
        ...relations,
        {
          id: '',
          kind,
          targetSchemaId: targetId,
          ...(label ? { label } : {}),
        },
      ]);
    },
    [changeRelations]
  );

  const updateRelation = useCallback(
    (sourceId: string, relation: SchemaRelation) => {
      changeRelations(sourceId, (relations) =>
        relations.map((entry) => (entry.id === relation.id ? relation : entry))
      );
    },
    [changeRelations]
  );

  const removeRelation = useCallback(
    (sourceId: string, relationId: string) => {
      changeRelations(sourceId, (relations) =>
        relations.filter((entry) => entry.id !== relationId)
      );
    },
    [changeRelations]
  );

  const handleSchemaSaved = useCallback((saved: SchemaRecord) => {
    setSchemas((current) => {
      const exists = current.some((entry) => entry.id === saved.id);
      return exists
        ? current.map((entry) => (entry.id === saved.id ? saved : entry))
        : [...current, saved];
    });
    setSelectedId(null);
    setTrail([]);
    setSchemaSelectedId(saved.id);
    setSchemaSelectedIds([saved.id]);
    setDraftSelectedIds([]);
    setSchemaEditor(null);
    setDrawerOpen(false);
    setSchemaRefreshKey((key) => key + 1);
  }, []);

  const handleSchemaDeleted = useCallback((schemaId: string) => {
    setSchemas((current) => current.filter((entry) => entry.id !== schemaId));
    setSchemaSelectedId(null);
    setSchemaSelectedIds([]);
    setSchemaEditor(null);
    setDrawerOpen(false);
    if (scope) {
      const scoped = { ...(ui.schemaPositions[scope.id] ?? {}) };
      delete scoped[schemaId];
      const sizes = { ...(ui.schemaSizes[scope.id] ?? {}) };
      delete sizes[schemaId];
      setUiState({
        schemaPositions: { ...ui.schemaPositions, [scope.id]: scoped },
        schemaSizes: { ...ui.schemaSizes, [scope.id]: sizes },
      });
    }
    setSchemaRefreshKey((key) => key + 1);
  }, [scope, ui.schemaPositions, ui.schemaSizes]);

  const focusDraft = useCallback(
    (draftId: string) => {
      setSelectedId(null);
      setTrail([]);
      setDraftSelectedIds([draftId]);
      setSchemaSelectedId(null);
      setSchemaSelectedIds([]);
      if (draftEditor) {
        setDraftEditor(null);
        setDrawerOpen(false);
        setDraftRefreshKey((key) => key + 1);
      }
    },
    [draftEditor]
  );

  const selectDraft = useCallback((draftId: string, additive: boolean) => {
    setSelectedId(null);
    setTrail([]);
    if (!additive) {
      setSchemaSelectedId(null);
      setSchemaSelectedIds([]);
      setDraftSelectedIds([draftId]);
      return;
    }
    setDraftSelectedIds((current) =>
      current.includes(draftId)
        ? current.filter((id) => id !== draftId)
        : [...current, draftId]
    );
  }, []);

  const openDraftEditor = useCallback(
    (draftId: string) => {
      if (!closeFile()) return;
      setSelectedId(null);
      setTrail([]);
      setDraftSelectedIds([draftId]);
      setDraftEditor({ mode: 'edit', fnId: draftId });
      if (schemaEditor) setSchemaRefreshKey((key) => key + 1);
      setSchemaEditor(null);
      setSchemaSelectedId(null);
      setSchemaSelectedIds([]);
      setAssistantOpen(false);
      setDrawerOpen(true);
      setDrawerExpanded(true);
    },
    [schemaEditor, closeFile]
  );

  const focusContextRef = useCallback(
    (ref: ContextRef) => {
      switch (ref.kind) {
        case 'schema':
          selectSchema(ref.id, false);
          break;
        case 'draft':
          selectDraft(ref.id, false);
          break;
        case 'function':
          selectFunction(ref.id);
          break;
        case 'view': {
          const next = normalizeViewId(ref.id);
          if (next) setView(next);
          break;
        }
        case 'project':
          clearSelection();
          break;
        case 'type':
          setGoalInitialTab('types');
          if (scope && !scope.compatibility) setGoalOpen(true);
          break;
        case 'annotation':
          setGoalInitialTab('annotations');
          if (scope && !scope.compatibility) setGoalOpen(true);
          break;
        case 'goal':
        case 'skill':
          setGoalInitialTab('plan');
          if (scope && !scope.compatibility) setGoalOpen(true);
          break;
        default:
          break;
      }
    },
    [selectSchema, selectDraft, selectFunction, clearSelection, scope]
  );

  const moveDrafts = useCallback(
    (positions: Record<string, { x: number; y: number }>) => {
      if (!scope) return;
      const scoped = ui.draftPositions[scope.id] ?? {};
      setUiState({
        draftPositions: {
          ...ui.draftPositions,
          [scope.id]: { ...scoped, ...positions },
        },
      });
    },
    [scope, ui.draftPositions]
  );

  const resizeDrafts = useCallback(
    (draftId: string, size: { width: number; height: number }) => {
      if (!scope) return;
      const scoped = ui.draftSizes[scope.id] ?? {};
      setUiState({
        draftSizes: {
          ...ui.draftSizes,
          [scope.id]: { ...scoped, [draftId]: size },
        },
      });
    },
    [scope, ui.draftSizes]
  );

  const addDraft = useCallback(() => {
    if (!scope || scope.compatibility) return;
    if (!closeFile()) return;
    setSelectedId(null);
    setTrail([]);
    setDraftSelectedIds([]);
    setDraftEditor({ mode: 'create', fnId: null });
    if (schemaEditor) setSchemaRefreshKey((key) => key + 1);
    setSchemaEditor(null);
    setSchemaSelectedId(null);
    setSchemaSelectedIds([]);
    setAssistantOpen(false);
    setDrawerOpen(true);
    setDrawerExpanded(true);
  }, [scope, schemaEditor, closeFile]);

  const closeDraftEditor = useCallback(() => {
    setDraftEditor(null);
    setDraftSelectedIds([]);
    setDrawerOpen(false);
    setDraftRefreshKey((key) => key + 1);
  }, []);

  const persistDraft = useCallback(
    async (previous: DraftFnRecord, next: DraftFnRecord) => {
      if (!scope) return;
      // Optimistic: the wire appears now; a rejection restores this snapshot.
      setDrafts((current) =>
        current.map((entry) => (entry.id === next.id ? next : entry))
      );
      try {
        const saved = await updateDraft(scope, next.id, buildDraftPayload(next));
        setDrafts((current) =>
          current.map((entry) => (entry.id === saved.id ? saved : entry))
        );
      } catch (error) {
        setDrafts((current) =>
          current.map((entry) => (entry.id === previous.id ? previous : entry))
        );
        push(errorMessage(error), 'error');
      }
    },
    [scope, push]
  );

  const changeDraftEdges = useCallback(
    (draftId: string, update: (edges: FnSchemaEdge[]) => FnSchemaEdge[]) => {
      const draft = drafts.find((entry) => entry.id === draftId);
      if (!draft) return;
      void persistDraft(draft, { ...draft, edges: update(draft.edges) });
    },
    [drafts, persistDraft]
  );

  const addDraftEdge = useCallback(
    (
      draftId: string,
      targetId: string,
      kind: string,
      label?: string,
      targetKind: 'schema' | 'draft' = 'schema'
    ) => {
      changeDraftEdges(draftId, (edges) => [
        ...edges,
        newDraftEdge(draftId, targetId, kind, label, targetKind),
      ]);
    },
    [changeDraftEdges]
  );

  const updateDraftEdge = useCallback(
    (draftId: string, edge: FnSchemaEdge) => {
      changeDraftEdges(draftId, (edges) =>
        edges.map((entry) => (entry.id === edge.id ? edge : entry))
      );
    },
    [changeDraftEdges]
  );

  const removeDraftEdge = useCallback(
    (draftId: string, edgeId: string) => {
      changeDraftEdges(draftId, (edges) => edges.filter((entry) => entry.id !== edgeId));
    },
    [changeDraftEdges]
  );

  const handleDraftSaved = useCallback((saved: DraftFnRecord) => {
    setDrafts((current) => {
      const exists = current.some((entry) => entry.id === saved.id);
      return exists
        ? current.map((entry) => (entry.id === saved.id ? saved : entry))
        : [...current, saved];
    });
    setSelectedId(null);
    setTrail([]);
    setDraftSelectedIds([saved.id]);
    setSchemaSelectedId(null);
    setSchemaSelectedIds([]);
    setDraftEditor(null);
    setDrawerOpen(false);
    setDraftRefreshKey((key) => key + 1);
  }, []);

  const handleDraftDeleted = useCallback(
    (fnId: string) => {
      setDrafts((current) => current.filter((entry) => entry.id !== fnId));
      setDraftSelectedIds([]);
      setDraftEditor(null);
      setDrawerOpen(false);
      if (scope) {
        const scoped = { ...(ui.draftPositions[scope.id] ?? {}) };
        delete scoped[fnId];
        const sizes = { ...(ui.draftSizes[scope.id] ?? {}) };
        delete sizes[fnId];
        setUiState({
          draftPositions: { ...ui.draftPositions, [scope.id]: scoped },
          draftSizes: { ...ui.draftSizes, [scope.id]: sizes },
        });
      }
      setDraftRefreshKey((key) => key + 1);
    },
    [scope, ui.draftPositions, ui.draftSizes]
  );

  const warnSchema = useCallback(
    (message: string) => push(message, 'info'),
    [push]
  );

  /** Dry-run first: the dialog shows the plan and nothing touches disk. */
  const openGenerate = useCallback(async () => {
    if (!scope || scope.compatibility) return;
    try {
      const plan = await generateCode(scope, { dryRun: true });
      setGenerateOverwrite(false);
      setGeneratePlan(plan);
    } catch (error) {
      push(errorMessage(error), 'error');
    }
  }, [scope, push]);

  /** Confirm applies the same plan, then refreshes drafts, schemas and the graph. */
  const confirmGenerate = useCallback(async () => {
    if (!scope) return;
    const applied = await generateCode(scope, { dryRun: false, overwrite: generateOverwrite });
    setGeneratedFnIds([...planFnIds(applied)]);
    setGeneratePlan(null);
    setDraftRefreshKey((key) => key + 1);
    setSchemaRefreshKey((key) => key + 1);
    void refreshGraph(scope);
    const written = applied.created + applied.updated;
    push(`Generated ${written} file${written === 1 ? '' : 's'}.`, 'info');
  }, [scope, push, refreshGraph, generateOverwrite]);

  /** Re-plan when the overwrite consent changes so the dialog shows the real actions. */
  const changeGenerateOverwrite = useCallback(
    (next: boolean) => {
      setGenerateOverwrite(next);
      if (!scope) return;
      generateCode(scope, { dryRun: true, overwrite: next })
        .then((plan) => setGeneratePlan(plan))
        .catch((error) => push(errorMessage(error), 'error'));
    },
    [scope, push]
  );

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
      if (!confirmFileDiscard()) return;
      rememberScopeId(nextId);
      setScopeId(nextId);
      setView('story');
      setSearch('');
      setSelectedId(null);
      setTrail([]);
      push(`Switched to ${next.label}`, 'info');
    },
    [boot, scopeId, push, confirmFileDiscard]
  );

  // The bus resolves handlers through a ref, so its identity never changes while
  // callbacks close over the newest selection, scope and loaded lists.
  actionHandlersRef.current = {
    'ui.switchView': (args) => {
      const next = normalizeViewId(args.view);
      if (next) setView(next);
    },
    'ui.selectBlock': (args) => {
      const kind = String(args.kind);
      const id = String(args.id);
      const additive = args.additive === true;
      if (kind === 'function') {
        selectFunction(id);
        return;
      }
      if (kind === 'schema') {
        selectSchema(id, additive);
        if (view !== 'map' && view !== 'node') setView('map');
        return;
      }
      selectDraft(id, additive);
      if (view !== 'map' && view !== 'node') setView('map');
    },
    'ui.openDrawer': (args) => {
      const drawer = String(args.drawer);
      const id = typeof args.id === 'string' ? args.id : '';
      const create = args.mode === 'create' || !id;
      if (drawer === 'schema') {
        if (create) addSchema();
        else openSchemaEditor(id);
        return;
      }
      if (drawer === 'draft') {
        if (create) addDraft();
        else openDraftEditor(id);
        return;
      }
      if (drawer === 'invoke') {
        openInvoke();
        return;
      }
      openAssistant();
    },
    'ui.closeDrawer': () => {
      closeDrawer();
    },
    'ui.focusBlock': (args) => {
      const kind = String(args.kind);
      const id = String(args.id);
      if (kind === 'function') {
        selectFunction(id);
        setView('story');
        return;
      }
      if (kind === 'schema') selectSchema(id, false);
      else selectDraft(id, false);
      setView('map');
    },
    'ui.toggleTerminal': (args) => {
      setUiState({
        terminalOpen:
          typeof args.open === 'boolean' ? args.open : !ui.terminalOpen,
      });
    },
    'ui.captureViewport': (args) => {
      const target =
        args.target === 'drawer' || args.target === 'canvas' ? args.target : 'auto';
      return captureViewport(target);
    },
    'ui.newProject': (args) => {
      const prefill: Partial<BlueprintDraft> = {};
      for (const key of ['name', 'path', 'language', 'framework', 'database', 'notes'] as const) {
        const value = args[key];
        if (typeof value === 'string' && value.trim()) prefill[key] = value.trim();
      }
      openNewProjectWith(prefill);
      return { opened: true };
    },
    'blueprint.upsertSchema': async (args) => {
      if (!scope || scope.compatibility) throw new Error('Blueprint editing is unavailable here.');
      const schema = normalizeSchemaRecord(args.schema);
      if (!schema) throw new Error('A schema needs a non-empty name.');
      const existing = schema.id ? schemas.find((entry) => entry.id === schema.id) : undefined;
      const saved = existing
        ? await updateSchema(scope, existing.id, buildSchemaPayload({ ...schema, id: existing.id }))
        : await createSchema(scope, buildSchemaPayload({ ...schema, id: '' }));
      handleSchemaSaved(saved);
      return saved;
    },
    'blueprint.deleteSchema': async (args) => {
      if (!scope || scope.compatibility) throw new Error('Blueprint editing is unavailable here.');
      const schemaId = String(args.schemaId);
      await deleteSchemaRequest(scope, schemaId);
      handleSchemaDeleted(schemaId);
    },
    'blueprint.upsertDraft': async (args) => {
      if (!scope || scope.compatibility) throw new Error('Blueprint editing is unavailable here.');
      const draft = normalizeDraftRecord(args.draft);
      if (!draft) throw new Error('A draft needs a non-empty name.');
      const existing = draft.id ? drafts.find((entry) => entry.id === draft.id) : undefined;
      const saved = existing
        ? await updateDraft(scope, existing.id, buildDraftPayload({ ...draft, id: existing.id }))
        : await createDraft(scope, buildDraftPayload({ ...draft, id: '' }));
      handleDraftSaved(saved);
      return saved;
    },
    'blueprint.deleteDraft': async (args) => {
      if (!scope || scope.compatibility) throw new Error('Blueprint editing is unavailable here.');
      const draftId = String(args.draftId);
      await deleteDraftRequest(scope, draftId);
      handleDraftDeleted(draftId);
    },
    'blueprint.wireEdge': (args) => {
      const explicitKind =
        args.targetKind === 'draft' || args.targetKind === 'schema' ? args.targetKind : null;
      const draftId =
        typeof args.targetDraftId === 'string' ? args.targetDraftId.trim() : '';
      const schemaId =
        typeof args.targetSchemaId === 'string' ? args.targetSchemaId.trim() : '';
      const rawTarget = typeof args.targetId === 'string' ? args.targetId.trim() : '';
      const targetKind =
        explicitKind ?? (draftId && !schemaId ? 'draft' : 'schema');
      const targetId =
        rawTarget || ((targetKind === 'draft' ? draftId : schemaId) || schemaId || draftId);
      addDraftEdge(
        String(args.fnId ?? args.draftId),
        targetId,
        String(args.kind),
        typeof args.label === 'string' ? args.label : undefined,
        targetKind
      );
    },
    'workspace.checkBlueprint': async () => {
      if (!scope) throw new Error('Load a project first.');
      const result = await fetchBlueprintCheck(scope);
      setBlueprintFindings(result.findings);
      return result;
    },
    'workspace.applyFix': async (args) => {
      if (!scope) throw new Error('Load a project first.');
      const patch = args.patch as BlueprintPatch;
      if (
        !patch ||
        (patch.resource !== 'schema' && patch.resource !== 'draft') ||
        typeof patch.id !== 'string' ||
        typeof patch.body !== 'object' ||
        patch.body === null
      ) {
        throw new Error('A fix needs a schema/draft patch with an id and body.');
      }
      await applyBlueprintPatch(scope, patch);
      const result = await fetchBlueprintCheck(scope);
      setBlueprintFindings(result.findings);
      return result;
    },
    'workspace.generateCode': async (args) => {
      if (!scope || scope.compatibility) throw new Error('Code generation is unavailable here.');
      const dryRun = args.dryRun !== false;
      const result = await generateCode(scope, {
        dryRun,
        overwrite: args.overwrite === true,
      });
      if (!dryRun) {
        setGeneratedFnIds([...planFnIds(result)]);
        setGeneratePlan(null);
        setDraftRefreshKey((key) => key + 1);
        setSchemaRefreshKey((key) => key + 1);
        void refreshGraph(scope);
        const written = result.created + result.updated;
        push(`Generated ${written} file${written === 1 ? '' : 's'}.`, 'info');
      }
      return result;
    },
    'workspace.scanProject': async (args) => {
      const path = typeof args.path === 'string' ? args.path.trim() : '';
      if (path) await openWorkspace(path);
      else await refreshWorkspace();
      requestReload();
      return { path: path || null };
    },
    'workspace.invokeFn': async (args) => {
      if (!scope) throw new Error('Load a project first.');
      const fnId = String(args.fnId);
      const callArgs = args.args === undefined ? {} : args.args;
      const receiver =
        typeof args.className === 'string'
          ? {
              className: args.className,
              ...(args.receiverArgs !== undefined ? { receiverArgs: args.receiverArgs } : {}),
            }
          : undefined;
      return invokeFunction(
        scope,
        fnId,
        callArgs,
        receiver,
        invokeOverride === 'live' ? true : invokeOverride === 'simulate' ? false : undefined
      );
    },
    'terminal.open': async () => {
      setUiState({ terminalOpen: true });
      const sessionId = getUiState().terminalSessionId?.trim() ?? '';
      if (!sessionId) return { status: 'done', sessionId: '', tail: '' };
      return readTerminalTail(terminalAgentApi, sessionId, 25);
    },
    'terminal.run': (args) => runTerminalCommand(terminalAgentApi, args),
    'terminal.send': (args) => {
      const requested =
        typeof args.sessionId === 'string' ? args.sessionId.trim() : '';
      const sessionId = requested || getUiState().terminalSessionId?.trim() || '';
      if (!sessionId) throw new Error('No active terminal session.');
      return sendTerminalBytes(terminalAgentApi, { ...args, sessionId });
    },
    'terminal.read': (args) => {
      const requested =
        typeof args.sessionId === 'string' ? args.sessionId.trim() : '';
      const sessionId = requested || getUiState().terminalSessionId?.trim() || '';
      if (!sessionId) throw new Error('No active terminal session.');
      return readTerminalTail(terminalAgentApi, sessionId, args.lines);
    },
  };

  /** The agent isolated a target; apply it to the canvas without another ask. */
  useEffect(() => {
    const handler = (event: Event) => {
      const detail = (
        event as CustomEvent<{ kind?: string; id?: string; file?: string }>
      ).detail;
      const kind = detail?.kind ?? 'none';
      const id = detail?.id ?? '';
      if (kind === 'none' || !id) return;
      if (kind === 'function') {
        applyScopeFocus('function', id);
        return;
      }
      if (kind === 'schema') {
        selectSchema(id, false);
        setView('map');
        return;
      }
      if (kind === 'draft') {
        selectDraft(id, false);
        setView('map');
        return;
      }
      if (kind === 'file' || kind === 'class' || kind === 'module' || kind === 'project') {
        applyScopeFocus(
          kind,
          kind === 'project' ? '' : kind === 'file' ? detail.file || id : id
        );
      }
    };
    window.addEventListener('fnscope:focus-target', handler);
    return () => window.removeEventListener('fnscope:focus-target', handler);
  }, [selectFunction, selectSchema, selectDraft, applyScopeFocus]);

  // Server-routed app.* commands: apply the action, then acknowledge with the
  // refreshed snapshot so the tool observes what the user now sees.
  useEffect(() => {
    const handler = (event: Event) => {
      const detail = (
        event as CustomEvent<{
          commandId?: string;
          action?: string;
          params?: Record<string, unknown>;
        }>
      ).detail;
      if (!detail?.commandId || !detail.action) return;
      const commandId = detail.commandId;
      const params = detail.params ?? {};
      const target = String(params.target ?? '');
      const nodeId = String(params.nodeId ?? '');
      const mode = String(params.mode ?? '');
      let pending: Promise<unknown> | null = null;
      let resultValue: unknown;
      let failed = false;
      let failure: string | null = null;
      try {
        // Commit synchronous state changes before reading the snapshot. Async
        // frontend handlers (captureViewport, applyFix, terminal verbs) finish
        // before the acknowledgement is posted.
        flushSync(() => {
          switch (detail.action) {
          case 'app.navigate': {
            const next = normalizeViewId(params.view);
            if (next) setView(next);
            else if (String(params.view ?? '') === 'terminal') setUiState({ terminalOpen: true });
            break;
          }
          case 'app.focus': {
            const kind = String(params.kind ?? 'function');
            if (kind === 'project') {
              applyScopeFocus('project', '');
              break;
            }
            if (['function', 'class', 'file', 'module'].includes(kind)) {
              applyScopeFocus(kind as ScopeLevel, target);
            }
            break;
          }
          case 'app.openPanel': {
            const open = params.open !== false;
            const panel = String(params.panel ?? '');
            if (panel === 'assistant') setAssistantOpen(open);
            else if (panel === 'terminal') setUiState({ terminalOpen: open });
            else if (panel === 'diff') setView(open ? 'split' : 'map');
            else if (panel === 'inspector') {
              setDrawerOpen(open);
              if (open) setDrawerExpanded(true);
            } else if (panel === 'breadcrumbs') setView('story');
            break;
          }
          case 'app.highlight': {
            const nodeIds = Array.isArray(params.nodeIds)
              ? params.nodeIds.map((id) => String(id))
              : [];
            const edgeIds = Array.isArray(params.edgeIds)
              ? params.edgeIds.map((id) => String(id))
              : [];
            setAppHighlight({
              nodeIds,
              edgeIds,
              ...(typeof params.file === 'string' ? { file: params.file } : {}),
              ...(typeof params.line === 'number' ? { line: params.line } : {}),
              ...(typeof params.reason === 'string' ? { reason: params.reason } : {}),
            });
            if (nodeIds.length || edgeIds.length) setView('node');
            else if (typeof params.file === 'string') setView('story');
            break;
          }
          case 'app.selectNode': {
            if (graphIndex?.has(nodeId)) {
              selectFunction(nodeId);
              setView('story');
            } else if (schemas.some((schema) => schema.id === nodeId)) {
              selectSchema(nodeId, false);
              setView('map');
            } else if (drafts.some((draft) => draft.id === nodeId)) {
              selectDraft(nodeId, false);
              setView('map');
            }
            break;
          }
          case 'app.setInvokeMode': {
            if (mode === 'simulate' || mode === 'live') {
              setInvokeOverride(mode);
              setDrawerOpen(true);
            }
            break;
          }
          default:
            // Every frontend tool executes through the same immediate bridge.
            {
              const handler = actionHandlersRef.current[detail.action];
              if (handler) {
                const outcome = handler(params);
                if (outcome && typeof (outcome as Promise<unknown>).then === 'function') {
                  pending = outcome as Promise<unknown>;
                } else {
                  resultValue = outcome;
                }
              }
            }
            break;
          }
        });
      } catch (error) {
        failed = true;
        failure = errorMessage(error);
      }
      const acknowledge = (value: unknown) => {
        if (!scope) return;
        try {
          // Flush state updates scheduled by an awaited async handler so the
          // snapshot reflects what the user now sees.
          flushSync(() => {});
        } catch {
          // A handler error already became the failed acknowledgement state.
        }
        const payload: Record<string, unknown> = {
          ok: !failed,
          snapshot: screenSnapshotRef.current,
          ...(failed && failure ? { error: failure } : {}),
        };
        if (detail.action.startsWith('terminal.') && value && typeof value === 'object') {
          payload.data = value;
        }
        if (detail.action === 'ui.captureViewport' && value && typeof value === 'object') {
          const image = (value as { image?: { mime?: unknown; data?: unknown } }).image;
          if (
            image &&
            typeof image.mime === 'string' &&
            typeof image.data === 'string' &&
            image.data.length > 0
          ) {
            payload.image = { mime: image.mime, data: image.data };
          }
        }
        void uiBridgeClient.acknowledge(scope, commandId, payload).catch(() => {});
      };
      if (!failed && pending) {
        void pending.then(
          (value) => acknowledge(value),
          (error) => {
            failed = true;
            failure = errorMessage(error);
            acknowledge(undefined);
          }
        );
      } else {
        acknowledge(resultValue);
      }
    };
    window.addEventListener('fnscope:app-command', handler);
    return () => window.removeEventListener('fnscope:app-command', handler);
  }, [
    scope,
    graph,
    graphIndex,
    schemas,
    drafts,
    selectFunction,
    selectSchema,
    selectDraft,
    applyScopeFocus,
    clearSelection,
    uiBridgeClient,
  ]);

  const contextHeader = useMemo(
    () =>
      buildContextHeader({
        activeScope: scopeId,
        activeView: view,
        selected: selection
          ? {
              kind: selection.kind === 'fn' ? 'function' : selection.kind,
              id: selection.id,
            }
          : null,
        openDrawer: schemaEditor
          ? { kind: 'schema', ...(schemaEditor.schemaId ? { id: schemaEditor.schemaId } : {}) }
          : draftEditor
            ? { kind: 'draft', ...(draftEditor.fnId ? { id: draftEditor.fnId } : {}) }
            : assistantOpen
              ? { kind: 'assistant' }
              : drawerOpen
                ? { kind: 'invoke' }
                : null,
      }),
    [
      scopeId,
      view,
      selection,
      schemaEditor,
      draftEditor,
      assistantOpen,
      drawerOpen,
    ]
  );
  /** Chip-only navigation: select the session, never focus the xterm. */
  const showTerminalSession = useCallback((sessionId: string) => {
    const id = sessionId.trim();
    if (!id) return;
    setUiState(terminalShowState(id));
  }, []);

  const panelDocked = (panelId: PanelId) =>
    !PANEL_WINDOW ? panels[panelId].mode === 'docked' : PANEL_WINDOW === panelId;

  const inlineAssistantStickers =
    PANEL_WINDOW === 'assistant' ||
    (!PANEL_WINDOW && panels.assistant.mode === 'floating') ? (
      <>
        <TasksStickerDock inline panelOpen panelWidth={ui.assistantWidth} />
        <WatcherStickerDock
          inline
          panelOpen
          panelWidth={ui.assistantWidth}
          onOpenWatchers={openWatchersDialog}
        />
      </>
    ) : undefined;

  const assistantContent =
    scope && graph ? (
      <AssistantPanel
        key={scope.id}
        open={
          assistantOpen ||
          panels.assistant.mode === 'floating' ||
          PANEL_WINDOW === 'assistant'
        }
        onClose={() => {
          if (PANEL_WINDOW === 'assistant') { void closePanelWindow(); return; }
          setAssistantOpen(false);
          setAssistantMention(null);
          setAssistantHighlightSeq(null);
          if (panels.assistant.mode === 'floating') setPanelMode('assistant', 'docked');
        }}
        mention={assistantMention}
        onOpenSettings={openAiSettings}
        highlightSeq={assistantHighlightSeq}
        onFloat={PANEL_WINDOW ? undefined : () => setPanelMode('assistant', 'floating')}
        onPopOut={PANEL_WINDOW ? undefined : () => void popOutPanel('assistant')}
        canPopOut={!PANEL_WINDOW && canPopOut}
        stickers={inlineAssistantStickers}
        panelMode={PANEL_WINDOW === 'assistant' ? 'window' : panels.assistant.mode}
        onDock={() => {
          if (PANEL_WINDOW === 'assistant') { void closePanelWindow(); return; }
          setPanelMode('assistant', 'docked');
        }}
        onOpenWatchers={openWatchersDialog}
        onMoveToBackground={() => {
          if (PANEL_WINDOW === 'assistant') { void closePanelWindow(); return; }
          if (panels.assistant.mode === 'floating') setPanelMode('assistant', 'docked');
          setAssistantOpen(false);
        }}
        drafts={drafts}
      />
    ) : null;

  const detachedFile = Boolean(openFile && (panels.inspector.mode === 'floating' || PANEL_WINDOW === 'inspector'));
  const toggleFileDetach = useCallback(() => {
    const current = getUiState().panels.inspector;
    if (current.mode === 'floating') { setPanelMode('inspector', 'docked'); return; }
    if (canPopOut) { void popOutPanel('inspector'); return; }
    if (current.bounds.width < 760 || current.bounds.height < 520) setPanelBounds('inspector', { ...current.bounds, width: Math.max(current.bounds.width, 760), height: Math.max(current.bounds.height, 520) });
    setPanelMode('inspector', 'floating');
  }, [canPopOut, popOutPanel, setPanelMode, setPanelBounds]);
  const drawerContent =
    openFile && scope ? (
      <FileEditorSurface
        scope={scope} openFile={openFile} graph={graph} files={workspaceFiles} directories={workspaceDirectories} filesTruncated={filesTruncated}
        selectedId={selectedId} reveal={editorReveal} changeSignal={fileChangeSignal} detached={detachedFile} canDetach={!PANEL_WINDOW}
        onToggleDetach={toggleFileDetach} onClose={closeDrawer} onFocusNode={applyScopeFocus}
        onSelect={selectFunction} onOpenFunction={openFunctionInEditor} onOpenFile={openFileAt} onCreateFile={createFile} onCreateFolder={createFolder} onRenameFile={renameFile} onDeleteFile={deleteFile} onDirtyChange={setFileDirty} sourceControl={sourceControl}
      />
    ) : draftEditor && scope && (draftEditor.mode === 'create' || editorDraft) ? (
      <DraftInspector
        key={`draft:${draftEditor.mode}:${draftEditor.fnId ?? 'new'}`}
        scope={scope}
        mode={draftEditor.mode}
        draft={editorDraft}
        schemas={schemas}
        drafts={drafts}
        onClose={closeDraftEditor}
        onSaved={handleDraftSaved}
        onDeleted={handleDraftDeleted}
      />
    ) : schemaEditor && scope && (schemaEditor.mode === 'create' || editorSchema) ? (
      <SchemaInspector
        key={`${schemaEditor.mode}:${schemaEditor.schemaId ?? 'new'}`}
        scope={scope}
        mode={schemaEditor.mode}
        schema={editorSchema}
        schemas={schemas}
        onClose={closeSchemaEditor}
        onSaved={handleSchemaSaved}
        onDeleted={handleSchemaDeleted}
      />
    ) : scope && selectedFn ? (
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
        modeOverride={invokeOverride}
        onModeChange={setInvokeOverride}
      />
    ) : (
      <InvokeEmpty
        scope={scope}
        compatibility={compatibility}
        status={status}
        onClose={closeDrawer}
      />
    );

  const terminalContent = (
    <Terminal
      open={ui.terminalOpen || panels.terminal.mode === 'floating' || PANEL_WINDOW === 'terminal'}
      height={ui.terminalHeight}
      cwd={terminalCwd?.scopeId === scopeId ? terminalCwd.path : null} scopeId={boot.status === 'ready' ? scope?.id ?? null : undefined}
      onClose={() => {
        if (PANEL_WINDOW === 'terminal') { void closePanelWindow(); return; }
        setUiState({ terminalOpen: false, terminalMaximized: false });
        if (panels.terminal.mode === 'floating') setPanelMode('terminal', 'docked');
      }}
      onHeightChange={(height) => setUiState({ terminalHeight: clampTerminalHeight(height) })}
      onWorkspaceChanged={refreshAfterTerminal}
      onActivity={handleTerminalActivity}
      onFloat={PANEL_WINDOW ? undefined : () => setPanelMode('terminal', 'floating')}
      onPopOut={PANEL_WINDOW ? undefined : () => void popOutPanel('terminal')}
      canPopOut={!PANEL_WINDOW && canPopOut}
      autoFocus={PANEL_WINDOW === 'terminal'}
    />
  );

  return (
    <AssistantActionsProvider value={assistantActions}>
      <AssistantProvider
        scope={scope}
        fn={selectedFn ?? null}
        graph={graph}
        aiRevision={aiRevision}
        onFindingsChange={setBlueprintFindings}
        onShowTerminal={showTerminalSession}
        onOpenAssistant={openAssistant}
        onRevealQuote={revealQuoteTarget}
        screenSnapshot={screenSnapshot}
        contextHeader={contextHeader}
        view={view}
        selection={selection}
        schemas={schemas}
        drafts={drafts}
        onFocusContextRef={focusContextRef}
        autoSpeak={ui.liveOperatorSpeakReplies}
        onAutoSpeakChange={setAutoSpeakPreference}
      >
      <AnnotationsProvider scope={scope}>
      <>
      <AppShell
        topBar={PANEL_WINDOW ? null : (
        <TopBar
          scopes={scopes}
          activeScope={scope}
          onSelectScope={selectScope}
          onRemoveScope={requestRemoveScope}
          removingScopeId={removingScopeId}
          scopeMenuDisabled={boot.status !== 'ready'}
          view={view}
          onChangeView={setView}
          trail={
            !selectedFn && schemas.length && trail.length === 0
              ? [{ id: 'schema-model', label: 'Data model' }]
              : trail
          }
          onSelectTrail={selectTrail}
          functions={graph?.functions ?? []}
          onSelectFunction={selectFunction}
          onBack={goBack}
          backDisabled={trail.length <= 1}
          sidebarOpen={sidebarOpen}
          onToggleSidebar={() => setSidebarOpen((open) => !open)}
          assistantOpen={assistantOpen}
          onToggleAssistant={toggleAssistant}
          onToggleTerminal={toggleTerminal}
          desktop={isDesktopShell()}
          openingFolder={openingFolder}
          onOpenFolder={openFolder}
          onNewProject={openNewProject}
          hasOpenFile={Boolean(openFile)}
        />
      )}
      sidebar={PANEL_WINDOW ? null : (
        <Explorer
          graph={graph}
          files={workspaceFiles}
          filesTruncated={filesTruncated}
          selectedId={selectedId}
          openFile={openFile}
          onSelect={selectFunction}
          onOpenFunction={openFunctionInEditor}
          directories={workspaceDirectories} onOpenFile={openFileAt} onCreateFile={createFile} onCreateFolder={createFolder} onRenameFile={renameFile} onDeleteFile={deleteFile}
          search={search}
          onSearchChange={setSearch}
          searchRef={searchRef}
          status={status}
          scope={scope}
          error={error}
          onRetry={requestReload}
          onAddSchema={scope && !scope.compatibility ? addSchema : undefined}
        />
      )}
      canvas={PANEL_WINDOW ? null : (
        <div data-workspace-canvas className="flex h-full min-h-0 flex-col">
          <ScopeTrailBar
            boundary={scopeBoundary}
            trail={scopeTrail}
            onSelect={(level, id) => applyScopeFocus(level, level === 'project' ? '' : id)}
            onZoomOut={() => zoomScope('out')}
            onZoomIn={() => zoomScope('in')}
            canZoomOut={Boolean(scopeBoundary && scopeBoundary.level !== 'project')}
            canZoomIn={Boolean(scopeBoundary && scopeBoundary.level !== 'function')}
          />
          {appHighlight ? (
            <div
              data-highlight-banner
              className="flex shrink-0 flex-wrap items-center gap-2 border-b border-warn/30 bg-warn/10 px-3 py-1.5 text-[11.5px] leading-4 text-warn"
            >
              <span className="font-semibold">Highlighted</span>
              {appHighlight.reason ? <span>{appHighlight.reason}</span> : null}
              {appHighlight.file ? (
                <span className="font-mono text-[10.5px] text-warn/90">
                  {appHighlight.file}
                  {appHighlight.line ? `:${appHighlight.line}` : ''}
                </span>
              ) : null}
              {appHighlight.nodeIds.length ? (
                <span className="font-mono text-[10px] text-warn/80">
                  nodes {appHighlight.nodeIds.join(', ')}
                </span>
              ) : null}
              {appHighlight.edgeIds.length ? (
                <span className="font-mono text-[10px] text-warn/80">
                  edges {appHighlight.edgeIds.join(', ')}
                </span>
              ) : null}
              <button
                type="button"
                aria-label="Clear highlight"
                onClick={() => setAppHighlight(null)}
                className="ml-auto rounded px-1.5 py-0.5 text-[10px] text-warn/80 hover:bg-warn/10 hover:text-warn focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-accent/50"
              >
                Clear
              </button>
            </div>
          ) : null}
          <div className="flex min-h-0 flex-1 flex-col">
        {graph && (graph.functions.length > 0 || schemas.length > 0 || drafts.length > 0) ? (
          <CanvasViews
            key={`${scopeId}:${selectedId ?? 'none'}`}
            graph={graph}
            scope={scope}
            highlight={appHighlight}
            boundary={scopeBoundary}
            onBoundaryFocus={(level, id) => applyScopeFocus(level, id)}
            fn={selectedFn}
            selection={selection}
            changes={recentChanges}
            changedStepIds={changedStepIds}
            onReviewChange={reviewChange}
            onClearChanges={clearChanges}
            onOpenSourceControl={sourceControl.openFile}
            blueprint={scope?.blueprint}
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
            schemas={schemas}
            schemaEnabled={Boolean(scope && !scope.compatibility)}
            schemaSeverities={schemaSeverities}
            schemaPositions={scope ? ui.schemaPositions[scope.id] ?? {} : {}}
            schemaSizes={scope ? ui.schemaSizes[scope.id] ?? {} : {}}
            schemaSelectedIds={schemaSelectedIds}
            onSelectSchema={selectSchema}
            onOpenSchema={openSchemaEditor}
            onFocusSchema={focusSchema}
            onMoveSchemas={moveSchemas}
            onResizeSchemas={resizeSchemas}
            onAddSchema={addSchema}
            onAddRelation={addRelation}
            onUpdateRelation={updateRelation}
            onRerouteRelation={rerouteRelation}
            onRemoveRelation={removeRelation}
            drafts={drafts}
            draftSeverities={draftSeverities}
            blueprintFindings={blueprintFindings}
            onViewChange={setView}
            draftPositions={scope ? ui.draftPositions[scope.id] ?? {} : {}}
            draftSizes={scope ? ui.draftSizes[scope.id] ?? {} : {}}
            draftSelectedIds={draftSelectedIds}
            onSelectDraft={selectDraft}
            onOpenDraft={openDraftEditor}
            onFocusDraft={focusDraft}
            onMoveDrafts={moveDrafts}
            onResizeDrafts={resizeDrafts}
            onAddDraft={addDraft}
            generatedFnIds={generatedFnIds}
            onGenerateCode={
              scope && !scope.compatibility ? () => void openGenerate() : undefined
            }
            onAddDraftEdge={addDraftEdge}
            onUpdateDraftEdge={updateDraftEdge}
            onRemoveDraftEdge={removeDraftEdge}
            onClearSelection={clearSelection}
            onMarqueeSelect={(schemaIds, draftIds) => {
              setSelectedId(null);
              setTrail([]);
              setSchemaSelectedIds(schemaIds);
              setSchemaSelectedId(schemaIds[0] ?? null);
              setDraftSelectedIds(draftIds);
            }}
            schemaLinks={schemaLinks}
            onWarning={warnSchema}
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
            onNewFile={() => openExplorerCreate('file')}
            onNewFolder={() => openExplorerCreate('folder')}
            onAddSchema={scope && !scope.compatibility ? addSchema : undefined}
            onAddDraft={scope && !scope.compatibility ? addDraft : undefined}
          />
        )}
          </div>
        </div>
      )}
      assistant={panelDocked('assistant') ? assistantContent : null}
      assistantOpen={
        Boolean(scope) &&
        (PANEL_WINDOW === 'assistant'
          ? true
          : assistantOpen && panels.assistant.mode === 'docked')
      }
      drawer={panelDocked('inspector') ? drawerContent : null}
      drawerActions={
        drawerOpen && panels.inspector.mode === 'docked' && !PANEL_WINDOW ? (
          <div className="flex h-7 shrink-0 items-center gap-1 border-b border-line bg-panel px-2">
            <span className="text-[10px] font-semibold uppercase tracking-[0.14em] text-faint">
              Inspector
            </span>
            <span className="ml-auto flex items-center gap-1">
              <button
                type="button"
                data-inspector-float
                onClick={() => setPanelMode('inspector', 'floating')}
                className="rounded border border-line px-1.5 py-0.5 text-[10px] text-muted transition-colors hover:border-accent/40 hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
              >
                Float
              </button>
              {canPopOut ? (
                <button
                  type="button"
                  data-inspector-popout
                  onClick={() => void popOutPanel('inspector')}
                  className="rounded border border-line px-1.5 py-0.5 text-[10px] text-muted transition-colors hover:border-accent/40 hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
                >
                  Pop out
                </button>
              ) : null}
            </span>
          </div>
        ) : null
      }
      drawerOpen={drawerOpen && (panels.inspector.mode === 'docked' || PANEL_WINDOW === 'inspector')}
      provenance={PANEL_WINDOW ? null : (
        <ProvenanceStrip
          status={status}
          scope={scope}
          graph={graph}
          compatibility={compatibility}
          activity={activity}
          liveOperatorEnabled={ui.liveOperatorEnabled}
          onToggleLiveOperator={toggleLiveOperator}
          onOpenWorkspace={
            scope && !scope.compatibility ? () => openWorkspaceTab('annotations') : undefined
          }
          {...sourceControl.stripProps}
        />
      )}
      statusBar={PANEL_WINDOW ? <DetachedWindowStatusBar currentWindow={PANEL_WINDOW} workspaceLabel={scope?.label} /> : null}
      terminal={panelDocked('terminal') ? terminalContent : null}
        sidebarOpen={sidebarOpen}
        sidebarWidth={ui.sidebarWidth}
        onSidebarWidthChange={(width) => setUiState({ sidebarWidth: clampSidebarWidth(width) })}
        assistantWidth={ui.assistantWidth}
        onAssistantWidthChange={(width) =>
          setUiState({ assistantWidth: clampAssistantWidth(width) })
        }
        drawerExpanded={drawerExpanded}
        onCloseSidebar={() => setSidebarOpen(false)}
        onCloseDrawer={closeDrawer}
      />
      {!PANEL_WINDOW && assistantContent && panels.assistant.mode === 'floating' ? (
        <DetachablePanel
          panelId="assistant"
          title="Assistant"
          mode="floating"
          bounds={panels.assistant.bounds}
          open
          canPopOut={canPopOut}
          onModeChange={(mode) => setPanelMode('assistant', mode)}
          onBoundsChange={(bounds) => setPanelBounds('assistant', bounds)}
          onPopOut={() => void popOutPanel('assistant')}
          onClose={() => {
            setAssistantOpen(false);
            setPanelMode('assistant', 'docked');
          }}
        >
          {assistantContent}
        </DetachablePanel>
      ) : null}
      {!PANEL_WINDOW && drawerContent && panels.inspector.mode === 'floating' ? (
        <DetachablePanel
          panelId="inspector"
          title="Inspector"
          mode="floating"
          bounds={panels.inspector.bounds}
          open={drawerOpen}
          canPopOut={canPopOut}
          onModeChange={(mode) => setPanelMode('inspector', mode)}
          onBoundsChange={(bounds) => setPanelBounds('inspector', bounds)}
          onPopOut={() => void popOutPanel('inspector')}
          onClose={() => {
            closeDrawer();
            setPanelMode('inspector', 'docked');
          }}
        >
          {drawerContent}
        </DetachablePanel>
      ) : null}
      {!PANEL_WINDOW && terminalContent && panels.terminal.mode === 'floating' ? (
        <DetachablePanel
          panelId="terminal"
          title="Terminal"
          mode="floating"
          bounds={panels.terminal.bounds}
          open={ui.terminalOpen}
          canPopOut={canPopOut}
          onModeChange={(mode) => setPanelMode('terminal', mode)}
          onBoundsChange={(bounds) => setPanelBounds('terminal', bounds)}
          onPopOut={() => void popOutPanel('terminal')}
          onClose={() => {
            setUiState({ terminalOpen: false, terminalMaximized: false });
            setPanelMode('terminal', 'docked');
          }}
        >
          {terminalContent}
        </DetachablePanel>
      ) : null}
      <AiSettingsDialog
        open={aiSettingsOpen}
        onClose={() => setAiSettingsOpen(false)}
        onSaved={aiSettingsSaved}
        scope={scope}
        initialTab={aiSettingsTab}
        onOpenWatchers={openWatchersDialog}
      />
      {scope && !scope.compatibility ? (
        <WatchersDialog
          key={scope.id}
          open={watchersOpen}
          scope={scope}
          initialWatcherId={watchersInitialId}
          onClose={() => {
            setWatchersOpen(false);
            setWatchersInitialId(null);
          }}
          onOpenAssistant={openAssistantFromWatchers}
        />
      ) : null}
      <NewProjectDialog
        open={newProjectOpen}
        onClose={() => {
          setNewProjectOpen(false);
          setNewProjectDraft(null);
        }}
        onCreated={newProjectCreated}
        initialDraft={newProjectDraft}
      />
      {scope && !scope.compatibility ? (
        <GoalDialog
          open={goalOpen}
          scope={scope}
          initialTab={goalInitialTab}
          onClose={() => setGoalOpen(false)}
          onOpenSchema={openSchemaEditor}
          onOpenDraft={openDraftEditor}
          onAskAssistant={openAssistant}
        />
      ) : null}
      <GenerateDialog
        plan={generatePlan}
        onConfirm={confirmGenerate}
        onCancel={() => setGeneratePlan(null)}
        overwrite={generateOverwrite}
        onOverwriteChange={changeGenerateOverwrite}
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
        confirmLabel="Remove scope" danger
        busy={Boolean(removeTarget && removingScopeId === removeTarget.id)}
        onConfirm={() => void confirmRemoveScope()}
        onCancel={cancelRemoveScope}
      />
      <SourceControlHost scope={scope} controller={sourceControl} />
      {ui.liveOperatorEnabled && scope ? (
        <LiveOperatorHud enabled position={ui.liveOperatorPos} onPositionChange={(position) => setUiState({ liveOperatorPos: position })} onExpand={PANEL_WINDOW ? () => void popOutPanel('assistant') : openAssistantAt} drawerOpen={PANEL_WINDOW ? false : assistantOpen} onOpenSettings={openAiSettings} />
      ) : null}
      </>
      </AnnotationsProvider>
      {!PANEL_WINDOW && scope && panels.assistant.mode === 'docked' ? (
        <>
          <TasksStickerDock
            panelOpen={assistantOpen}
            panelWidth={ui.assistantWidth}
            rightClearance={stickerClearance}
          />
          <WatcherStickerDock
            panelOpen={assistantOpen}
            panelWidth={ui.assistantWidth}
            rightClearance={stickerClearance}
            onOpenWatchers={openWatchersDialog}
          />
        </>
      ) : null}
      </AssistantProvider>
    </AssistantActionsProvider>
  );
}

/** App owns providers and the workspace state; main.tsx only mounts it. */
export default function App() {
  if (API_WORKSPACE) {
    return <ApiWorkspaceWindow workspace={API_WORKSPACE} />;
  }
  return (
    <ThemeProvider>
      <ToastProvider>
        <WorkspaceApp />
      </ToastProvider>
    </ThemeProvider>
  );
}
