import React, { createContext, useCallback, useContext, useEffect, useMemo, useRef, useState, useSyncExternalStore } from 'react';
import {
  activateProviderProfile,
  applyBlueprintInspectFixes,
  applyBlueprintPatch,
  askAssistant,
  assistantScopeStreamUrl,
  cancelAssistantPending,
  cancelAssistantTurn,
  cancelAssistantTurnById,
  cancelAssistantTurnOnUnload,
  enqueueAssistantMessage,
  createBlueprintInspectAnnotations,
  fetchAiSettings,
  fetchAssistantSession,
  fetchBlueprintCheck,
  fetchBlueprintInspect,
  fetchAnnotations,
  fetchGoals,
  fetchHealth,
  fetchScopeEvents,
  fetchSkills,
  fetchTypes,
  markAnnotationInProgress,
  fetchAgentCatalog,
  refreshWorkspace,
  replyScopePermission,
  resetAssistantSession,
  saveAiSettings,
  steerAssistantPending,
} from '../api';
import { captureViewport, shouldAttachViewport } from '../vision';
import { subscribeWorkbenchContext, workbenchContextNote } from '../apiworkbench/contextBridge';
import type { ActiveContextHeader } from './contextHeader';
import { contextNote, hydrateActionChips, spokenSummary, type ActionChip } from './actions';
import {
  hydrateConversation,
  mergeArchivedTurns,
  pruneEmptyInterruptedTurns,
  stripActiveContext,
} from './session';
import { responseTurnId, streamTurnId } from './turns';
import {
  fetchChildScopes,
  fetchHydratedSession,
  type HydratedScopeSession,
} from './sessionHydration';
export { fetchChildScopes } from './sessionHydration';
import { appendLiveEvent, mergePendingInputs, mergeTurnEvents, mergeTurnsByIdentity, seedLiveEvents } from './turnMerge';
import { useAssistantWindowSync, type AssistantWindowSnapshot } from './windowSync';
import { activeTerminalDigest } from './terminalDigest';
import { PANEL_WINDOW } from '../state/panelRecovery';
import { getUiState } from '../state/uiState';
import { broadcastWorkspaceMessage } from '../state/panelSync';
import { createVoicePlugin, probeVoiceStatus, type VoicePlugin } from '../voice';
import {
  sortFindings,
  type BlueprintCheckResult,
  type BlueprintFinding,
  type BlueprintSeverity,
} from '../blueprints/blueprintCheck';
import type {
  AgentCatalogResponse,
  AgentEventView,
  AgentFocus,
  AgentRuntime,
  AiSettings,
  AssistantContextSummary,
  AssistantMessage,
  AssistantMessageStatus,
  AssistantUsage,
  BlueprintInspectAnnotateResult,
  BlueprintInspectFixResult,
  BlueprintInspection,
  ContextCandidate,
  ContextRef,
  DraftFnRecord,
  FnGraph,
  FnRecord,
  SchemaRecord,
  ScopeDescriptor,
  ScreenSnapshot,
  SessionPendingInput,
  ToolMode,
  ViewId,
} from '../types/index';
import type { GoalRecord, SkillRecord } from '../goals/goals';
import type { TypeDefinition } from '../types/typeDefs';
import {
  isActiveAnnotation,
  type Annotation,
  type AnnotationCounts,
} from '../annotations/annotations';
import { typeKey } from '../types/typeLinks';
import type { CanvasSelection } from '../state/selection';
import {
  contextRefKey,
  mergeContextRefs,
  removeContextRef,
  viewContextLabel,
} from './contextRefs';
import { assistantFocusText, assistantNeighbours, focusStaleForSelection } from './context';
import {
  mergeQuotedRange,
  normalizeQuotedRange,
  removeQuotedRange as removeQuotedRangeById,
  toQuotedRanges,
  type QuotedFileRange,
} from './quotedRanges';
import { mergeEventLists, scopeFocus } from './agentEvents';
import { replySnippet } from './composer';
import { clearComposerDraft } from './composerDraft';
import { useComposerDraft } from './useComposerDraft';
import { loadAgentAccess, saveAgentAccess, type AgentAccess } from './access';
import type { AssistantMention } from './askContext';
/** One rendered conversation entry; chips update by turn id, not list position. */
export interface Turn {
  /** Monotonic id; action chips update by turn id, not list position. */
  id: number;
  role: 'user' | 'assistant';
  content: string;
  /** Archive `m<N>` id from the session route, when the server persisted this turn. */
  seq?: number;
  /** Persisted lifecycle; absent on older servers and on local turns. */
  status?: AssistantMessageStatus;
  context?: AssistantContextSummary;
  mentions?: AssistantMention[];
  actions?: ActionChip[];
  /** Engine-reported model for this turn, when captured. */
  model?: string;
  /** Token usage for this turn, when the engine reported it. */
  usage?: AssistantUsage;
  /** Wall time the engine spent on this turn in milliseconds. */
  durationMs?: number;
  /** Non-human author stamp such as `watcher:<id>`, when the server set one. */
  origin?: string;
  /** Durable or projected agent events for this turn's Execution Scope. */
  events?: AgentEventView[];
  /** Events of child scopes, keyed by `s<parent>.<k>`. */
  childScopes?: Record<string, AgentEventView[]>;
  /** True when a viewport image was attached to this user turn. */
  viewport?: boolean;
  /** Message this user turn replies to, with its frozen excerpt. */
  replyTo?: { seq: number; snippet: string };
}
/**
 * The one assistant runtime shared by the drawer and the floating HUD.
 * Both surfaces read and write this object, so history and consent never fork.
 */
export interface AssistantRuntime {
  scope: ScopeDescriptor | null;
  fn: FnRecord | null;
  graph: FnGraph | null;
  neighbours: FnRecord[];
  configured: boolean | null;
  /** Effective assistant runtime reported by the server health probe. */
  agentRuntime: AgentRuntime | null;
  /** Loaded browser-safe AI settings, including the saved model/thinking/source. */
  aiSettings: AiSettings | null;
  /** Agent catalog with models and thinking variants for the composer picker. */
  catalog: AgentCatalogResponse | null;
  /** Persists a model + thinking choice immediately through PUT /api/ai/settings. */
  saveModelChoice(model: string, thinking: string, source?: string): Promise<void>;
  /** Switches the active saved provider profile and refreshes its model catalog. */
  activateProfile(profileId: string, model?: string): Promise<void>;
  /** Durable assistant session id, once the archive route or an ask returns it. */
  sessionId: string | null;
  turns: Turn[];
  /** Durable human prompts waiting in the session inbox. */
  pending: SessionPendingInput[];
  /** Promotes one queued prompt to steer delivery. */
  steerPending(id: string): Promise<void>;
  /** Removes one pending prompt without calling the model. */
  removePending(id: string): Promise<void>;
  question: string;
  setQuestion(value: string): void;
  mode: 'plan' | 'build';
  setMode(value: 'plan' | 'build'): void;
  access: AgentAccess;
  setAccess(value: AgentAccess): void;
  /** Resolves a suspended permission request inside one scope. */
  replyPermission(
    scopeId: string,
    callId: string,
    reply: 'once' | 'always' | 'reject',
    feedback?: string
  ): Promise<void>;
  mentions: AssistantMention[];
  addMention(mention: AssistantMention): void;
  removeMention(id: string): void;
  include: string[];
  toggleNeighbour(id: string): void;
  busy: boolean;
  error: string | null;
  vision: boolean;
  attachViewport: boolean;
  setAttachViewport(value: boolean): void;
  voicePlugin: VoicePlugin | null;
  listening: boolean;
  toggleVoice(): void;
  autoSpeak: boolean;
  setAutoSpeak(value: boolean): void;
  blueprint: BlueprintCheckResult | null;
  checking: boolean;
  blueprintError: string | null;
  applyingFix: string | null;
  findings: BlueprintFinding[];
  severityCounts: Record<BlueprintSeverity, number>;
  ask(text: string): Promise<void>;
  /** Aborts the in-flight answer and returns the composer to idle. */
  stop(): void;
  runBlueprintCheck(): Promise<void>;
  applyFinding(finding: BlueprintFinding): Promise<void>;
  /** Internal five-check Blueprint inspection shown by the strip and modal. */
  inspection: BlueprintInspection | null;
  /** True while the inspect request is in flight (Re-check). */
  inspecting: boolean;
  /** True while a fix batch is being applied; blocks modal dismissal. */
  fixingIssues: boolean;
  /** True while annotation notes are being created; blocks modal dismissal. */
  annotatingIssues: boolean;
  /** Last inspect/fix/annotation error, if any. */
  inspectionError: string | null;
  /** Issue ids hidden for this session by Dismiss on info rows. */
  dismissedIssues: ReadonlySet<string>;
  /** Runs (or re-runs) the five deterministic checks; never throws. */
  runInspection(): Promise<BlueprintInspection | null>;
  /** Applies selected auto-fixable issues server-side, then rescans. */
  fixInspectionIssues(issueIds: string[]): Promise<BlueprintInspectFixResult>;
  /** Creates durable agent-authored annotation notes for selected review issues. */
  annotateInspectionIssues(issueIds: string[]): Promise<BlueprintInspectAnnotateResult>;
  /** Hides one info issue for this modal session; never mutates stored state. */
  dismissIssue(issueId: string): void;
  /** Persists the tool mode and lets the server respawn the sidecar on mismatch. */
  saveToolMode(mode: ToolMode): Promise<void>;
  /** Clear Working Focus: keeps SQLite history, empties the working view. */
  clearWorkingFocus(): Promise<void>;
  /** Selects a terminal session from a chip result; never focuses the xterm. */
  showTerminal(sessionId: string): void;
  /** Last target the agent isolated with `workspace.setFocus`. */
  agentFocus: AgentFocus | null;
  /** Clears the composer focus chip without touching the canvas selection. */
  clearAgentFocus(): void;
  /** Explicit object context chips attached by @ mentions or slash commands. */
  contextRefs: ContextRef[];
  /** Automatic target from canvas selection/view; null when none. */
  autoContextRef: ContextRef | null;
  /** Searchable candidates for the @ picker. */
  contextCandidates: ContextCandidate[];
  /** Context relevant to the current canvas focus/view; empty query shows only these. */
  focusCandidates: ContextCandidate[];
  /** Attach one target; false when the 4-target limit or dedupe rejects it. */
  addContextRef(ref: ContextRef): boolean;
  /** Remove one explicit context target by its `kind:id` key. */
  removeContextRef(key: string): void;
  /** Clear every explicit target (slash /clear). */
  clearContextRefs(): void;
  /** Suppress the automatic selection/view target for this selection. */
  dismissAutoContext(): void;
  /** Focus or open one target through the App selection callbacks. */
  focusContextRef(ref: ContextRef): void;
  /** Run a local slash command (`plan`, `build`, `goal`, `skill`, `clear`, `clear-focus`). */
  runSlashCommand(command: string): void;
  /** Quoted editor file ranges shared by the docked composer and Live Operator. */
  quotedRanges: QuotedFileRange[];
  /** Attaches one selected file range, replacing the same path/line chip. */
  addQuotedRange(range: QuotedFileRange): boolean;
  /** Removes one quoted range chip by its stable id. */
  removeQuotedRange(id: string): void;
  /** Message the next question replies to, when the user clicked Reply. */
  replyTo: { seq: number; content: string } | null;
  /** Sets or clears the reply target shown above the composer. */
  setReplyTo(value: { seq: number; content: string } | null): void;
}
export interface AssistantProviderProps {
  scope: ScopeDescriptor | null;
  /** The focused function; null on a data-only project where only the audit runs. */
  fn: FnRecord | null;
  graph: FnGraph | null;
  /** Bumped when AI settings are saved, so capability is re-checked. */
  aiRevision?: number;
  /** Hands the latest workspace findings to App so the canvas can badge cards. */
  onFindingsChange?: (findings: BlueprintFinding[]) => void;
  /** Opens the terminal panel on one session; explicit user click only. */
  onShowTerminal?: (sessionId: string) => void;
  /** Reveals the full assistant drawer when an annotation is sent to it. */
  onOpenAssistant?: () => void;
  /** Reveals the operator (when enabled) or assistant for an attached quote. */
  onRevealQuote?: () => void;
  /** Compact description of the active screen attached to every ask. */
  screenSnapshot?: ScreenSnapshot | null;
  /** Compact surface header describing scope, view, selection and open drawer. */
  contextHeader?: ActiveContextHeader | null;
  /** Current canvas view used for automatic context targets. */
  view?: ViewId;
  /** Primary canvas selection used for automatic context targets. */
  selection?: CanvasSelection;
  /** Project schemas available to the @ picker. */
  schemas?: SchemaRecord[];
  /** Project drafts available to the @ picker. */
  drafts?: DraftFnRecord[];
  /** Focuses a mentioned object on the canvas (or opens its workspace). */
  onFocusContextRef?: (ref: ContextRef) => void;
  /** Auto-speak preference owned by App so both surfaces share one value. */
  autoSpeak: boolean;
  onAutoSpeakChange(value: boolean): void;
  children: React.ReactNode;
}
const MAX_INCLUDED = 3;
const AssistantContext = createContext<AssistantRuntime | null>(null);
/**
 * Owns the drawer's conversation, composer and capability probes once, so the
 * dock and the HUD cannot start two ask loops or disagree about pending chips.
 */
export function AssistantProvider({
  scope,
  fn,
  graph,
  aiRevision = 0,
  onFindingsChange,
  onShowTerminal,
  onOpenAssistant,
  onRevealQuote,
  screenSnapshot,
  contextHeader,
  view,
  selection,
  schemas = [],
  drafts = [],
  onFocusContextRef,
  autoSpeak,
  onAutoSpeakChange,
  children,
}: AssistantProviderProps) {
  const workbenchActiveNote = useSyncExternalStore(subscribeWorkbenchContext, workbenchContextNote, workbenchContextNote);
  const [configured, setConfigured] = useState<boolean | null>(null);
  const [agentRuntime, setAgentRuntime] = useState<AgentRuntime | null>(null);
  const [aiSettings, setAiSettings] = useState<AiSettings | null>(null);
  const [catalog, setCatalog] = useState<AgentCatalogResponse | null>(null);
  const [sessionId, setSessionId] = useState<string | null>(null);
  const [turns, setTurns] = useState<Turn[]>([]);
  const [pending, setPending] = useState<SessionPendingInput[]>([]);
  const [question, setQuestion] = useState('');
  const [mode, setMode] = useState<'plan' | 'build'>('build');
  const [access, setAccessState] = useState<AgentAccess>('full');
  const [mentions, setMentions] = useState<AssistantMention[]>([]);
  const [include, setInclude] = useState<string[]>([]);
  const [contextRefs, setContextRefs] = useState<ContextRef[]>([]);
  const [quotedRanges, setQuotedRanges] = useState<QuotedFileRange[]>([]);
  const [contextGoals, setContextGoals] = useState<GoalRecord[]>([]);
  const [contextActiveGoalId, setContextActiveGoalId] = useState<string | null>(null);
  const [contextSkills, setContextSkills] = useState<SkillRecord[]>([]);
  const [contextActiveSkillId, setContextActiveSkillId] = useState('builtin-default');
  const [contextTypes, setContextTypes] = useState<TypeDefinition[]>([]);
  const [contextAnnotations, setContextAnnotations] = useState<Annotation[]>([]);
  const [contextAnnotationCounts, setContextAnnotationCounts] = useState<AnnotationCounts>({
    open: 0,
    stale: 0,
    inProgress: 0,
    resolved: 0,
    dismissed: 0,
    active: 0,
  });
  const [contextLibraryRevision, setContextLibraryRevision] = useState(0);
  const [dismissedAutoKey, setDismissedAutoKey] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  /** Main-window busy flag mirrored into the detached assistant window. */
  const [remoteBusy, setRemoteBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [blueprint, setBlueprint] = useState<BlueprintCheckResult | null>(null);
  const [checking, setChecking] = useState(false);
  const [applyingFix, setApplyingFix] = useState<string | null>(null);
  const [blueprintError, setBlueprintError] = useState<string | null>(null);
  const [inspection, setInspection] = useState<BlueprintInspection | null>(null);
  const [inspecting, setInspecting] = useState(false);
  const [fixingIssues, setFixingIssues] = useState(false);
  const [annotatingIssues, setAnnotatingIssues] = useState(false);
  const [inspectionError, setInspectionError] = useState<string | null>(null);
  const [dismissedIssues, setDismissedIssues] = useState<ReadonlySet<string>>(
    () => new Set()
  );
  const inspectRef = useRef<AbortController | null>(null);
  const inspectionRef = useRef<BlueprintInspection | null>(null);
  const requestRef = useRef<AbortController | null>(null);
  /** Scope whose ask is currently in flight, so a stop can cancel it server-side. */
  const askScopeRef = useRef<ScopeDescriptor | null>(null);
  /** Durable turn id from the ask response or first live SSE frame, for targeted Stop. */
  const activeTurnId = useRef<string | null>(null);
  const checkRef = useRef<AbortController | null>(null);
  const turnSeq = useRef(0);
  /** Bumped on every ask/reset so a slow hydration cannot overwrite newer turns. */
  const askGeneration = useRef(0);
  /** Events received before the assistant turn exists, keyed by `s<seq>`. */
  const liveEvents = useRef<Map<string, AgentEventView[]>>(new Map());
  /** Turns created from live events, keyed by `s<seq>`, so they update in place. */
  const liveTurnIds = useRef<Map<string, number>>(new Map());
  const [vision, setVision] = useState(false);
  const [attachViewport, setAttachViewportState] = useState(false);
  const [voicePlugin, setVoicePlugin] = useState<VoicePlugin | null>(null);
  const [listening, setListening] = useState(false);
  const [agentFocus, setAgentFocus] = useState<AgentFocus | null>(null);
  const [replyTo, setReplyToState] = useState<{ seq: number; content: string } | null>(null);
  const findings = useMemo(
    () => (blueprint ? sortFindings(blueprint.findings) : []),
    [blueprint]
  );
  const severityCounts = useMemo(() => {
    const counts: Record<BlueprintSeverity, number> = { error: 0, warning: 0, info: 0 };
    for (const finding of blueprint?.findings ?? []) counts[finding.severity] += 1;
    return counts;
  }, [blueprint]);
  const neighbours = useMemo(
    () => (fn && graph ? assistantNeighbours(graph, fn) : []),
    [graph, fn]
  );
  // The compatibility lane starts on `default` and resolves to the scanned scope
  // id for the same project. Only a different project root is a new conversation.
  const projectKey = scope ? scope.rootDir || scope.id : '';
  const turnsRef = useRef<Turn[]>([]);
  const projectKeyRef = useRef(projectKey);
  projectKeyRef.current = projectKey;
  useEffect(() => {
    turnsRef.current = turns;
  }, [turns]);
  /** Re-reads one scope's durable events, merging them over any live SSE buffer. */
  const refreshScopeEvents = useCallback(
    async (scopeId: string, signal?: AbortSignal) => {
      if (!scope || scope.compatibility) return;
      try {
        const persisted = await fetchScopeEvents(scope, scopeId, signal);
        const childScopes = await fetchChildScopes(scope, persisted.events, signal);
        const merged = mergeEventLists(liveEvents.current.get(scopeId) ?? [], persisted.events);
        liveEvents.current.set(scopeId, merged);
        setTurns((previous) =>
          previous.map((turn) =>
            typeof turn.seq === 'number' && `s${turn.seq}` === scopeId
              ? {
                  ...turn,
                  events: merged,
                  ...(Object.keys(childScopes).length ? { childScopes } : {}),
                }
              : turn
          )
        );
      } catch {
        // An older server or a transient failure keeps the live buffer visible.
      }
    },
    [scope]
  );
  /** Refetches known scopes, and optionally discovers a new assistant scope. */
  const refreshKnownScopes = useCallback(
    async (discover = false) => {
      if (!scope || scope.compatibility) return;
      const ids = new Set<string>();
      for (const id of liveEvents.current.keys()) {
        if (/^s\d+$/.test(id)) ids.add(id);
      }
      for (const turn of turnsRef.current) {
        if (turn.role === 'assistant' && typeof turn.seq === 'number') ids.add(`s${turn.seq}`);
      }
      if (discover) {
        try {
          const session = await fetchAssistantSession(scope);
          setPending(session.pending ?? []);
          const hydrated = hydrateConversation(session);
          const localAssistantSeqs = new Set(
            turnsRef.current
              .filter(
                (turn) => turn.role === 'assistant' && typeof turn.seq === 'number'
              )
              .map((turn) => turn.seq as number)
          );
          for (const turn of hydrated.turns) {
            if (
              turn.role === 'assistant' &&
              typeof turn.seq === 'number' &&
              !localAssistantSeqs.has(turn.seq)
            ) {
              ids.add(`s${turn.seq}`);
            }
          }
          setTurns((previous) => {
            const merged = mergeArchivedTurns(
              previous,
              hydrated.turns,
              () => ++turnSeq.current
            );
            for (const turn of merged) {
              if (turn.role === 'assistant' && typeof turn.seq === 'number') {
                liveTurnIds.current.set(`s${turn.seq}`, turn.id);
              }
            }
            return merged;
          });
        } catch {
          // An older server has no session route; SSE and the post-ask fetch remain.
        }
      }
      await Promise.all([...ids].map((id) => refreshScopeEvents(id)));
    },
    [scope, refreshScopeEvents]
  );
  const refreshKnownScopesRef = useRef(refreshKnownScopes);
  useEffect(() => {
    refreshKnownScopesRef.current = refreshKnownScopes;
  }, [refreshKnownScopes]);
  /** Replaces local/streaming placeholders with the durable archive after Stop/error. */
  const rehydrateSession = useCallback(async (target: ScopeDescriptor, generation: number) => {
    if (target.compatibility) return;
    let hydrated: HydratedScopeSession | null = null;
    let settled = false;
    for (let attempt = 0; attempt < 12; attempt += 1) {
      try {
        hydrated = await fetchHydratedSession(target);
      } catch {
        return;
      }
      if (askGeneration.current !== generation) return;
      const stillStreaming = hydrated.turns.some(
        (turn) => turn.role === 'assistant' && turn.status === 'streaming'
      );
      if (!stillStreaming) {
        settled = true;
        break;
      }
      await new Promise<void>((resolve) => {
        window.setTimeout(resolve, 150);
      });
      if (askGeneration.current !== generation) return;
    }
    // A slow cancel must not replace the visible live output with an empty
    // streaming archive row; the eventual ScopeSealed refresh reconciles it.
    if (!hydrated || !settled || askGeneration.current !== generation) return;
    if (projectKeyRef.current !== (target.rootDir || target.id)) return;
    setSessionId(hydrated.sessionId);
    setTurns(hydrated.turns);
    setPending(hydrated.pending);
    let hydratedFocus: AgentFocus | null = null;
    for (const turn of hydrated.turns) {
      for (const event of turn.events ?? []) {
        if (event.kind === 'FocusChanged') hydratedFocus = scopeFocus([event]);
      }
    }
    setAgentFocus(hydratedFocus);
    turnSeq.current = Math.max(turnSeq.current, hydrated.nextId);
  }, []);
  /** Refetches every primary scope the drawer knows about. */

  // Access level is per project session; full is the documented default.
  useEffect(() => {
    setAccessState(loadAgentAccess(projectKey));
  }, [projectKey]);

  const setAccess = useCallback(
    (value: AgentAccess) => {
      setAccessState(value);
      saveAgentAccess(projectKey, value);
    },
    [projectKey]
  );

  /**
   * Ends the current ask for real. Aborting the fetch only frees this tab; the
   * server owns the turn, so it is cancelled through its own route as well.
   */
  const cancelActiveTurn = useCallback((override?: ScopeDescriptor | null) => {
    const controller = requestRef.current;
    const active = askScopeRef.current ?? override ?? null;
    const turnId = activeTurnId.current;
    requestRef.current = null;
    askScopeRef.current = null;
    activeTurnId.current = null;
    controller?.abort();
    askGeneration.current += 1;
    const generation = askGeneration.current;
    if (active) {
      const cancel = turnId
        ? cancelAssistantTurnById(active, turnId)
        : cancelAssistantTurn(active);
      void cancel
        .catch(() => {
          // A failed cancel leaves the turn running; the next stop or delete retries.
        })
        .finally(() => {
          // Replace local `local-*`/streaming placeholders with the durable archive.
          void rehydrateSession(active, generation);
        });
    }
    setBusy(false);
  }, [rehydrateSession]);

  // A different project is a different conversation. A selection change caused
  // by an executed action must not erase the chips that reported it.
  useEffect(() => {
    cancelActiveTurn();
    checkRef.current?.abort();
    // Scope ids (`s2`) repeat per project; never carry another project's live rows.
    liveEvents.current.clear();
    liveTurnIds.current.clear();
    setTurns([]);
    setPending([]);
    setSessionId(null);
    setQuestion('');
    setMentions([]);
    setInclude([]);
    setContextRefs([]);
    setQuotedRanges([]);
    setError(null);
    setBusy(false);
    setRemoteBusy(false);
    setAttachViewportState(false);
    setBlueprint(null);
    setChecking(false);
    setBlueprintError(null);
    setApplyingFix(null);
    inspectionRef.current = null;
    setInspection(null);
    setInspecting(false);
    setFixingIssues(false);
    setAnnotatingIssues(false);
    setInspectionError(null);
    setDismissedIssues(new Set());
    setAgentFocus(null);
    setReplyToState(null);
  }, [projectKey, cancelActiveTurn]);

  useComposerDraft({
    scopeId: scope?.id,
    projectKey,
    value: { question, mode, access, attachViewport, mentions, include, contextRefs, quotedRanges, replyTo },
    setters: { setQuestion, setMode, setAccess: setAccessState, setAttachViewport: setAttachViewportState, setMentions, setInclude, setContextRefs, setQuotedRanges, setReplyTo: setReplyToState },
  });

  // Neighbour chips and an app.focus function expire when the selected function changes.
  useEffect(() => {
    setInclude([]);
    setAgentFocus((current) => (focusStaleForSelection(current, fn?.id) ? null : current));
  }, [fn?.id]);

  // One continuous session per real scanned scope. The legacy compatibility lane
  // has no archive, so it keeps the in-memory path; a store-backed `default` scope
  // does have one and must hydrate.
  useEffect(() => {
    if (!scope || scope.compatibility) return;
    const controller = new AbortController();
    const generation = askGeneration.current;
    fetchHydratedSession(scope, controller.signal)
      .then((hydrated) => {
        if (controller.signal.aborted || askGeneration.current !== generation) return;
        setSessionId(hydrated.sessionId);
        // Hydration is additive so live SSE or main-window snapshot turns survive.
        setTurns((previous) => mergeTurnsByIdentity(previous, hydrated.turns, () => ++turnSeq.current));
        seedLiveEvents(liveEvents.current, hydrated.turns);
        setPending((previous) => mergePendingInputs(previous, hydrated.pending));
        // Focus is part of the trace: replay the last FocusChanged so a reload
        // keeps the composer chip on the target the agent isolated.
        let hydratedFocus: AgentFocus | null = null;
        for (const turn of hydrated.turns) {
          for (const event of turn.events ?? []) {
            if (event.kind === 'FocusChanged') hydratedFocus = scopeFocus([event]);
          }
        }
        setAgentFocus(hydratedFocus);
        turnSeq.current = Math.max(turnSeq.current, hydrated.nextId);
      })
      .catch(() => {
        // An older server has no session route; the drawer keeps its local turns.
      });
    return () => controller.abort();
  }, [projectKey, scope?.id, scope?.compatibility]);

  // Live events are persisted first; this feed only accelerates the drawer. A
  // missing SSE route is harmless: hydration and the post-ask fetch still work.
  useEffect(() => {
    if (!scope || scope.compatibility || (PANEL_WINDOW && PANEL_WINDOW !== 'assistant')) return undefined;
    let source: EventSource;
    try {
      source = new EventSource(assistantScopeStreamUrl(scope));
    } catch {
      return undefined;
    }
    const onEvent = (message: MessageEvent<string>) => {
      try {
        const frame = JSON.parse(message.data) as AgentEventView & {
          scopeId?: string;
          turnId?: string;
        };
        if (String(frame.kind ?? '') === 'InboxChanged') {
          void refreshKnownScopesRef.current(true);
          return;
        }
        const scopeId = typeof frame.scopeId === 'string' ? frame.scopeId : '';
        if (!scopeId) return;
        const event: AgentEventView = {
          seq: Number(frame.seq ?? 0),
          kind: String(frame.kind ?? ''),
          callId: frame.callId ?? null,
          payload:
            typeof frame.payload === 'object' && frame.payload !== null
              ? (frame.payload as Record<string, unknown>)
              : {},
          createdAt: String(frame.createdAt ?? ''),
        };
        const frameTurnId = streamTurnId(frame);
        if (frameTurnId && (event.kind === 'ScopeOpened' || !activeTurnId.current)) {
          activeTurnId.current = frameTurnId;
        }
        const list = appendLiveEvent(liveEvents.current.get(scopeId) ?? [], event);
        liveEvents.current.set(scopeId, list);
        if (event.kind === 'WorkspaceInvalidated') {
          window.dispatchEvent(new CustomEvent('fnscope:workspace-changed', { detail: { paths: Array.isArray(event.payload.paths) ? event.payload.paths.filter((value): value is string => typeof value === 'string') : [] } }));
        }
        if (event.kind === 'ScopeSealed') {
          // The archived turn is durable once the scope sealed; reconcile the
          // placeholder (including watcher-origin user rows) from the session.
          void refreshKnownScopesRef.current(true);
        }
        if (event.kind === 'FocusChanged') {
          const focus = scopeFocus([event]);
          setAgentFocus(focus);
          // App applies the selection on the canvas; the chip is local state.
          window.dispatchEvent(
            new CustomEvent('fnscope:focus-target', {
              detail: focus ?? { kind: 'none' },
            })
          );
        }
        if (event.kind === 'UiCommand') {
          const commandId = String(event.payload.commandId ?? '');
          const action = String(event.payload.action ?? '');
          const params =
            typeof event.payload.params === 'object' && event.payload.params !== null
              ? (event.payload.params as Record<string, unknown>)
              : {};
          if (commandId && action) {
            window.dispatchEvent(
              new CustomEvent('fnscope:app-command', {
                detail: { commandId, action, params },
              })
            );
          }
        }
        setTurns((previous) => {
          const existing = previous.find(
            (turn) => typeof turn.seq === 'number' && `s${turn.seq}` === scopeId
          );
          if (existing) {
            const events = mergeTurnEvents(existing.events, list) ?? [];
            return previous.map((turn) => (turn.id === existing.id ? { ...turn, events } : turn));
          }
          // A primary scope has no turn yet only while its request is running.
          // Render it live so a suspended permission is answerable before the
          // response lands; child scopes (`s2.1`) stay attached to the parent.
          if (!/^s\d+$/.test(scopeId)) return previous;
          const id = ++turnSeq.current;
          liveTurnIds.current.set(scopeId, id);
          return [
            ...previous,
            {
              id,
              role: 'assistant',
              content: '',
              status: 'streaming',
              seq: Number(scopeId.slice(1)),
              events: mergeTurnEvents(undefined, list) ?? [],
            },
          ];
        });
      } catch {
        // A malformed frame is ignored; the persisted route remains authoritative.
      }
    };
    const onGap = () => {
      // The broadcast channel lagged and dropped frames; durable rows fill the gap.
      void refreshKnownScopesRef.current(true);
    };
    const onOpen = () => {
      // Replay any events emitted before this connection existed or while it reconnected.
      void refreshKnownScopesRef.current(true);
    };
    source.addEventListener('agent', onEvent as EventListener);
    source.addEventListener('gap', onGap as EventListener);
    source.addEventListener('open', onOpen as EventListener);
    return () => {
      source.removeEventListener('agent', onEvent as EventListener);
      source.removeEventListener('gap', onGap as EventListener);
      source.removeEventListener('open', onOpen as EventListener);
      source.close();
    };
    // The feed is keyed by project + scope; refetches never tear down EventSource.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [projectKey, scope?.id, scope?.compatibility]);

  // The main window is the conversation authority; a detached assistant window
  // applies its validated snapshots immediately and keeps local live merges.
  const applyWindowSnapshot = useCallback((snapshot: AssistantWindowSnapshot) => {
    if (snapshot.sessionId) setSessionId(snapshot.sessionId);
    setPending(snapshot.pending);
    setRemoteBusy(snapshot.busy);
    setTurns((previous) => mergeTurnsByIdentity(previous, snapshot.turns, () => ++turnSeq.current));
  }, []);
  useAssistantWindowSync({
    panelWindow: PANEL_WINDOW === 'assistant', scopeKey: projectKey, sessionId, turns, pending, busy,
    onApply: applyWindowSnapshot,
  });

  // While a turn is in flight keep syncing durable rows, so an SSE lag or a
  // stalled HTTP response still surfaces every persisted thought and tool call.
  // A watcher-dispatched turn has no local ask, so keep syncing while any
  // assistant turn is still streaming too.
  const hasStreamingTurn = useMemo(
    () => turns.some((turn) => turn.role === 'assistant' && turn.status === 'streaming'),
    [turns]
  );
  useEffect(() => {
    if ((!busy && !hasStreamingTurn) || !scope || scope.compatibility) return undefined;
    const timer = window.setInterval(() => {
      void refreshKnownScopesRef.current(true);
    }, 1500);
    return () => window.clearInterval(timer);
  }, [busy, hasStreamingTurn, scope]);

  // Capability is probed even while both assistant surfaces are closed: the HUD
  // must know whether it can show a setup message or a composer before it opens.
  useEffect(() => {
    const controller = new AbortController();
    fetchHealth(controller.signal)
      .then((health) => {
        setConfigured(health.assistant?.configured ?? null);
        setAgentRuntime(health.assistant?.agentRuntime ?? null);
      })
      .catch(() => {
        // An older server may not report assistant capability; the first ask decides.
      });
    return () => controller.abort();
  }, [aiRevision]);

  // Vision is a server capability; the same settings feed the composer model pills.
  useEffect(() => {
    const controller = new AbortController();
    fetchAiSettings(controller.signal)
      .then((settings) => {
        setAiSettings(settings);
        setVision(settings.vision === true);
      })
      .catch(() => setVision(false));
    return () => controller.abort();
  }, [aiRevision]);

  // The catalog lists models/variants from the active engine for the composer picker.
  useEffect(() => {
    const controller = new AbortController();
    fetchAgentCatalog(controller.signal)
      .then((loaded) => setCatalog(loaded))
      .catch(() => setCatalog(null));
    return () => controller.abort();
  }, [aiRevision]);

  const saveModelChoice = useCallback(
    async (model: string, thinking: string, source?: string) => {
      const current = aiSettings;
      if (!current) throw new Error('AI settings are not loaded yet');
      const saved = await saveAiSettings({
        baseUrl: current.baseUrl,
        model,
        thinking: thinking === 'default' ? '' : thinking,
        modelSource: source ?? (current.modelSource || 'provider'),
        enrichScans: current.enrichScans,
        tokenCeiling: current.tokenCeiling,
        compactionMode: current.compactionMode,
        agentRuntime: current.agentRuntimePreference,
      });
      setAiSettings(saved);
      setVision(saved.vision === true);
      try {
        setCatalog(await fetchAgentCatalog());
      } catch {
        // The choice is already persisted; a stale catalog must not hide it.
        setCatalog((previous) =>
          previous
            ? {
                ...previous,
                current: {
                  model: saved.model,
                  thinking: saved.thinking ?? '',
                  source: saved.modelSource,
                },
              }
            : previous
        );
      }
    },
    [aiSettings]
  );

  const activateProfile = useCallback(async (profileId: string, model?: string) => {
    const saved = await activateProviderProfile(profileId, model ? { model } : {});
    setAiSettings(saved);
    setVision(saved.vision === true);
    try {
      setCatalog(await fetchAgentCatalog());
    } catch {
      // Profile switch already persisted; a stale catalog must not block it.
    }
  }, []);

  /** Saves one tool mode; an env override wins and is reported instead of ignored. */
  const saveToolMode = useCallback(
    async (mode: ToolMode) => {
      const current = aiSettings;
      if (!current) throw new Error('AI settings are not loaded yet');
      if (current.toolModeEnvOverride) {
        throw new Error(
          'FNSCOPE_OPENCODE_TOOL_MODE is overriding the saved tool mode until the server restarts without it.'
        );
      }
      const saved = await saveAiSettings({
        baseUrl: current.baseUrl,
        model: current.model,
        thinking: current.thinking ?? '',
        modelSource: current.modelSource || 'provider',
        enrichScans: current.enrichScans,
        tokenCeiling: current.tokenCeiling,
        compactionMode: current.compactionMode,
        agentRuntime: current.agentRuntimePreference,
        toolMode: mode,
      });
      setAiSettings(saved);
      setVision(saved.vision === true);
      try {
        setCatalog(await fetchAgentCatalog());
      } catch {
        // The mode is saved; a stale catalog must not hide the new setting.
      }
    },
    [aiSettings]
  );

  // Voice is optional: a missing provider resolves to null and renders nothing.
  useEffect(() => {
    const controller = new AbortController();
    let cancelled = false;
    void probeVoiceStatus(controller.signal)
      .then((status) => {
        if (cancelled) return;
        setVoicePlugin(createVoicePlugin(status));
      })
      .catch(() => {
        if (!cancelled) setVoicePlugin(null);
      });
    return () => {
      cancelled = true;
      controller.abort();
    };
  }, [aiRevision]);

  useEffect(() => () => requestRef.current?.abort(), []);

  // Closing the tab or the desktop window must not leave the blocking loop alive.
  useEffect(() => {
    const onPageHide = () => {
      const active = askScopeRef.current;
      if (active) cancelAssistantTurnOnUnload(active);
    };
    window.addEventListener('pagehide', onPageHide);
    return () => window.removeEventListener('pagehide', onPageHide);
  }, []);
  useEffect(() => () => checkRef.current?.abort(), []);
  useEffect(() => () => inspectRef.current?.abort(), []);

  /** Starts one dictation window, or stops the active one. */
  const toggleVoice = useCallback(async () => {
    if (!voicePlugin) return;
    if (listening) {
      voicePlugin.stopListening();
      setListening(false);
      return;
    }
    setListening(true);
    setError(null);
    try {
      await voicePlugin.startListening(
        (text) => {
          const next = text.trim();
          if (next) setQuestion((previous) => (previous ? `${previous} ${next}` : next));
          setListening(false);
        },
        (message) => {
          setError(message);
          setListening(false);
        }
      );
    } catch (caught) {
      setError(caught instanceof Error ? caught.message : String(caught));
      setListening(false);
    }
  }, [listening, voicePlugin]);

  const addMention = useCallback((mention: AssistantMention) => {
    setMentions((previous) => {
      if (previous.some((entry) => entry.id === mention.id)) return previous;
      return [...previous, mention];
    });
  }, []);

  const removeMention = useCallback((id: string) => {
    setMentions((previous) => previous.filter((entry) => entry.id !== id));
  }, []);

  const setAttachViewport = useCallback((value: boolean) => {
    setAttachViewportState(value);
  }, []);

  const setAutoSpeak = useCallback(
    (value: boolean) => {
      onAutoSpeakChange(value);
    },
    [onAutoSpeakChange]
  );

  // Goal, skill, plan, type and annotation names are small picker metadata;
  // failures never block asking. Workspace dialogs announce edits so the picker
  // does not show stale options until reload.
  useEffect(() => {
    const refresh = () => setContextLibraryRevision((value) => value + 1);
    window.addEventListener('fnscope:context-library-changed', refresh);
    return () => window.removeEventListener('fnscope:context-library-changed', refresh);
  }, []);

  useEffect(() => {
    setContextRefs([]);
    setDismissedAutoKey(null);
  }, [scope?.id, scope?.compatibility]);

  useEffect(() => {
    if (!scope || scope.compatibility) {
      setContextGoals([]);
      setContextActiveGoalId(null);
      setContextSkills([]);
      setContextActiveSkillId('builtin-default');
      setContextTypes([]);
      setContextAnnotations([]);
      setContextAnnotationCounts({
        open: 0,
        stale: 0,
        inProgress: 0,
        resolved: 0,
        dismissed: 0,
        active: 0,
      });
      return;
    }
    let cancelled = false;
    void Promise.all([
      fetchGoals(scope),
      fetchSkills(scope),
      fetchTypes(scope),
      fetchAnnotations(scope, 'all'),
    ])
      .then(([goalsResult, skillsResult, typesResult, annotationsResult]) => {
        if (cancelled) return;
        setContextGoals(goalsResult.goals);
        setContextActiveGoalId(goalsResult.state.activeGoalId);
        setContextSkills(skillsResult.skills);
        setContextActiveSkillId(skillsResult.activeSkillId);
        setContextTypes(typesResult);
        setContextAnnotations(annotationsResult.annotations);
        setContextAnnotationCounts(annotationsResult.counts);
      })
      .catch(() => {
        // Picker metadata is optional; the assistant still works without it.
      });
    return () => {
      cancelled = true;
    };
  }, [scope?.id, scope?.compatibility, contextLibraryRevision]);

  const autoContextRef = useMemo<ContextRef | null>(() => {
    if (selection?.kind === 'schema') return { kind: 'schema', id: selection.id };
    if (selection?.kind === 'draft') return { kind: 'draft', id: selection.id };
    if (selection?.kind === 'fn') return { kind: 'function', id: selection.id };
    if (view) return { kind: 'view', id: view };
    if (scope) return { kind: 'project', id: scope.id };
    return null;
  }, [selection?.kind, selection?.id, view, scope?.id]);
  const autoContextKey = autoContextRef ? contextRefKey(autoContextRef) : '';
  const activeAutoContextRef =
    autoContextRef && !workbenchActiveNote && dismissedAutoKey !== autoContextKey ? autoContextRef : null;
  useEffect(() => {
    setDismissedAutoKey(null);
  }, [autoContextKey]);

  const contextCandidates = useMemo<ContextCandidate[]>(() => {
    const out: ContextCandidate[] = [];
    if (scope) {
      out.push({
        kind: 'project',
        id: scope.id,
        label: `Project · ${scope.label || scope.id}`,
        detail: 'Whole project overview',
        group: 'In this view',
      });
    }
    if (view) {
      out.push({
        kind: 'view',
        id: view,
        label: viewContextLabel(view),
        detail: 'Current canvas view',
        group: 'In this view',
      });
    }
    for (const schema of schemas) {
      out.push({
        kind: 'schema',
        id: schema.id,
        label: schema.name,
        detail: `Schema · ${schema.fields.length} field${schema.fields.length === 1 ? '' : 's'}`,
        group: 'Schemas',
      });
    }
    for (const definition of contextTypes) {
      const linkedSchema = schemas.find(
        (schema) => typeKey(schema.name) === typeKey(definition.name)
      );
      out.push({
        kind: 'type',
        id: definition.id,
        label: definition.name,
        detail: `Type / Model · ${definition.kind}${linkedSchema ? ` · links Schema ${linkedSchema.name}` : ''}`,
        group: 'Types / Models',
      });
    }
    for (const draft of drafts) {
      out.push({
        kind: 'draft',
        id: draft.id,
        label: draft.name,
        detail: `Draft ${draft.kind} · ${draft.steps.length} step${draft.steps.length === 1 ? '' : 's'}`,
        group: 'Drafts',
      });
    }
    const fileCounts = new Map<string, number>();
    for (const fn of graph?.functions ?? []) {
      out.push({
        kind: 'function',
        id: fn.id,
        label: `${fn.name}()`,
        detail: `${fn.filePath}:${fn.line}`,
        group: 'Functions',
      });
      if (fn.filePath) fileCounts.set(fn.filePath, (fileCounts.get(fn.filePath) ?? 0) + 1);
    }
    for (const [path, count] of fileCounts) {
      out.push({
        kind: 'file',
        id: path,
        label: path.split('/').pop() || path,
        detail: `${path} · ${count} function${count === 1 ? '' : 's'}`,
        group: 'Files',
      });
    }
    const activeAnnotations = contextAnnotations.filter(isActiveAnnotation);
    if (contextAnnotationCounts.active > 0) {
      out.push({
        kind: 'annotation',
        id: 'all',
        label: 'annotation',
        detail: `All open annotations · ${contextAnnotationCounts.open} open, ${contextAnnotationCounts.stale} stale${contextAnnotationCounts.inProgress > 0 ? `, ${contextAnnotationCounts.inProgress} in progress` : ''}`,
        group: 'Annotations',
      });
      for (const annotation of activeAnnotations) {
        out.push({
          kind: 'annotation',
          id: annotation.id,
          label: annotation.title,
          detail: `Annotation · ${annotation.status} · ${annotation.targetKind}:${annotation.targetId}`,
          group: 'Annotations',
        });
      }
    }
    for (const goal of contextGoals) {
      out.push({
        kind: 'goal',
        id: goal.id,
        label: goal.title,
        detail: `Goal · revision ${goal.revision}${goal.id === contextActiveGoalId ? ' · active' : ''}`,
        group: 'Goal & skills',
      });
    }
    for (const skill of contextSkills) {
      out.push({
        kind: 'skill',
        id: skill.id,
        label: skill.name,
        detail: `Skill · ${skill.description || (skill.builtin ? 'built-in' : 'custom')}`,
        group: 'Goal & skills',
      });
    }
    return out;
  }, [
    scope,
    view,
    schemas,
    drafts,
    graph,
    contextGoals,
    contextActiveGoalId,
    contextSkills,
    contextTypes,
    contextAnnotations,
    contextAnnotationCounts,
  ]);

  const focusCandidates = useMemo<ContextCandidate[]>(() => {
    const byKey = new Map(contextCandidates.map((entry) => [`${entry.kind}:${entry.id}`, entry]));
    const picked: ContextCandidate[] = [];
    const seen = new Set<string>();
    const add = (kind: ContextCandidate['kind'], id: string | undefined) => {
      if (!id) return;
      const key = `${kind}:${id}`;
      if (seen.has(key)) return;
      const candidate = byKey.get(key);
      if (!candidate) return;
      seen.add(key);
      picked.push({ ...candidate, group: 'In this view' });
    };
    const edgeTarget = (edge: DraftFnRecord['edges'][number]) => {
      const kind = edge.targetKind ?? 'schema';
      const id =
        edge.targetId ??
        (kind === 'draft' ? edge.targetDraftId : edge.targetSchemaId) ??
        '';
      return { kind, id };
    };
    if (selection?.kind === 'schema') {
      const schema = schemas.find((entry) => entry.id === selection.id);
      add('schema', selection.id);
      if (schema) {
        const linkedType = contextTypes.find(
          (entry) => typeKey(entry.name) === typeKey(schema.name)
        );
        if (linkedType) add('type', linkedType.id);
        for (const relation of schema.relations ?? []) add('schema', relation.targetSchemaId);
        for (const other of schemas) {
          if ((other.relations ?? []).some((relation) => relation.targetSchemaId === schema.id)) {
            add('schema', other.id);
          }
        }
        for (const draft of drafts) {
          if (
            draft.edges.some((edge) => {
              const target = edgeTarget(edge);
              return target.kind === 'schema' && target.id === schema.id;
            })
          ) {
            add('draft', draft.id);
          }
        }
      }
    } else if (selection?.kind === 'draft') {
      const draft = drafts.find((entry) => entry.id === selection.id);
      add('draft', selection.id);
      if (draft) {
        for (const edge of draft.edges) {
          const target = edgeTarget(edge);
          if (target.kind === 'schema' || target.kind === 'draft') add(target.kind, target.id);
        }
      }
    } else if (selection?.kind === 'fn') {
      const focused = graph?.functions.find((entry) => entry.id === selection.id);
      add('function', selection.id);
      if (focused) {
        add('file', focused.filePath);
        for (const caller of focused.calledBy ?? []) add('function', caller.fnId ?? undefined);
        for (const step of focused.steps ?? []) {
          if (step.callsFnId) add('function', step.callsFnId);
        }
      }
    } else if (view === 'node') {
      for (const schema of schemas) add('schema', schema.id);
      for (const definition of contextTypes) add('type', definition.id);
      for (const draft of drafts) add('draft', draft.id);
    } else if (view === 'map') {
      for (const entry of graph?.functions ?? []) add('function', entry.id);
    }
    const focusKind =
      selection?.kind === 'fn' ? 'function' : selection?.kind ?? null;
    if (focusKind && selection) {
      for (const annotation of contextAnnotations) {
        if (annotation.targetKind === focusKind && annotation.targetId === selection.id) {
          add('annotation', annotation.id);
        }
      }
    }
    // The current view and project frame the focus; explicit selection stays first.
    if (view) add('view', view);
    if (scope) add('project', scope.id);
    return picked;
  }, [
    contextCandidates,
    contextTypes,
    contextAnnotations,
    selection,
    schemas,
    drafts,
    graph,
    view,
    scope,
  ]);

  const addContextRef = useCallback(
    (ref: ContextRef): boolean => {
      const next = mergeContextRefs(contextRefs, ref);
      if (next === contextRefs) {
        if (!contextRefs.some((entry) => contextRefKey(entry) === contextRefKey(ref))) {
          setError('Up to 4 context targets are allowed per prompt.');
        }
        return false;
      }
      setContextRefs(next);
      setInclude([]); // an explicit target replaces the function base include applies to
      setError(null);
      return true;
    },
    [contextRefs]
  );

  // "Send to assistant" attaches an annotation context chip and fills the
  // review prompt; it never auto-sends a turn.
  useEffect(() => {
    const onSend = (event: Event) => {
      const detail = (event as CustomEvent<{ ref?: ContextRef; prompt?: string }>).detail;
      if (!detail?.ref) return;
      addContextRef(detail.ref);
      if (detail.prompt) setQuestion(detail.prompt);
      onOpenAssistant?.();
    };
    window.addEventListener('fnscope:annotation-to-assistant', onSend);
    return () => window.removeEventListener('fnscope:annotation-to-assistant', onSend);
  }, [addContextRef, onOpenAssistant]);

  const removeContextRefByKey = useCallback((key: string) => {
    setContextRefs((previous) => removeContextRef(previous, key));
  }, []);

  const clearContextRefs = useCallback(() => setContextRefs([]), []);

  const attachQuotedRange = useCallback(
    (range: QuotedFileRange, share: boolean): boolean => {
      const normalized = normalizeQuotedRange(range);
      if (!normalized) return false;
      setQuotedRanges((previous) => mergeQuotedRange(previous, normalized));
      setError(null);
      if (share) { broadcastWorkspaceMessage({ type: 'quote-range', range: normalized }); onRevealQuote?.(); }
      return true;
    },
    [onRevealQuote]
  );

  const addQuotedRange = useCallback(
    (range: QuotedFileRange): boolean => attachQuotedRange(range, true),
    [attachQuotedRange]
  );

  const removeQuotedRange = useCallback((id: string) => {
    setQuotedRanges((previous) => removeQuotedRangeById(previous, id));
  }, []);

  // Cross-window quote delivery lands here after the workspace sync listener.
  useEffect(() => {
    const onQuote = (event: Event) => {
      const detail = (event as CustomEvent<unknown>).detail;
      const normalized = normalizeQuotedRange(detail);
      if (normalized) attachQuotedRange(normalized, false);
    };
    window.addEventListener('fnscope:quote-range', onQuote);
    return () => window.removeEventListener('fnscope:quote-range', onQuote);
  }, [attachQuotedRange]);

  const dismissAutoContext = useCallback(() => {
    if (autoContextKey) setDismissedAutoKey(autoContextKey);
  }, [autoContextKey]);

  const focusContextRef = useCallback(
    (ref: ContextRef) => {
      setDismissedAutoKey(null);
      onFocusContextRef?.(ref);
    },
    [onFocusContextRef]
  );

  const runSlashCommand = useCallback(
    (raw: string) => {
      const command = raw.trim().toLowerCase().replace(/^\//, '');
      switch (command) {
        case 'plan':
          setMode('plan');
          break;
        case 'build':
          setMode('build');
          break;
        case 'clear':
          setContextRefs([]);
          break;
        case 'clear-focus':
          setAgentFocus(null);
          if (autoContextKey) setDismissedAutoKey(autoContextKey);
          break;
        case 'goal': {
          const goal =
            contextGoals.find((entry) => entry.id === contextActiveGoalId) ??
            contextGoals[0] ??
            null;
          if (!goal) {
            setError('No project goal yet; open Goal workspace to add one.');
            break;
          }
          addContextRef({ kind: 'goal', id: goal.id });
          break;
        }
        case 'skill': {
          const skill =
            contextSkills.find((entry) => entry.id === contextActiveSkillId) ??
            contextSkills[0] ??
            null;
          if (!skill) {
            setError('No project skill is available.');
            break;
          }
          addContextRef({ kind: 'skill', id: skill.id });
          break;
        }
        default:
          setError(`Unknown slash command: /${command}`);
      }
    },
    [
      autoContextKey,
      contextGoals,
      contextActiveGoalId,
      contextSkills,
      contextActiveSkillId,
      addContextRef,
    ]
  );

  const ask = useCallback(
    async (text: string) => {
      const trimmed = text.trim();
      if (!trimmed || configured === false || !scope) return;
      const workbenchNote = workbenchContextNote();
      const activeMentions = mentions;
      const activeQuotes = quotedRanges;
      const activeInclude = include;
      const requestQuotes = toQuotedRanges(activeQuotes);
      const focus = workbenchNote ? '' : assistantFocusText(activeMentions, agentFocus, screenSnapshot);
      const explicitRefs = contextRefs;
      const autoRef = workbenchNote ? null : activeAutoContextRef;
      let requestFnId = fn?.id ?? '';
      let requestContextRefs: ContextRef[] = [];
      if (explicitRefs.length) {
        requestContextRefs = explicitRefs;
        requestFnId = '';
      } else if (autoRef) {
        if (autoRef.kind === 'function' && fn && autoRef.id === fn.id) {
          requestContextRefs = [];
        } else {
          requestContextRefs = [autoRef];
          requestFnId = '';
        }
      } else {
        requestFnId = '';
        requestContextRefs = scope ? [{ kind: 'project', id: scope.id }] : [];
      }
      const note = workbenchNote ? '' : contextNote(contextHeader ?? null);
      // Only `trimmed` is archived and rendered; the focus/context blocks ride in
      // the hidden prompt tail, so a saved user bubble can never contain context JSON.
      const serverQuestion = trimmed;
      const reply = replyTo;
      let image: string | undefined;
      if (shouldAttachViewport({ vision, requested: attachViewport, question: trimmed })) {
        try {
          image = (await captureViewport('auto')).data;
        } catch (caught) {
          setError(caught instanceof Error ? caught.message : String(caught));
          return;
        }
      }
      setAttachViewportState(false);
      const history: AssistantMessage[] = turns
        .slice(-12)
        .map((turn) => ({
          role: turn.role,
          // Legacy archived turns may still carry a context block; strip it so it is
          // never replayed to the model as if the user had typed it.
          content: turn.role === 'user' ? stripActiveContext(turn.content) : turn.content,
        }));
      const terminalDigest = await activeTerminalDigest();
      const requestPayload = {
        fnId: requestFnId,
        question: serverQuestion,
        history,
        include,
        ...(requestContextRefs.length ? { contextRefs: requestContextRefs } : {}),
        ...(requestQuotes.length ? { quotedRanges: requestQuotes } : {}),
        ...(focus ? { focus } : {}),
        ...(note ? { activeContext: note } : {}),
        ...(workbenchNote ? { workbenchContext: workbenchNote } : {}),
        agentLoop: true,
        mode,
        access,
        ...(image ? { image } : {}),
        ...(terminalDigest ? { terminalDigest } : {}),
        ...(reply ? { replyToSeq: reply.seq } : {}),
        ...(reply ? { replySnippet: replySnippet(reply.content, 400) } : {}),
        ...(screenSnapshot && !workbenchNote ? { screenSnapshot } : {}),
      };
      if (busy || hasStreamingTurn || remoteBusy) {
        setQuestion('');
        setMentions([]);
        setInclude([]);
        setContextRefs([]);
        setQuotedRanges([]);
        setReplyToState(null);
        setError(null);
        try {
          const admitted = await enqueueAssistantMessage(scope, requestPayload, 'queue');
          clearComposerDraft(scope.id);
          if (admitted.sessionId) setSessionId(admitted.sessionId);
          setPending((previous) => {
            const next = previous.filter((item) => item.id !== admitted.pending.id);
            next.push(admitted.pending);
            next.sort((left, right) => left.seq - right.seq);
            return next;
          });
        } catch (caught) {
          setQuestion((current) => (current.trim() ? current : trimmed));
          setInclude((current) => (current.length ? current : activeInclude));
          setContextRefs((current) => (current.length ? current : explicitRefs));
          setQuotedRanges((current) => (current.length ? current : activeQuotes));
          setError(caught instanceof Error ? caught.message : String(caught));
        }
        return;
      }
      requestRef.current?.abort();
      const controller = new AbortController();
      requestRef.current = controller;
      askScopeRef.current = scope;
      activeTurnId.current = null;
      askGeneration.current += 1;
      const generation = askGeneration.current;

      const userTurnId = ++turnSeq.current;
      setTurns((previous) => [
        ...previous,
        {
          id: userTurnId,
          role: 'user',
          content: trimmed,
          mentions: activeMentions,
          ...(reply
            ? { replyTo: { seq: reply.seq, snippet: replySnippet(reply.content, 400) } }
            : {}),
          ...(image ? { viewport: true } : {}),
        },
      ]);
      setQuestion('');
      setMentions([]);
      setInclude([]);
      setContextRefs([]);
      setQuotedRanges([]);
      setReplyToState(null);
      clearComposerDraft(scope.id);
      setBusy(true);
      setError(null);
      // Sending a turn with annotation context marks those annotations as being
      // worked on immediately (the server repeats this guard when the turn is
      // accepted, and only open/stale items move).
      const annotationRefs = requestContextRefs.filter((ref) => ref.kind === 'annotation');
      if (annotationRefs.length) {
        void (async () => {
          const ids = new Set<string>();
          try {
            for (const ref of annotationRefs) {
              if (ref.id === 'all') {
                const active = await fetchAnnotations(scope, 'active');
                for (const item of active.annotations) {
                  if (item.status === 'open' || item.status === 'stale') ids.add(item.id);
                }
              } else if (ref.id) {
                ids.add(ref.id);
              }
            }
            await Promise.all(
              [...ids].map((id) =>
                markAnnotationInProgress(scope, id).catch(() => undefined)
              )
            );
            if (ids.size) {
              window.dispatchEvent(new CustomEvent('fnscope:context-library-changed'));
            }
          } catch {
            // Status metadata is best-effort; the turn itself must continue.
          }
        })();
      }
      const knownScopesBefore = new Set(liveEvents.current.keys());
      let assistantSeq: number | undefined;
      let failedResponse = false;
      try {
        const response = await askAssistant(scope, requestPayload, controller.signal);
        if (controller.signal.aborted) return;
        const responseTurn = responseTurnId(response);
        if (responseTurn) activeTurnId.current = responseTurn;
        if (response.sessionId) setSessionId(response.sessionId);
        const userSeq = typeof response.userSeq === 'number' ? response.userSeq : undefined;
        assistantSeq =
          typeof response.assistantSeq === 'number' ? response.assistantSeq : undefined;
        const assistantStatus = response.assistantStatus;
        if (response.ok && response.answer) {
          const chips = hydrateActionChips(response.actions);
          const liveKey = assistantSeq ? `s${assistantSeq}` : '';
          const liveId = liveKey ? liveTurnIds.current.get(liveKey) : undefined;
          if (liveKey) liveTurnIds.current.delete(liveKey);
          const assistantTurnId = liveId ?? ++turnSeq.current;
          const buffered = assistantSeq ? liveEvents.current.get(`s${assistantSeq}`) : undefined;
          setTurns((previous) => {
            const withUser = userSeq
              ? previous.map((turn) => (turn.id === userTurnId ? { ...turn, seq: userSeq } : turn))
              : previous;
            const nextTurn: Turn = {
              id: assistantTurnId,
              role: 'assistant',
              content: response.answer as string,
              context: response.context,
              ...(assistantSeq ? { seq: assistantSeq } : {}),
              ...(assistantStatus ? { status: assistantStatus } : {}),
              ...(chips.length ? { actions: chips } : {}),
              ...(response.model ? { model: response.model } : {}),
              ...(response.usage ? { usage: response.usage } : {}),
              ...(typeof response.durationMs === 'number' && response.durationMs > 0
                ? { durationMs: response.durationMs }
                : {}),
              ...(buffered?.length ? { events: buffered } : {}),
            };
            if (liveId && withUser.some((turn) => turn.id === liveId)) {
              return withUser.map((turn) => (turn.id === liveId ? nextTurn : turn));
            }
            return [...withUser, nextTurn];
          });
          if (response.wrote) {
            // Server-owned tools changed files; App reloads the graph and keyed views.
            window.dispatchEvent(new CustomEvent('fnscope:workspace-changed'));
          }
          if (autoSpeak && voicePlugin) {
            void voicePlugin
              .speak(spokenSummary(response.answer as string))
              .catch(() => setAutoSpeak(false));
          }
          return;
        }
        if (userSeq) {
          setTurns((previous) =>
            previous.map((turn) => (turn.id === userTurnId ? { ...turn, seq: userSeq } : turn))
          );
        }
        const message = response.error || 'The assistant returned no answer.';
        failedResponse = true;
        if (/not configured/i.test(message)) {
          setConfigured(false);
          setError(null);
        } else {
          if (/already running for this session/i.test(message)) {
            // The 409 gate rejected before persistence; take the optimistic bubble
            // back so an unarchived prompt can never leak into an export.
            setTurns((previous) => previous.filter((turn) => turn.id !== userTurnId));
            setQuestion((current) => (current.trim() ? current : trimmed));
            setInclude((current) => (current.length ? current : activeInclude));
            setContextRefs((current) => (current.length ? current : explicitRefs));
            setQuotedRanges((current) => (current.length ? current : activeQuotes));
          } else if (/question is too long/i.test(message)) {
            // The rejected prompt was never archived; keep it in the composer so the
            // user can trim it instead of losing a long paste.
            setQuestion((current) => (current.trim() ? current : trimmed));
            setInclude((current) => (current.length ? current : activeInclude));
            setContextRefs((current) => (current.length ? current : explicitRefs));
            setQuotedRanges((current) => (current.length ? current : activeQuotes));
          }
          setError(message);
        }
      } catch (caught) {
        if (controller.signal.aborted) return;
        failedResponse = true;
        setError(caught instanceof Error ? caught.message : String(caught));
      } finally {
        // Even a stalled, failed or aborted ask must surface every persisted event.
        if (failedResponse && !controller.signal.aborted) {
          // The server may have archived a failed turn; replace local placeholders.
          void rehydrateSession(scope, generation);
        } else {
          const targetScopeId =
            assistantSeq !== undefined
              ? `s${assistantSeq}`
              : [...liveEvents.current.keys()]
                  .filter((id) => /^s\d+$/.test(id) && !knownScopesBefore.has(id))
                  .pop();
          if (targetScopeId && projectKeyRef.current === projectKey) {
            void refreshScopeEvents(
              targetScopeId,
              controller.signal.aborted ? undefined : controller.signal
            );
          }
        }
        if (!controller.signal.aborted) {
          if (requestRef.current === controller) {
            requestRef.current = null;
            activeTurnId.current = null;
          }
          if (askScopeRef.current === scope) askScopeRef.current = null;
          setBusy(false);
        }
      }
    },
    [
      busy,
      hasStreamingTurn,
      remoteBusy,
      configured,
      fn,
      include,
      mentions,
      contextRefs,
      quotedRanges,
      activeAutoContextRef,
      scope,
      turns,
      contextHeader,
      vision,
      attachViewport,
      autoSpeak,
      voicePlugin,
      mode,
      access,
      setAutoSpeak,
      agentFocus,
      replyTo,
      screenSnapshot,
      projectKey,
      refreshScopeEvents,
      rehydrateSession,
    ]
  );

  /** Stop is a user gesture, not an error: cancel the server turn and free the composer. */
  const stop = useCallback(() => {
    cancelActiveTurn(scope);
  }, [cancelActiveTurn, scope]);

  /** Promote one queued prompt to steer delivery at the next safe boundary. */
  const steerPending = useCallback(
    async (id: string) => {
      if (!scope || scope.compatibility) return;
      setError(null);
      try {
        const updated = await steerAssistantPending(scope, id);
        setPending((previous) =>
          previous
            .map((item) => (item.id === updated.id ? updated : item))
            .sort((left, right) => left.seq - right.seq)
        );
      } catch (caught) {
        setError(caught instanceof Error ? caught.message : String(caught));
      }
    },
    [scope]
  );

  /** Remove one pending prompt without starting a model turn. */
  const removePending = useCallback(
    async (id: string) => {
      if (!scope || scope.compatibility) return;
      setError(null);
      try {
        const cancelled = await cancelAssistantPending(scope, id);
        if (cancelled) {
          setPending((previous) => previous.filter((item) => item.id !== id));
        }
      } catch (caught) {
        setError(caught instanceof Error ? caught.message : String(caught));
      }
    },
    [scope]
  );

  const replyPermission = useCallback(
    async (
      scopeId: string,
      callId: string,
      reply: 'once' | 'always' | 'reject',
      feedback?: string
    ) => {
      if (!scope || scope.compatibility) return;
      await replyScopePermission(scope, scopeId, callId, reply, feedback);
    },
    [scope]
  );

  const toggleNeighbour = useCallback((id: string) => {
    setInclude((previous) => {
      if (previous.includes(id)) return previous.filter((entry) => entry !== id);
      if (previous.length >= MAX_INCLUDED) return previous;
      return [...previous, id];
    });
  }, []);

  /** Read-only audit of the whole blueprint; App receives the findings for badges. */
  const runBlueprintCheck = useCallback(async () => {
    if (!scope) return;
    checkRef.current?.abort();
    const controller = new AbortController();
    checkRef.current = controller;
    setChecking(true);
    setBlueprintError(null);
    try {
      const result = await fetchBlueprintCheck(scope, controller.signal);
      if (controller.signal.aborted) return;
      setBlueprint(result);
      onFindingsChange?.(result.findings);
    } catch (caught) {
      if (controller.signal.aborted) return;
      setBlueprintError(caught instanceof Error ? caught.message : String(caught));
    } finally {
      if (!controller.signal.aborted) setChecking(false);
    }
  }, [onFindingsChange, scope]);

  /** Apply a deterministic patch through the normal PUT, then re-audit. */
  const applyFinding = useCallback(
    async (finding: BlueprintFinding) => {
      if (!finding.patch || applyingFix || !scope) return;
      setApplyingFix(finding.id);
      setBlueprintError(null);
      try {
        await applyBlueprintPatch(scope, finding.patch);
        await runBlueprintCheck();
      } catch (caught) {
        setBlueprintError(caught instanceof Error ? caught.message : String(caught));
      } finally {
        setApplyingFix(null);
      }
    },
    [applyingFix, runBlueprintCheck, scope]
  );

  /** Stores one inspection result in state and the ref used by silent refreshes. */
  const storeInspection = useCallback((next: BlueprintInspection | null) => {
    inspectionRef.current = next;
    setInspection(next);
  }, []);

  /** Runs the internal five-check inspection; never throws to the caller. */
  const runInspection = useCallback(async (): Promise<BlueprintInspection | null> => {
    if (!scope) return null;
    inspectRef.current?.abort();
    const controller = new AbortController();
    inspectRef.current = controller;
    setInspecting(true);
    setInspectionError(null);
    try {
      const result = await fetchBlueprintInspect(scope, controller.signal);
      if (controller.signal.aborted) return null;
      storeInspection(result);
      return result;
    } catch (caught) {
      if (controller.signal.aborted) return null;
      setInspectionError(caught instanceof Error ? caught.message : String(caught));
      return null;
    } finally {
      if (!controller.signal.aborted) setInspecting(false);
    }
  }, [scope, storeInspection]);
  const runInspectionRef = useRef(runInspection);
  useEffect(() => {
    runInspectionRef.current = runInspection;
  }, [runInspection]);

  /** Applies selected auto-fixes server-side, rescans, then refreshes the graph. */
  const fixInspectionIssues = useCallback(
    async (issueIds: string[]): Promise<BlueprintInspectFixResult> => {
      if (!scope) throw new Error('No project is open');
      if (!issueIds.length) {
        return { inspection: inspectionRef.current ?? { issues: [], checked: { schemas: 0, drafts: 0, edges: 0, rules: 5 }, unreviewedChanges: 0, activeAnnotations: 0 }, applied: [], skipped: [] };
      }
      setFixingIssues(true);
      setInspectionError(null);
      try {
        const result = await applyBlueprintInspectFixes(scope, issueIds);
        storeInspection(result.inspection);
        setDismissedIssues(new Set());
        await refreshWorkspace().catch(() => undefined);
        window.dispatchEvent(new CustomEvent('fnscope:workspace-changed'));
        window.dispatchEvent(new CustomEvent('fnscope:context-library-changed'));
        return result;
      } catch (caught) {
        const message = caught instanceof Error ? caught.message : String(caught);
        setInspectionError(message);
        throw caught;
      } finally {
        setFixingIssues(false);
      }
    },
    [scope, storeInspection]
  );

  /** Creates durable agent-authored notes for selected review issues. */
  const annotateInspectionIssues = useCallback(
    async (issueIds: string[]): Promise<BlueprintInspectAnnotateResult> => {
      if (!scope) throw new Error('No project is open');
      if (!issueIds.length) {
        return { inspection: inspectionRef.current ?? { issues: [], checked: { schemas: 0, drafts: 0, edges: 0, rules: 5 }, unreviewedChanges: 0, activeAnnotations: 0 }, annotations: [], skipped: [] };
      }
      setAnnotatingIssues(true);
      setInspectionError(null);
      try {
        const result = await createBlueprintInspectAnnotations(scope, issueIds);
        storeInspection(result.inspection);
        window.dispatchEvent(new CustomEvent('fnscope:context-library-changed'));
        return result;
      } catch (caught) {
        const message = caught instanceof Error ? caught.message : String(caught);
        setInspectionError(message);
        throw caught;
      } finally {
        setAnnotatingIssues(false);
      }
    },
    [scope, storeInspection]
  );

  /** Dismiss hides one info issue locally for this session only. */
  const dismissIssue = useCallback((issueId: string) => {
    setDismissedIssues((previous) => {
      if (previous.has(issueId)) return previous;
      const next = new Set(previous);
      next.add(issueId);
      return next;
    });
  }, []);

  // Live count refresh: annotation/library changes or workspace invalidation
  // re-run the inspection only when the modal (or strip) already loaded one.
  useEffect(() => {
    if (!scope || scope.compatibility) return undefined;
    const onChanged = () => {
      if (inspectionRef.current) void runInspectionRef.current();
    };
    window.addEventListener('fnscope:context-library-changed', onChanged);
    window.addEventListener('fnscope:workspace-changed', onChanged);
    return () => {
      window.removeEventListener('fnscope:context-library-changed', onChanged);
      window.removeEventListener('fnscope:workspace-changed', onChanged);
    };
  }, [scope?.id, scope?.compatibility]);

  const showTerminal = useCallback(
    (sessionId: string) => {
      onShowTerminal?.(sessionId);
    },
    [onShowTerminal]
  );

  /** Drops the composer focus chip; the canvas selection is left alone. */
  const clearAgentFocus = useCallback(() => setAgentFocus(null), []);

  /** Clear Working Focus advances the server boundary; the archive stays intact. */
  const clearWorkingFocus = useCallback(async () => {
    if (!scope || scope.compatibility) return;
    cancelActiveTurn();
    setError(null);
    setQuestion('');
    setMentions([]);
    setContextRefs([]);
    setQuotedRanges([]);
    setAgentFocus(null);
    setReplyToState(null);
    clearComposerDraft(scope.id);
    try {
      const session = await resetAssistantSession(scope);
      setSessionId(session.session.id);
      setPending(session.pending ?? []);
      const hydrated = hydrateConversation(session);
      setTurns(hydrated.turns);
      turnSeq.current = Math.max(turnSeq.current, hydrated.nextId);
    } catch (caught) {
      setError(caught instanceof Error ? caught.message : String(caught));
    }
  }, [scope, cancelActiveTurn]);

  const value = useMemo<AssistantRuntime>(
    () => ({
      scope,
      fn,
      graph,
      neighbours,
      configured,
      agentRuntime,
      aiSettings,
      catalog,
      saveModelChoice,
      activateProfile,
      sessionId,
      turns,
      pending,
      steerPending,
      removePending,
      question,
      setQuestion,
      mode,
      setMode,
      access,
      setAccess,
      replyPermission,
      mentions,
      addMention,
      removeMention,
      include,
      toggleNeighbour,
      busy: busy || hasStreamingTurn || remoteBusy,
      error,
      vision,
      attachViewport,
      setAttachViewport,
      voicePlugin,
      listening,
      toggleVoice,
      autoSpeak,
      setAutoSpeak,
      blueprint,
      checking,
      blueprintError,
      applyingFix,
      findings,
      severityCounts,
      ask,
      stop,
      runBlueprintCheck,
      applyFinding,
      inspection,
      inspecting,
      fixingIssues,
      annotatingIssues,
      inspectionError,
      dismissedIssues,
      runInspection,
      fixInspectionIssues,
      annotateInspectionIssues,
      dismissIssue,
      saveToolMode,
      clearWorkingFocus,
      showTerminal,
      agentFocus,
      clearAgentFocus,
      contextRefs,
      autoContextRef: activeAutoContextRef,
      contextCandidates,
      focusCandidates,
      addContextRef,
      removeContextRef: removeContextRefByKey,
      clearContextRefs,
      dismissAutoContext,
      focusContextRef,
      runSlashCommand,
      quotedRanges,
      addQuotedRange,
      removeQuotedRange,
      replyTo,
      setReplyTo: setReplyToState,
    }),
    [
      scope,
      fn,
      graph,
      view,
      neighbours,
      configured,
      agentRuntime,
      aiSettings,
      catalog,
      saveModelChoice,
      activateProfile,
      saveToolMode,
      sessionId,
      turns,
      pending,
      steerPending,
      removePending,
      question,
      mode,
      access,
      setAccess,
      replyPermission,
      mentions,
      addMention,
      removeMention,
      include,
      toggleNeighbour,
      busy,
      hasStreamingTurn,
      remoteBusy,
      error,
      vision,
      attachViewport,
      setAttachViewport,
      voicePlugin,
      listening,
      toggleVoice,
      autoSpeak,
      setAutoSpeak,
      blueprint,
      checking,
      blueprintError,
      applyingFix,
      findings,
      severityCounts,
      ask,
      stop,
      runBlueprintCheck,
      applyFinding,
      inspection,
      inspecting,
      fixingIssues,
      annotatingIssues,
      inspectionError,
      dismissedIssues,
      runInspection,
      fixInspectionIssues,
      annotateInspectionIssues,
      dismissIssue,
      clearWorkingFocus,
      showTerminal,
      agentFocus,
      clearAgentFocus,
      contextRefs,
      activeAutoContextRef,
      contextCandidates,
      focusCandidates,
      addContextRef,
      removeContextRefByKey,
      clearContextRefs,
      dismissAutoContext,
      focusContextRef,
      runSlashCommand,
      quotedRanges,
      addQuotedRange,
      removeQuotedRange,
      replyTo,
    ]
  );

  return <AssistantContext.Provider value={value}>{children}</AssistantContext.Provider>;
}

/** Drawer and HUD both read the same runtime; outside the provider is a bug. */
export function useAssistant(): AssistantRuntime {
  const value = useContext(AssistantContext);
  if (!value) throw new Error('useAssistant must be used inside AssistantProvider');
  return value;
}
