/**
 * Persistent workspace state.
 *
 * The desktop window is served from an ephemeral loopback port, so localStorage
 * is a per-launch cache there. The Tauri shell owns the durable copy; the browser
 * lane keeps the same object in localStorage. One normalized snapshot drives both.
 */
import type { HudPoint } from '../assistant/hud';
import { desktopInvoke, isDesktopShell } from '../lib/desktop';
import type { NodeDirection } from '../lib/nodeView';
import type { ThemeName, ViewId } from '../lib/types';

/** localStorage key for the whole snapshot. */
export const UI_STATE_KEY = 'fnscope-ui-state';
/** Existing theme key, kept so theme.js can paint before React mounts. */
export const THEME_KEY = 'fnscope-workspace-theme';
/** Legacy scope key; still read once so older sessions keep their scope. */
const LEGACY_SCOPE_KEY = 'fnscope-workspace-scope';

/** Sidebar width limits shared by the drag handler and the normalizer. */
export const SIDEBAR_MIN = 220;
/** Wide enough for a long module tree without eating the canvas. */
export const SIDEBAR_MAX = 480;
/** Assistant dock width limits shared by the drag handle and the normalizer. */
export const ASSISTANT_MIN = 320;
/** Wide enough for shell output and diffs without hiding the canvas. */
export const ASSISTANT_MAX = 720;
/** Restored by a double-click on the assistant handle. */
export const ASSISTANT_DEFAULT = 340;
/** Terminal height limits shared by the splitter and the normalizer. */
export const TERMINAL_MIN = 120;
/** Leaves the canvas useful on a short window. */
export const TERMINAL_MAX = 480;

/** Assistant composer height limits shared by its drag grip and storage. */
export const ASSISTANT_COMPOSER_MIN_HEIGHT = 64;
export const ASSISTANT_COMPOSER_MAX_HEIGHT = 360;
/** 0 means automatic grow; a positive value is a user-dragged textarea height. */
export const ASSISTANT_COMPOSER_DEFAULT_HEIGHT = 0;
/** Live Operator expanded card size limits. */
export const LIVE_OPERATOR_MIN_WIDTH = 300;
export const LIVE_OPERATOR_MAX_WIDTH = 760;
export const LIVE_OPERATOR_MIN_HEIGHT = 180;
export const LIVE_OPERATOR_MAX_HEIGHT = 720;

/** Persisted footprint of the expanded Live Operator card. */
export interface HudSize {
  width: number;
  height: number;
}

/** Cards is the structured runner; PTY is the persistent interactive shell. */
export type TerminalTab = 'cards' | 'pty';

/** One freeform schema card position in scene coordinates. */
export interface SchemaPosition {
  x: number;
  y: number;
}

/** One manually resized schema card footprint. */
export interface SchemaSize {
  width: number;
  height: number;
}

/** Saved schema positions keyed by scope id, then schema id. */
export type SchemaPositions = Record<string, Record<string, SchemaPosition>>;

/** Saved schema sizes keyed by scope id, then schema id. */
export type SchemaSizes = Record<string, Record<string, SchemaSize>>;

/** One freeform draft block position in scene coordinates. */
export interface DraftPosition {
  x: number;
  y: number;
}

/** One manually resized draft block footprint. */
export interface DraftSize {
  width: number;
  height: number;
}

/** Saved draft positions keyed by scope id, then draft id. */
export type DraftPositions = Record<string, Record<string, DraftPosition>>;

/** Saved draft sizes keyed by scope id, then draft id. */
export type DraftSizes = Record<string, Record<string, DraftSize>>;

/** The three surfaces that can detach from the workspace shell. */
export type PanelId = 'assistant' | 'terminal' | 'inspector';

/** A panel either sits in its shell slot, floats over the canvas, or owns an OS window. */
export type PanelMode = 'docked' | 'floating' | 'window';

/** One floating panel's viewport rectangle, persisted across launches. */
export interface PanelBounds {
  x: number;
  y: number;
  width: number;
  height: number;
}

/** Persisted mode and floating bounds for one panel. */
export interface PanelState {
  mode: PanelMode;
  bounds: PanelBounds;
}

/** All three panel states, keyed by id. */
export type PanelStates = Record<PanelId, PanelState>;

/** Floating panels never shrink below a usable editing surface. */
export const PANEL_MIN_WIDTH = 280;
/** Enough for a terminal prompt and several log rows. */
export const PANEL_MIN_HEIGHT = 220;

/** First-float defaults; the wrapper clamps these to the live viewport. */
export function defaultPanelState(panelId: PanelId): PanelState {
  switch (panelId) {
    case 'assistant':
      return { mode: 'docked', bounds: { x: 80, y: 72, width: 460, height: 620 } };
    case 'terminal':
      return { mode: 'docked', bounds: { x: 120, y: 110, width: 780, height: 400 } };
    default:
      return { mode: 'docked', bounds: { x: 200, y: 64, width: 480, height: 720 } };
  }
}

/** A complete, independent default for all three panels. */
export function defaultPanelStates(): PanelStates {
  return {
    assistant: defaultPanelState('assistant'),
    terminal: defaultPanelState('terminal'),
    inspector: defaultPanelState('inspector'),
  };
}

/** Keep a floating rectangle inside the viewport and above the minimum size. */
export function clampPanelBounds(
  bounds: PanelBounds,
  viewportWidth: number,
  viewportHeight: number
): PanelBounds {
  const maxWidth = Math.max(PANEL_MIN_WIDTH, viewportWidth);
  const maxHeight = Math.max(PANEL_MIN_HEIGHT, viewportHeight);
  const width = Math.min(Math.max(PANEL_MIN_WIDTH, Math.round(bounds.width)), maxWidth);
  const height = Math.min(Math.max(PANEL_MIN_HEIGHT, Math.round(bounds.height)), maxHeight);
  return {
    width,
    height,
    x: Math.min(Math.max(0, Math.round(bounds.x)), Math.max(0, viewportWidth - width)),
    y: Math.min(Math.max(0, Math.round(bounds.y)), Math.max(0, viewportHeight - height)),
  };
}

function isPanelMode(value: unknown): value is PanelMode {
  return value === 'docked' || value === 'floating' || value === 'window';
}

/** Validate stored panel state; one bad panel never poisons the other two. */
export function normalizePanelStates(value: unknown): PanelStates {
  const base = defaultPanelStates();
  if (typeof value !== 'object' || value === null || Array.isArray(value)) return base;
  const record = value as Record<string, unknown>;
  for (const panelId of ['assistant', 'terminal', 'inspector'] as PanelId[]) {
    const raw = record[panelId];
    if (typeof raw !== 'object' || raw === null || Array.isArray(raw)) continue;
    const entry = raw as Record<string, unknown>;
    const bounds =
      typeof entry.bounds === 'object' && entry.bounds !== null && !Array.isArray(entry.bounds)
        ? (entry.bounds as Record<string, unknown>)
        : {};
    if (
      typeof bounds.x === 'number' &&
      Number.isFinite(bounds.x) &&
      typeof bounds.y === 'number' &&
      Number.isFinite(bounds.y) &&
      typeof bounds.width === 'number' &&
      Number.isFinite(bounds.width) &&
      typeof bounds.height === 'number' &&
      Number.isFinite(bounds.height) &&
      isPanelMode(entry.mode)
    ) {
      base[panelId] = {
        mode: entry.mode,
        bounds: {
          x: Math.round(bounds.x),
          y: Math.round(bounds.y),
          width: Math.round(bounds.width),
          height: Math.round(bounds.height),
        },
      };
    }
  }
  return base;
}

/** Everything restored on launch. */
export interface UiState {
  scopeId: string | null;
  selectedFnId: string | null;
  view: ViewId;
  nodeDirection: NodeDirection;
  /** null means "choose from the viewport", so a first launch is responsive. */
  sidebarOpen: boolean | null;
  sidebarWidth: number;
  /** Right dock width chosen by the drag handle; independent of the explorer. */
  assistantWidth: number;
  /** Manually dragged height of the assistant composer textarea (persisted). */
  assistantComposerHeight: number;
  terminalOpen: boolean;
  terminalHeight: number;
  /** Whether the floating dock was left in full-workspace view. */
  terminalMaximized: boolean;
  /** Recent terminal commands, newest last; survives app restarts. */
  terminalHistory: string[];
  /** Selected terminal surface; PTY is the default for real interactive use. */
  terminalTab: TerminalTab;
  /** Selected PTY session, or null when none is live. */
  terminalSessionId: string | null;
  theme: ThemeName;
  /** User-placed Schema Blocks; a saved coordinate always beats auto-layout. */
  schemaPositions: SchemaPositions;
  /** User-resized Schema Blocks; the saved footprint beats the default card. */
  schemaSizes: SchemaSizes;
  /** User-placed draft blocks; a saved coordinate always beats auto-layout. */
  draftPositions: DraftPositions;
  /** User-resized draft blocks; the saved footprint beats the default card. */
  draftSizes: DraftSizes;
  /** Docked/floating/window mode and floating bounds for the three panels. */
  panels: PanelStates;
  /** Whether the floating Live Operator surface is on. */
  liveOperatorEnabled: boolean;
  /** Last pointer-up position of the floating icon; null means bottom-right. */
  liveOperatorPos: HudPoint | null;
  /** Persisted expanded Live Operator card top-left; null means anchored to the icon. */
  liveOperatorCardPos: HudPoint | null;
  /** Persisted expanded Live Operator card size; null means the default footprint. */
  liveOperatorSize: HudSize | null;
  /** Shared auto-speak preference; the drawer and HUD read the same value. */
  liveOperatorSpeakReplies: boolean;
}

/** Defaults used until hydration completes (or when storage is blocked). */
export function defaultUiState(): UiState {
  return {
    scopeId: null,
    selectedFnId: null,
    view: 'story',
    nodeDirection: 'forward',
    sidebarOpen: null,
    sidebarWidth: 270,
    assistantWidth: ASSISTANT_DEFAULT,
    assistantComposerHeight: ASSISTANT_COMPOSER_DEFAULT_HEIGHT,
    terminalOpen: false,
    terminalHeight: 240,
    terminalMaximized: false,
    terminalHistory: [],
    terminalTab: 'pty',
    terminalSessionId: null,
    theme: 'paper',
    schemaPositions: {},
    schemaSizes: {},
    draftPositions: {},
    draftSizes: {},
    panels: defaultPanelStates(),
    liveOperatorEnabled: false,
    liveOperatorPos: null,
    liveOperatorCardPos: null,
    liveOperatorSize: null,
    liveOperatorSpeakReplies: true,
  };
}

/** Keep an assistant composer height inside its usable range. */
export function clampAssistantComposerHeight(value: number): number {
  if (!Number.isFinite(value) || value <= 0) return 0;
  return Math.min(
    ASSISTANT_COMPOSER_MAX_HEIGHT,
    Math.max(ASSISTANT_COMPOSER_MIN_HEIGHT, Math.round(value))
  );
}

/** Keep a floating Live Operator card size inside its usable range. */
export function clampLiveOperatorSize(size: HudSize): HudSize {
  return {
    width: Math.min(
      LIVE_OPERATOR_MAX_WIDTH,
      Math.max(LIVE_OPERATOR_MIN_WIDTH, Math.round(size.width))
    ),
    height: Math.min(
      LIVE_OPERATOR_MAX_HEIGHT,
      Math.max(LIVE_OPERATOR_MIN_HEIGHT, Math.round(size.height))
    ),
  };
}

/** Keep a width inside the panel's usable range. */
export function clampSidebarWidth(value: number): number {
  return Math.min(SIDEBAR_MAX, Math.max(SIDEBAR_MIN, Math.round(value)));
}

/** Keep the assistant dock inside the range that leaves the canvas usable. */
export function clampAssistantWidth(value: number): number {
  return Math.min(ASSISTANT_MAX, Math.max(ASSISTANT_MIN, Math.round(value)));
}

/** Keep a height inside the terminal's usable range. */
export function clampTerminalHeight(value: number): number {
  return Math.min(TERMINAL_MAX, Math.max(TERMINAL_MIN, Math.round(value)));
}

function isView(value: unknown): value is ViewId {
  return value === 'story' || value === 'map' || value === 'split' || value === 'raw' || value === 'node';
}

function isDirection(value: unknown): value is NodeDirection {
  return value === 'forward' || value === 'backward';
}

function isTheme(value: unknown): value is ThemeName {
  return value === 'paper' || value === 'graphite';
}

function isTerminalTab(value: unknown): value is TerminalTab {
  return value === 'cards' || value === 'pty';
}

/** Keeps only finite, positive sizes for non-empty scope and schema ids. */
export function normalizeSchemaSizes(value: unknown): SchemaSizes {
  if (typeof value !== 'object' || value === null || Array.isArray(value)) return {};
  const sizes: SchemaSizes = {};
  for (const [scopeId, entries] of Object.entries(value as Record<string, unknown>)) {
    if (!scopeId.trim() || typeof entries !== 'object' || entries === null || Array.isArray(entries)) {
      continue;
    }
    const scoped: Record<string, SchemaSize> = {};
    for (const [schemaId, raw] of Object.entries(entries as Record<string, unknown>)) {
      if (!schemaId.trim() || typeof raw !== 'object' || raw === null || Array.isArray(raw)) {
        continue;
      }
      const record = raw as Record<string, unknown>;
      if (
        typeof record.width !== 'number' ||
        !Number.isFinite(record.width) ||
        record.width <= 0 ||
        typeof record.height !== 'number' ||
        !Number.isFinite(record.height) ||
        record.height <= 0
      ) {
        continue;
      }
      scoped[schemaId] = {
        width: Math.round(record.width),
        height: Math.round(record.height),
      };
    }
    if (Object.keys(scoped).length) sizes[scopeId] = scoped;
  }
  return sizes;
}

/** Keeps only finite coordinates for non-empty scope and schema ids. */
export function normalizeSchemaPositions(value: unknown): SchemaPositions {
  if (typeof value !== 'object' || value === null || Array.isArray(value)) return {};
  const positions: SchemaPositions = {};
  for (const [scopeId, entries] of Object.entries(value as Record<string, unknown>)) {
    if (!scopeId.trim() || typeof entries !== 'object' || entries === null || Array.isArray(entries)) {
      continue;
    }
    const scoped: Record<string, SchemaPosition> = {};
    for (const [schemaId, raw] of Object.entries(entries as Record<string, unknown>)) {
      if (!schemaId.trim() || typeof raw !== 'object' || raw === null || Array.isArray(raw)) {
        continue;
      }
      const record = raw as Record<string, unknown>;
      if (
        typeof record.x !== 'number' ||
        !Number.isFinite(record.x) ||
        typeof record.y !== 'number' ||
        !Number.isFinite(record.y)
      ) {
        continue;
      }
      scoped[schemaId] = { x: Math.round(record.x), y: Math.round(record.y) };
    }
    if (Object.keys(scoped).length) positions[scopeId] = scoped;
  }
  return positions;
}

/** Keeps only finite, positive sizes for non-empty scope and draft ids. */
export function normalizeDraftSizes(value: unknown): DraftSizes {
  if (typeof value !== 'object' || value === null || Array.isArray(value)) return {};
  const sizes: DraftSizes = {};
  for (const [scopeId, entries] of Object.entries(value as Record<string, unknown>)) {
    if (!scopeId.trim() || typeof entries !== 'object' || entries === null || Array.isArray(entries)) {
      continue;
    }
    const scoped: Record<string, DraftSize> = {};
    for (const [draftId, raw] of Object.entries(entries as Record<string, unknown>)) {
      if (!draftId.trim() || typeof raw !== 'object' || raw === null || Array.isArray(raw)) {
        continue;
      }
      const record = raw as Record<string, unknown>;
      if (
        typeof record.width !== 'number' ||
        !Number.isFinite(record.width) ||
        record.width <= 0 ||
        typeof record.height !== 'number' ||
        !Number.isFinite(record.height) ||
        record.height <= 0
      ) {
        continue;
      }
      scoped[draftId] = {
        width: Math.round(record.width),
        height: Math.round(record.height),
      };
    }
    if (Object.keys(scoped).length) sizes[scopeId] = scoped;
  }
  return sizes;
}

/** Keeps only finite coordinates for non-empty scope and draft ids. */
export function normalizeDraftPositions(value: unknown): DraftPositions {
  if (typeof value !== 'object' || value === null || Array.isArray(value)) return {};
  const positions: DraftPositions = {};
  for (const [scopeId, entries] of Object.entries(value as Record<string, unknown>)) {
    if (!scopeId.trim() || typeof entries !== 'object' || entries === null || Array.isArray(entries)) {
      continue;
    }
    const scoped: Record<string, DraftPosition> = {};
    for (const [draftId, raw] of Object.entries(entries as Record<string, unknown>)) {
      if (!draftId.trim() || typeof raw !== 'object' || raw === null || Array.isArray(raw)) {
        continue;
      }
      const record = raw as Record<string, unknown>;
      if (
        typeof record.x !== 'number' ||
        !Number.isFinite(record.x) ||
        typeof record.y !== 'number' ||
        !Number.isFinite(record.y)
      ) {
        continue;
      }
      scoped[draftId] = { x: Math.round(record.x), y: Math.round(record.y) };
    }
    if (Object.keys(scoped).length) positions[scopeId] = scoped;
  }
  return positions;
}

/**
 * A saved floating position is only useful when both coordinates are finite;
 * anything else falls back to the default corner instead of a NaN transform.
 */
export function normalizeLiveOperatorPos(value: unknown): HudPoint | null {
  if (typeof value !== 'object' || value === null || Array.isArray(value)) return null;
  const record = value as Record<string, unknown>;
  if (
    typeof record.x !== 'number' ||
    !Number.isFinite(record.x) ||
    typeof record.y !== 'number' ||
    !Number.isFinite(record.y)
  ) {
    return null;
  }
  return { x: Math.round(record.x), y: Math.round(record.y) };
}

/** Validate a persisted Live Operator card size; malformed values fall back to default. */
export function normalizeLiveOperatorSize(value: unknown): HudSize | null {
  if (typeof value !== 'object' || value === null || Array.isArray(value)) return null;
  const record = value as Record<string, unknown>;
  if (
    typeof record.width !== 'number' ||
    !Number.isFinite(record.width) ||
    typeof record.height !== 'number' ||
    !Number.isFinite(record.height)
  ) {
    return null;
  }
  return clampLiveOperatorSize({ width: record.width, height: record.height });
}

/**
 * Validate an arbitrary stored object field by field. Unknown or stale values
 * fall back instead of poisoning the shell with an invalid view or NaN width.
 */
export function normalizeUiState(raw: unknown): UiState {
  const base = defaultUiState();
  if (typeof raw !== 'object' || raw === null || Array.isArray(raw)) return base;
  const record = raw as Record<string, unknown>;
  return {
    scopeId:
      typeof record.scopeId === 'string' && record.scopeId.trim()
        ? record.scopeId.trim()
        : null,
    selectedFnId:
      typeof record.selectedFnId === 'string' && record.selectedFnId.trim()
        ? record.selectedFnId.trim()
        : null,
    view: isView(record.view) ? record.view : base.view,
    nodeDirection: isDirection(record.nodeDirection) ? record.nodeDirection : base.nodeDirection,
    sidebarOpen:
      typeof record.sidebarOpen === 'boolean' ? record.sidebarOpen : null,
    sidebarWidth:
      typeof record.sidebarWidth === 'number' && Number.isFinite(record.sidebarWidth)
        ? clampSidebarWidth(record.sidebarWidth)
        : base.sidebarWidth,
    assistantWidth:
      typeof record.assistantWidth === 'number' && Number.isFinite(record.assistantWidth)
        ? clampAssistantWidth(record.assistantWidth)
        : base.assistantWidth,
    assistantComposerHeight:
      typeof record.assistantComposerHeight === 'number' &&
      Number.isFinite(record.assistantComposerHeight)
        ? clampAssistantComposerHeight(record.assistantComposerHeight)
        : base.assistantComposerHeight,
    terminalOpen: record.terminalOpen === true,
    terminalHeight:
      typeof record.terminalHeight === 'number' && Number.isFinite(record.terminalHeight)
        ? clampTerminalHeight(record.terminalHeight)
        : base.terminalHeight,
    terminalMaximized: record.terminalMaximized === true,
    terminalHistory: Array.isArray(record.terminalHistory)
      ? record.terminalHistory
          .filter(
            (entry): entry is string =>
              typeof entry === 'string' && entry.trim().length > 0
          )
          .map((entry) => entry.trim())
          .slice(-50)
      : base.terminalHistory,
    terminalTab: isTerminalTab(record.terminalTab) ? record.terminalTab : base.terminalTab,
    terminalSessionId:
      typeof record.terminalSessionId === 'string' && record.terminalSessionId.trim()
        ? record.terminalSessionId.trim()
        : null,
    theme: isTheme(record.theme) ? record.theme : base.theme,
    schemaPositions: normalizeSchemaPositions(record.schemaPositions),
    schemaSizes: normalizeSchemaSizes(record.schemaSizes),
    draftPositions: normalizeDraftPositions(record.draftPositions),
    draftSizes: normalizeDraftSizes(record.draftSizes),
    panels: normalizePanelStates(record.panels),
    liveOperatorEnabled: record.liveOperatorEnabled === true,
    liveOperatorPos: normalizeLiveOperatorPos(record.liveOperatorPos),
    liveOperatorCardPos: normalizeLiveOperatorPos(record.liveOperatorCardPos),
    liveOperatorSize: normalizeLiveOperatorSize(record.liveOperatorSize),
    liveOperatorSpeakReplies:
      typeof record.liveOperatorSpeakReplies === 'boolean'
        ? record.liveOperatorSpeakReplies
        : base.liveOperatorSpeakReplies,
  };
}

function readLocal(): UiState {
  const state = defaultUiState();
  try {
    if (typeof document !== 'undefined') {
      const attribute = document.documentElement.getAttribute('data-theme');
      if (isTheme(attribute)) state.theme = attribute;
    }
    const raw = window.localStorage.getItem(UI_STATE_KEY);
    if (raw) return normalizeUiState({ ...state, ...(JSON.parse(raw) as unknown) });
    const legacyScope = window.localStorage.getItem(LEGACY_SCOPE_KEY);
    if (legacyScope) state.scopeId = legacyScope;
    const theme = window.localStorage.getItem(THEME_KEY);
    if (isTheme(theme)) state.theme = theme;
  } catch {
    // Storage can be blocked; defaults still make a usable shell.
  }
  return state;
}

let current: UiState = typeof window === 'undefined' ? defaultUiState() : readLocal();
const listeners = new Set<() => void>();
let hydrated = !isDesktopShell();
let saveTimer: number | null = null;
let hydratePromise: Promise<void> | null = null;

function sameState(left: UiState, right: UiState): boolean {
  return (
    left.scopeId === right.scopeId &&
    left.selectedFnId === right.selectedFnId &&
    left.view === right.view &&
    left.nodeDirection === right.nodeDirection &&
    left.sidebarOpen === right.sidebarOpen &&
    left.sidebarWidth === right.sidebarWidth &&
    left.assistantWidth === right.assistantWidth &&
    left.assistantComposerHeight === right.assistantComposerHeight &&
    left.terminalOpen === right.terminalOpen &&
    left.terminalHeight === right.terminalHeight &&
    left.terminalMaximized === right.terminalMaximized &&
    left.terminalHistory.length === right.terminalHistory.length &&
    left.terminalHistory.every((entry, index) => entry === right.terminalHistory[index]) &&
    left.terminalTab === right.terminalTab &&
    left.terminalSessionId === right.terminalSessionId &&
    left.theme === right.theme &&
    JSON.stringify(left.schemaPositions) === JSON.stringify(right.schemaPositions) &&
    JSON.stringify(left.schemaSizes) === JSON.stringify(right.schemaSizes) &&
    JSON.stringify(left.draftPositions) === JSON.stringify(right.draftPositions) &&
    JSON.stringify(left.draftSizes) === JSON.stringify(right.draftSizes) &&
    JSON.stringify(left.panels) === JSON.stringify(right.panels) &&
    left.liveOperatorEnabled === right.liveOperatorEnabled &&
    JSON.stringify(left.liveOperatorPos) === JSON.stringify(right.liveOperatorPos) &&
    JSON.stringify(left.liveOperatorCardPos) === JSON.stringify(right.liveOperatorCardPos) &&
    JSON.stringify(left.liveOperatorSize) === JSON.stringify(right.liveOperatorSize) &&
    left.liveOperatorSpeakReplies === right.liveOperatorSpeakReplies
  );
}

function notify(): void {
  for (const listener of listeners) listener();
}

function mirrorTheme(theme: ThemeName): void {
  try {
    window.localStorage.setItem(THEME_KEY, theme);
  } catch {
    // The pre-paint mirror is a convenience; the live state is already updated.
  }
}

function persist(): void {
  try {
    window.localStorage.setItem(UI_STATE_KEY, JSON.stringify(current));
    window.localStorage.setItem(LEGACY_SCOPE_KEY, current.scopeId ?? '');
  } catch {
    // The in-memory snapshot and the Tauri save still work.
  }
  if (!isDesktopShell() || !hydrated) return;
  if (saveTimer !== null) window.clearTimeout(saveTimer);
  saveTimer = window.setTimeout(() => {
    saveTimer = null;
    void desktopInvoke('save_ui_state', { state: JSON.stringify(current) }).catch(() => {});
  }, 200);
}

/** Current immutable-by-convention snapshot read by React. */
export function getUiState(): UiState {
  return current;
}

/** Subscribe to snapshot changes; returns the unsubscribe function. */
export function subscribeUiState(listener: () => void): () => void {
  listeners.add(listener);
  return () => listeners.delete(listener);
}

/** Merge a patch, validate it and persist it. */
export function setUiState(patch: Partial<UiState>): void {
  const next = normalizeUiState({ ...current, ...patch });
  if (sameState(current, next)) return;
  current = next;
  mirrorTheme(next.theme);
  persist();
  notify();
}

/**
 * Load the desktop copy once. Browser callers resolve immediately; a failed IPC
 * call keeps the localStorage snapshot instead of blanking the app.
 */
export function hydrateUiState(): Promise<void> {
  if (hydrated) return Promise.resolve();
  if (hydratePromise) return hydratePromise;
  hydratePromise = (async () => {
    try {
      const raw = await desktopInvoke<string | null>('load_ui_state');
      if (raw) {
        const parsed = JSON.parse(raw) as unknown;
        current = normalizeUiState({ ...current, ...parsed });
        mirrorTheme(current.theme);
        notify();
      }
    } catch {
      // Keep the local snapshot; the next save will rewrite the file.
    } finally {
      hydrated = true;
      hydratePromise = null;
    }
  })();
  return hydratePromise;
}

/** Test hook: replace the snapshot without touching storage. */
export function replaceUiStateForTest(next: UiState): void {
  current = normalizeUiState(next);
  notify();
}
