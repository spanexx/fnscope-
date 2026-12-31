import type { ThemeName, ViewId } from './core';
import type { QuotedFileRange } from '../assistant/quotedRanges';

/** One chat turn sent back to the bounded assistant. */
export interface AssistantMessage {
  role: 'user' | 'assistant';
  content: string;
}

/** What a `FocusChanged` event points at. */
export type AgentFocusKind =
  | 'function'
  | 'class'
  | 'file'
  | 'module'
  | 'project'
  | 'draft'
  | 'schema';

/** One panel's open state and dock mode in a screen snapshot. */
export interface ScreenSnapshotPanel {
  open: boolean;
  mode: 'docked' | 'floating' | 'window';
}

/** One compact description of what is currently on the user's screen. */
export interface ScreenSnapshot {
  /** Canonical canvas view; Blueprint is a panel state, not a view value. */
  view: ViewId;
  /** Active workspace palette. */
  theme: ThemeName;
  /** True while a schema/draft inspector is open over the canvas. */
  inspectorOpen: boolean;
  /** True when the scope has any schema or draft blocks. */
  hasBlueprint: boolean;
  scope: {
    level: 'function' | 'class' | 'file' | 'module' | 'project';
    kind?: string;
    id?: string;
    name?: string;
    file?: string;
    path?: string;
    /** Functions drawn in full detail inside the active boundary. */
    internalNodes?: number;
    /** Cross-boundary caller edges collapsed into inbound pins. */
    inboundPins?: number;
    /** Cross-boundary callee edges collapsed into outbound pins. */
    outboundPins?: number;
  };
  selection: {
    nodeIds: string[];
    edgeIds: string[];
    draftSelectedIds: string[];
    schemaSelectedIds: string[];
  };
  /** Explicit canvas multi-selection lists mirrored at the top level. */
  draftSelectedIds: string[];
  schemaSelectedIds: string[];
  panels: {
    assistant: ScreenSnapshotPanel;
    terminal: ScreenSnapshotPanel;
    inspector: ScreenSnapshotPanel;
    diff: ScreenSnapshotPanel;
    breadcrumbs: ScreenSnapshotPanel;
  };
  terminal: {
    open: boolean;
    tab: 'cards' | 'pty';
    sessionId: string | null;
  };
  invokeMode: 'simulate' | 'live';
  /** Active server-routed highlight, when one is set. */
  highlight?: {
    nodeIds: string[];
    edgeIds: string[];
    file?: string;
    line?: number;
    reason?: string;
  };
  error?: string;
}

/** The resolved workspace target the agent isolated. */
export interface AgentFocus {
  kind: AgentFocusKind;
  id: string;
  name: string;
  file?: string;
}

/** One cross-scope pointer row from `symbol_breadcrumbs`. */
export interface SymbolBreadcrumbView {
  root: string;
  scopeId: string;
  symbol: string;
  defFile: string;
  defLine: number;
  visibility: 'private' | 'internal' | 'exported' | string;
  kind: 'definition' | 'export' | 'caller' | 'indirect' | 'test' | string;
  callerFile?: string;
  callerScopeId?: string;
  callerRoot?: string;
  callerLine?: number;
  callerName?: string;
  callerId?: string;
  preview?: string;
  detail?: string;
  untrustedBoundary: boolean;
  boundaryKind?: string;
}

/** Aggregated cross-scope trace returned by the breadcrumb route. */
export interface SymbolTraceView {
  ok: boolean;
  symbol: string;
  definitions: SymbolBreadcrumbView[];
  exports: SymbolBreadcrumbView[];
  callers: SymbolBreadcrumbView[];
  external: number;
  indirect: number;
  untrusted: boolean;
}

/** One file read for the breadcrumb popover. */
export interface FilePeekView {
  ok: boolean;
  path: string;
  root?: string | null;
  text: string;
  line: number;
}

/** One persisted or projected Execution Scope event. */
export interface AgentEventView {  seq: number;
  kind: string;
  callId?: string | null;
  payload: Record<string, unknown>;
  createdAt: string;
}

/** Body of the per-scope event route. */
export interface ScopeEventsResponse {
  scopeId: string;
  /** Durable turn that owns this scope, when known. */
  turnId?: string;
  projected: boolean;
  events: AgentEventView[];
  scope?: {
    id: string;
    sessionId: string;
    assistantSeq: number;
    parentScopeId?: string | null;
    mode: string;
    status: string;
    title: string;
    openedAt: string;
    sealedAt?: string | null;
    sealReason?: string | null;
  };
}

/** One persisted diagnostic trace entry for an Execution Scope. */
export interface AgentTraceEntry {
  scopeId: string;
  seq: number;
  at: string;
  stage: string;
  message: string;
  data?: unknown;
}

/** Body of the per-scope trace route. */
export interface ScopeTraceResponse {
  scopeId: string;
  entries: AgentTraceEntry[];
}

/** Who owns one row in the fnscope session tree. */
export type AgentSessionKind = 'main' | 'subagent' | 'watcher';

/** Whether a session accepts prompts, is silent, or runs supervised. */
export type AgentSessionInteractionMode = 'interactive' | 'read_only' | 'supervised';

/** One fnscope-owned session row from GET /api/scopes/{id}/sessions. */
export interface AgentSessionView {
  /** Stable `fs_<hex>` id. */
  id: string;
  projectScopeId: string;
  sessionKind: AgentSessionKind;
  parentSessionId: string | null;
  parentActionId: string | null;
  /** Watcher identity such as `watcher:<profile_id>`; null for turns and sub-agents. */
  ownerKey: string | null;
  engineId: string;
  externalSessionId: string | null;
  /** Execution Scope id whose events this session writes (`s4`, `s2.1`). */
  eventScopeId: string;
  label: string;
  interactionMode: AgentSessionInteractionMode;
  model: string | null;
  thinking: string | null;
  status: string;
  createdAt: string;
  updatedAt: string;
}

/** Body of the project session list route. */
export interface AgentSessionListResponse {
  sessions: AgentSessionView[];
}

/** Request body; `include` names direct neighbours whose source may join this turn. */
export type ContextTargetKind =
  | 'project'
  | 'view'
  | 'schema'
  | 'annotation'
  | 'draft'
  | 'type'
  | 'function'
  | 'file'
  | 'goal'
  | 'skill';

/** One explicit composer context target sent with an assistant turn. */
export interface ContextRef {
  kind: ContextTargetKind;
  id: string;
}

/** One selectable row in the composer `@`/`/` picker. */
export interface ContextCandidate {
  kind: ContextTargetKind | 'message';
  id: string;
  label: string;
  detail: string;
  group: string;
}

export interface AssistantRequest {
  fnId: string;
  question: string;
  history: AssistantMessage[];
  include: string[];
  /** Explicit composer context targets; prompt-only and never archived. */
  contextRefs?: ContextRef[];
  /** Editor ranges quoted into this message; prompt-only and never archived. */
  quotedRanges?: QuotedFileRange[];
  /** Compact `data:image/jpeg;base64,...` viewport, only for a vision model. */
  image?: string;
  /** ANSI-stripped terminal tail for the active PTY session; never archived. */
  terminalDigest?: string;
  /** Hidden Active context block for the prompt tail; never archived or rendered. */
  activeContext?: string;
  /** Live API workbench state (tab, variables, reports); prompt-only and never archived. */
  workbenchContext?: string;
  /** Hidden mention/focus block for the prompt tail; never archived or rendered. */
  focus?: string;
  /** Opt into the server-owned ReAct loop. */
  agentLoop?: boolean;
  /** Agent mode; build is the default. */
  mode?: 'plan' | 'build';
  /** Tool access level; full is the default. */
  access?: 'full' | 'limited';
  /** Archived `#mN` this question replies to. */
  replyToSeq?: number;
  /** Frozen excerpt of the replied-to message, used when the archive is absent. */
  replySnippet?: string;
  /** Compact snapshot of the active screen; prompt-only, never archived. */
  screenSnapshot?: ScreenSnapshot;
  /** Non-human author stamp such as `watcher:<id>`; omitted for human asks. */
  origin?: string;
  /** Server command such as `compact`; additive and omitted on ordinary asks. */
  command?: string;
}

/** One server-advertised tool; the UI uses this instead of a duplicate catalog. */
export interface ToolManifestEntry {
  name: string;
  description: string;
  schema: Record<string, unknown>;
  origin: 'backend' | 'frontend';
  permission: 'allow' | 'ask' | 'deny';
}

/** Prompt budget the server enforces for one scope's session. */
export type AssistantTokenCeiling = 16000 | 50000 | 200000;

/** How the server squeezes culture notes once they outgrow their budget. */
export type AssistantCompactionMode = 'deterministic' | 'llm';

/** Persisted lifecycle of one archived assistant turn. */
export type AssistantMessageStatus =
  | 'streaming'
  | 'awaiting_confirmation'
  | 'complete'
  | 'interrupted'
  | 'cancelled'
  | 'error'
  | 'failed';

/** Session metadata returned by the archive route. */
export interface AssistantSessionView {
  id: string;
  scopeId: string;
  createdAt: string;
  updatedAt: string;
  compactionMode: string;
  tokenCeiling: number;
  /** Additive auto-compaction settings; defaults apply when older servers omit them. */
  autoCompaction?: boolean;
  compactionBuffer?: string;
  compactionKeepTokens?: number;
  /** Auto-detected model context window; null/absent uses the 200K fallback. */
  contextWindow?: number | null;
  /** Clear Working Focus boundary; turns at or below it stay out of the working view. */
  focusSeq: number;
  cultureNotes: string;
}

/** One archived turn; `seq` is monotonic per session and renders as `m<seq>`. */
export interface AssistantArchiveMessage {
  id: string;
  seq: number;
  /** `m<seq>` reference the drawer badge and `@` insertion use. */
  ref: string;
  role: 'user' | 'assistant';
  content: string;
  status: AssistantMessageStatus;
  /** Parsed action envelopes, present only when one was stored. */
  actions?: AssistantAction[];
  /** `#mN` this user turn replies to, when any. */
  replyToSeq?: number;
  /** Frozen excerpt of the replied-to message. */
  replySnippet?: string;
  /** Engine-reported model for this turn, when captured. */
  model?: string;
  /** Token usage for this turn, when the engine reported it. */
  usage?: AssistantUsage;
  /** Wall time the engine spent on this turn in milliseconds. */
  durationMs?: number;
  /** Non-human author stamp such as `watcher:<id>`, when set. */
  origin?: string;
  createdAt: string;
}

/** One pending human prompt waiting in the server-owned session inbox. */
export interface SessionPendingInput {
  id: string;
  seq: number;
  /** `queue` waits for idle; `steer` is delivered at the next safe boundary. */
  delivery: 'queue' | 'steer';
  text: string;
  createdAt: string;
}

/** Body of the session GET, reset and settings routes. */
export interface AssistantSessionResponse {
  session: AssistantSessionView;
  messages: AssistantArchiveMessage[];
  /** Pending prompts outside visible history until delivered. */
  pending?: SessionPendingInput[];
}

/** Provider-reported token counts for one assistant turn. */
export interface AssistantUsage {
  inputTokens: number;
  outputTokens: number;
  reasoningTokens: number;
  cachedTokens: number;
  /** Provider total; adapters set it because subset rules differ per provider. */
  totalTokens: number;
}

/** What context the server actually sent to the model, disclosed with each answer. */
export interface AssistantContextSummary {
  fnId: string;
  name: string;
  /** True when no function was selected and the turn was scope-level. */
  scopeOnly?: boolean;
  sourceIncluded: boolean;
  sourceTruncated: boolean;
  callers: number;
  callees: number;
  steps: number;
  included: number;
  /** Context parts suppressed as duplicates of another part. */
  deduped?: string[];
  /** Context parts not fully inlined, in priority order. */
  omittedInline?: string[];
  /** Spill file written for overflow; absent when everything fit inline. */
  spilled?: {
    path: string;
    chars: number;
    lines: number;
  };
}

/** One validated workspace instruction returned with an answer. */
export interface AssistantAction {
  verb: string;
  action: string;
  args: Record<string, unknown>;
  reason?: string;
}

export interface AssistantResponse {
  ok: boolean;
  /** Durable server-owned turn id, when the server assigned one. */
  turnId?: string;
  answer?: string;
  error?: string;
  /** Additive stop reason (`final`, `cancelled`, `step_limit`, `error`, ...). */
  reason?: string;
  context?: AssistantContextSummary;
  /** Validated instructions the UI may execute; absent on older servers. */
  actions?: AssistantAction[];
  /** Archive ids added by an upgraded server; absent on older ones. */
  sessionId?: string;
  userSeq?: number;
  assistantSeq?: number;
  assistantStatus?: AssistantMessageStatus;
  /** True when a server-owned tool changed files on disk. */
  wrote?: boolean;
  /** Engine-reported model for this turn, when captured. */
  model?: string;
  /** Token usage for this turn, when the engine reported it. */
  usage?: AssistantUsage;
  /** Wall time the engine spent on this turn in milliseconds. */
  durationMs?: number;
}

/** One server-owned turn shown by the assistant status route. */
export interface AssistantTurnView {
  id: string;
  projectScopeId?: string;
  ownerKey?: string;
  origin?: string;
  ownerKind: string;
  status: string;
  queuedAt?: string;
  startedAt?: string;
}

/** Body of GET /api/scopes/{id}/assistant/status. */
export interface AssistantTurnStatusResponse {
  activeTurn?: AssistantTurnView;
  queued: AssistantTurnView[];
}

