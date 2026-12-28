/**
 * Locked manifest and API shapes from docs/contract/rust-api.md, plus the
 * additive scope descriptor that the workspace server lists.
 */
import type { BlueprintChecked, BlueprintPatch } from './blueprintCheck';

/** Purity is a manifest fact, never a UI guess. */
export type Purity = 'pure' | 'side-effect';

/** Step kinds come straight from the scanner. */
export type StepKind = 'call' | 'branch' | 'transform' | 'return';

/** The five canvas views, in keyboard order 1-5. */
export type ViewId = 'story' | 'map' | 'split' | 'raw' | 'node';

/** Canvas views in switcher order; index + 1 is the shortcut digit. */
export const VIEW_IDS: ViewId[] = ['story', 'map', 'split', 'raw', 'node'];

/** Palette names persisted in localStorage. */
export type ThemeName = 'paper' | 'graphite';

/** Server capability; null means the legacy API did not report one. */
export type InvokeMode = 'simulate' | 'node' | 'python' | 'go' | 'rust';

/** Coarse shell state; placeholders render each state honestly. */
export type ShellStatus = 'loading' | 'error' | 'empty' | 'ready';

export interface CallerRef {
  fnId: string | null;
  name: string;
  module: string;
  callSite: string;
}

export interface Parameter {
  name: string;
  /** Stable input id; absent on older manifests. */
  inputId?: string;
  type: string;
  required: boolean;
  defaultValue?: unknown;
  description: string;
}

export interface Step {
  id: string;
  kind: StepKind;
  callsFnId: string | null;
  title: string;
  code: string;
  inputs: string[];
  /** Stable input ids read by this step; absent on older manifests. */
  inputIds?: string[];
  output: string;
  detail: string;
  /** Source line of the step, when the scanner recorded one. */
  line?: number;
  /** Last source line of a multi-line step. */
  endLine?: number;
  /** Stable hash of the step code; change tracking matches steps by it, not by id. */
  codeHash?: string;
}

export interface ReturnField {
  name: string;
  type: string;
}

export interface ReturnShape {
  type: string;
  fields: ReturnField[];
}

export interface ErrorSpec {
  code: string;
  status: number | null;
  when: string;
}

export interface FnRecord {
  id: string;
  name: string;
  module: string;
  /** Owning class for a method, when the parser recorded one. */
  className?: string;
  filePath: string;
  line: number;
  astHash: string;
  version: string;
  runtime: string;
  purity: Purity;
  timeoutMs: number;
  permissions: string[];
  description: string;
  tags: string[];
  calledBy: CallerRef[];
  parameters: Parameter[];
  steps: Step[];
  returns: ReturnShape;
  errors: ErrorSpec[];
  sourceCode: string;
}

export interface FnGraph {
  tool: string;
  schemaVersion: string;
  generatedAt: string;
  rootDir: string;
  functions: FnRecord[];
}

export interface TraceEntry {
  status: string;
  output: string;
  /** Function that owns this trace entry. */
  fnId?: string;
  /** Global step id, `fnId:stepId`. */
  stepId?: string;
  /** Input ids read by the step. */
  inputIds?: string[];
}

export interface InvokeRequest {
  fnId: string;
  args: unknown;
  /** Optional class name for a bare method target. */
  className?: string;
  /** Optional constructor arguments for an instance-method receiver. */
  receiverArgs?: unknown;
  /** Optional per-run override: false simulates, true asks for a live runner. */
  live?: boolean;
}

/** Optional receiver data a caller can attach to an invoke request. */
export interface InvokeReceiver {
  className?: string;
  receiverArgs?: unknown;
}

export interface InvokeResponse {
  ok: boolean;
  /** Function this response belongs to. */
  fnId?: string;
  data?: unknown;
  error?: string | null;
  trace: Record<string, TraceEntry>;
  durationMs: number;
}

/** Progress stages the server emits while a streamed invoke is in flight. */
export type InvokeStage = 'loading' | 'preparing' | 'running';

export interface ScopeLanguage {
  name: string;
  count: number;
}

/**
 * ScopeDescriptor mirrors the PRD's scope list fields. `rootDir` is always a
 * display root supplied by the server, never a client-authored absolute path.
 */
export interface ScopeDescriptor {
  id: string;
  label: string;
  note: string;
  rootDir: string;
  functionCount: number;
  fileCount: number;
  languages: ScopeLanguage[];
  /** Server-supplied scan timestamp; null/absent must render as unknown. */
  generatedAt?: string | null;
  available: boolean;
  invokeMode: InvokeMode | null;
  defaultFunctionId: string | null;
  error?: string | null;
  /** True for the single-scope compatibility descriptor built from fn-graph.json. */
  compatibility?: boolean;
  /** True when the browser may remove this stored project from the database. */
  removable?: boolean;
  /** Intended stack saved at creation; present only for store-backed projects. */
  blueprint?: ProjectBlueprint;
}

/** Intended stack saved before any code exists; every value is freeform text. */
export interface ProjectBlueprint {
  name: string;
  language: string;
  framework?: string;
  database?: string;
  notes?: string;
}

/** One field of a language-neutral schema; `fieldType` is never a closed enum. */
export interface SchemaField {
  /** Stable field id; empty in a draft until the server assigns one. */
  id: string;
  name: string;
  /** Freeform type such as `string`, `datetime` or a custom domain type. */
  fieldType: string;
  required: boolean;
  /** Freeform rules such as `unique`, `min`, `default` or custom tags. */
  constraints: Record<string, unknown>;
}

/** One named link from a schema to another schema in the same project. */
export interface SchemaRelation {
  /** Stable relation id; empty in a draft until the server assigns one. */
  id: string;
  /** Freeform kind such as `hasOne`, `hasMany` or `belongsTo`. */
  kind: string;
  targetSchemaId: string;
  /** Optional local foreign-key field binding such as `guestId`. */
  sourceField?: string;
  label?: string;
}

/** One schema returned by GET /api/scopes/{id}/schemas. */
export interface SchemaRecord {
  /** Stable schema id; empty in a draft until the server assigns one. */
  id: string;
  name: string;
  description?: string;
  fields: SchemaField[];
  relations: SchemaRelation[];
}

/** One typed input of a draft function; `fieldType` is never a closed enum. */
export interface DraftFnInput {
  /** Stable input id; empty in a draft until the server assigns one. */
  id: string;
  name: string;
  /** Freeform type such as `string`, `datetime` or a custom domain type. */
  fieldType: string;
  required: boolean;
  default?: string;
}

/** One ordered step in a draft function's narrative. */
export interface DraftFnStep {
  /** Stable step id; empty in a draft until the server assigns one. */
  id: string;
  title: string;
  detail?: string;
}

/** Target discriminator for a draft edge; old payloads default to schema. */
export type EdgeTargetKind = 'schema' | 'draft';

/** One wire from a draft function to a schema or peer draft. */
export interface FnSchemaEdge {
  /** Stable edge id; empty in a draft until the server assigns one. */
  id: string;
  /** Owning draft id; the server always stamps this to the draft's id. */
  fnId: string;
  /** Canonical target discriminator. */
  targetKind?: EdgeTargetKind;
  /** Canonical target id (schema id or draft id). */
  targetId?: string;
  /** Legacy schema target alias. */
  targetSchemaId?: string;
  /** Peer-draft target alias. */
  targetDraftId?: string;
  /** Freeform kind such as `reads`, `mutates`, `calls` or a custom verb. */
  kind: string;
  label?: string;
}

/** One authored draft function returned by GET /api/scopes/{id}/drafts. */
export interface DraftFnRecord {
  /** Stable draft id (`fnId`); empty in a draft until the server assigns one. */
  id: string;
  kind: string;
  name: string;
  module?: string;
  description?: string;
  inputs: DraftFnInput[];
  steps: DraftFnStep[];
  returns?: string;
  errors: string[];
  edges: FnSchemaEdge[];
}

/** Body for POST /api/workspace/create; the server never scans or scaffolds the folder. */
export interface CreateProjectPayload extends ProjectBlueprint {
  path: string;
}

/** One local toolchain from /api/env/probe; advice only, never a creation gate. */
export interface EnvRuntime {
  id: string;
  label: string;
  command: string;
  ready: boolean;
  version: string | null;
}

export interface ScopeList {
  scopes: ScopeDescriptor[];
  defaultScope: string;
}

/** What the initial scope-list request learned, including a compatibility graph. */
export interface ScopeListResult {
  list: ScopeList;
  compatibility: boolean;
  prefetchedScopeId?: string;
  prefetched?: FnGraph;
}

export interface GraphSummary {
  functionCount: number;
  fileCount: number;
  languages: ScopeLanguage[];
}

/** One rescan broadcast on the scope event stream; ids are grouped by change kind. */
export interface GraphChanged {
  revision: number;
  source: string;
  changedPaths: string[];
  addedFnIds: string[];
  modifiedFnIds: string[];
  removedFnIds: string[];
  movedFnIds: string[];
  formattedFnIds: string[];
}

/** One durable ledger event from GET /api/scopes/{id}/changes. */
export interface GraphChangeEventView {
  id: string;
  projectId: string;
  revision: number;
  source: string;
  changedPaths: string[];
  addedCount: number;
  modifiedCount: number;
  removedCount: number;
  movedCount: number;
  formattedCount: number;
  createdAt: string;
}

/** One per-function ledger row with its bounded diff and changed step ids. */
export interface GraphFunctionChangeView {
  id: string;
  eventId: string;
  revision: number;
  functionId: string;
  functionName: string;
  filePath: string;
  changeKind: string;
  addedLines: number;
  removedLines: number;
  diffText?: string;
  prevAstHash?: string;
  nextAstHash?: string;
  changedStepIds: string[];
  reviewedAt?: string;
  createdAt: string;
}

/** Body of the changes route: events for the timeline, rows for the badges. */
export interface GraphChangesResponse {
  events: GraphChangeEventView[];
  changes: GraphFunctionChangeView[];
}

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
  /** Compact `data:image/jpeg;base64,...` viewport, only for a vision model. */
  image?: string;
  /** ANSI-stripped terminal tail for the active PTY session; never archived. */
  terminalDigest?: string;
  /** Hidden Active context block for the prompt tail; never archived or rendered. */
  activeContext?: string;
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
  | 'interrupted';

/** Session metadata returned by the archive route. */
export interface AssistantSessionView {
  id: string;
  scopeId: string;
  createdAt: string;
  updatedAt: string;
  compactionMode: string;
  tokenCeiling: number;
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

/** Who opened a PTY session; agent sessions are background by default. */
export type TerminalOwner = 'user' | 'agent';

/** Lifecycle the server reports for one PTY session. */
export type TerminalStatus = 'idle' | 'running' | 'awaiting_input' | 'exited';

/** One row from GET /api/terminal/sessions. */
export interface TerminalSessionView {
  id: string;
  title: string;
  owner: TerminalOwner;
  status: TerminalStatus;
  exitCode: number | null;
  command: string | null;
}

/** The stripped tail plus the post-exit digest from the output route. */
export interface TerminalOutput {
  sessionId: string;
  status: TerminalStatus;
  exitCode: number | null;
  command: string | null;
  digest: string | null;
  durationMs: number | null;
  text: string;
}

/** Effective assistant runtime/engine id chosen by the server. */
export type AgentRuntime = string;

/** Saved assistant runtime preference: auto, builtin, opencode or an external engine id. */
export type AgentRuntimePreference = string;

/** Tool interface the assistant sees: the MCP bridge, Code Mode, the fnscope CLI, or both. */
export type ToolMode = 'mcp' | 'code' | 'cli' | 'both';

/** Declared capabilities of one agent engine. */
export interface AgentEngineCapabilities {
  streaming: boolean;
  thoughts: boolean;
  permissions: boolean;
  uiTools: boolean;
  images: boolean;
  resume: boolean;
}

/** One engine entry returned by GET /api/agent/engines. */
export interface AgentEngineDescriptor {
  id: string;
  name: string;
  source: string;
  version: string;
  active: boolean;
  available: boolean;
  binary?: string;
  reason?: string;
  capabilities: AgentEngineCapabilities;
}

/** Engine registry response. */
export interface AgentEnginesResponse {
  active: string;
  preference: string;
  envForced: boolean;
  engines: AgentEngineDescriptor[];
}

/** One curated or custom engine in the setup catalog. */
export interface CuratedAgentEngine {
  id: string;
  name: string;
  description: string;
  source: string;
  command: string;
  package?: string;
  installKind: string;
  installHint: string;
  curated: boolean;
  custom: boolean;
  installed: boolean;
  available: boolean;
  active: boolean;
  capabilities: AgentEngineCapabilities;
}

/** One selectable model with advertised thinking variants. */
export interface AgentModelOption {
  id: string;
  label: string;
  /** Provider group label shown in the picker (for example `OpenCode`). */
  provider?: string;
  /** Where the model is served: `opencode` or `provider`. */
  source?: 'opencode' | 'provider' | string;
  /** True when the engine reports zero input and output cost. */
  free?: boolean;
  vision: boolean;
  thinking: string[];
}

/** Response of GET /api/agent/catalog. */
export interface AgentCatalogResponse {
  engines: CuratedAgentEngine[];
  models: AgentModelOption[];
  current: { model: string; thinking: string; source?: string };
}

/** One engine-session binding for a conversation. */
export interface EngineSessionBinding {
  engineId: string;
  externalSessionId: string;
  directory: string;
  updatedAt: string;
}

/** Response of GET /api/scopes/{id}/assistant/engine. */
export interface AssistantEngineInfo {
  assistantSessionId: string | null;
  engineId: string;
  engine?: AgentEngineDescriptor | null;
  session: EngineSessionBinding | null;
  sessions: EngineSessionBinding[];
}

/** Health payload; assistant setup is separate from server liveness. */
export interface HealthStatus {
  ok: boolean;
  tool: string;
  assistant?: {
    configured: boolean;
    agentRuntime?: AgentRuntime;
    opencodeAvailable?: boolean;
  };
}

/** Where the effective AI settings came from. */
export type AiSource = 'saved' | 'environment' | 'defaults';

/** Masked view of one reusable OpenAI-compatible provider profile. */
export interface ProviderProfile {
  id: string;
  name: string;
  baseUrl: string;
  apiKeySet: boolean;
  apiKeyHint: string | null;
  loopback: boolean;
  model: string;
  thinking: string;
  models: string[];
  active: boolean;
}

/** Create/update payload for one provider profile. */
export interface ProviderProfileUpdate {
  name: string;
  baseUrl: string;
  apiKey?: string;
  clearApiKey?: boolean;
  model: string;
  thinking?: string;
  models?: string[];
  activate?: boolean;
}

/** Response from fetching `/models` for a saved or draft provider profile. */
export interface ProviderModelsResult {
  ok: boolean;
  models: AgentModelOption[];
  profile?: ProviderProfile;
  error?: string;
}

/** Browser-safe AI settings; the key itself is never returned. */
export interface AiSettings {
  configured: boolean;
  baseUrl: string;
  model: string;
  /** Saved reasoning/thinking variant; empty means provider default. */
  thinking?: string;
  /** Model source: empty/provider or `opencode`. */
  modelSource?: string;
  /** Server-derived model capability; absent on older servers. */
  vision?: boolean;
  apiKeySet: boolean;
  apiKeyHint: string | null;
  enrichScans: boolean;
  source: AiSource;
  /** Prompt budget persisted in ai.json; defaults to 200000 on newer files. */
  tokenCeiling: AssistantTokenCeiling;
  /** Culture-note compaction mode persisted in ai.json. */
  compactionMode: AssistantCompactionMode;
  /** Effective assistant runtime reported by the server. */
  agentRuntime?: AgentRuntime;
  /** Saved runtime preference: auto, opencode or builtin. */
  agentRuntimePreference?: AgentRuntimePreference;
  /** True when the server discovered an OpenCode binary. */
  opencodeAvailable?: boolean;
  /** Display path of the discovered OpenCode binary. */
  opencodeBinary?: string;
  /** Why OpenCode is unavailable, when it is. */
  opencodeReason?: string | null;
  /** Effective tool interface for assistant turns; defaults to MCP. */
  toolMode: ToolMode;
  /** True when FNSCOPE_OPENCODE_TOOL_MODE overrides the saved tool mode. */
  toolModeEnvOverride?: boolean;
  /** `provider/model` forced by FNSCOPE_OPENCODE_MODEL, when set. */
  opencodeModelEnvOverride?: string | null;
  /** True when the fnscope CLI binary resolved for CLI/Both turns. */
  cliAvailable?: boolean;
  /** Resolved fnscope executable path; empty when unresolved. */
  cliBinary?: string;
  /** Why the CLI binary is unavailable, when it is. */
  cliReason?: string | null;
  /** Saved reusable provider profiles (keys masked). */
  profiles?: ProviderProfile[];
  /** Currently active provider profile id, empty when none is selected. */
  activeProfileId?: string;
  error?: string;
}

/** Update payload; a blank key preserves the saved one. */
export interface AiSettingsUpdate {
  baseUrl: string;
  model: string;
  /** Empty/default clears the saved thinking variant. */
  thinking?: string;
  /** Model source: `provider` or `opencode`; omitted preserves the saved value. */
  modelSource?: string;
  apiKey?: string;
  clearApiKey?: boolean;
  enrichScans: boolean;
  tokenCeiling: AssistantTokenCeiling;
  compactionMode: AssistantCompactionMode;
  agentRuntime?: AgentRuntimePreference;
  /** Tool interface to persist; omitted preserves the saved value. */
  toolMode?: ToolMode;
}

/** Result of one tiny model request. */
export interface AiTestResult {
  ok: boolean;
  message?: string;
  error?: string;
  latencyMs: number;
}

/** How a watcher reacts to a check verdict. */
export type WatcherMode = 'nudge' | 'auto_continue' | 'audit_only';

/** One manual-check outcome; a malformed server answer reads as halt. */
export type WatcherVerdict = 'continue' | 'nudge' | 'halt' | 'complete';

/** One finding stored by a watcher run; `key` is stable across re-runs. */
export interface WatcherFinding {
  key: string;
  severity: 'error' | 'warn' | 'info';
  title: string;
  detail: string;
}

/** One open finding from `GET /api/scopes/{id}/findings`. */
export interface ScopeFinding extends WatcherFinding {
  watcherId: string;
  createdAt: string;
}

/** Body of `GET /api/scopes/{id}/findings`. */
export interface ScopeFindingsResponse {
  findings: ScopeFinding[];
}

/** One watcher profile as the server returns it (camelCase view). */
export interface WatcherProfileView {
  id: string;
  name: string;
  enabled: boolean;
  engineId: string;
  model?: string | null;
  thinking?: string | null;
  instructions: string;
  allowedTools: string[];
  mode: WatcherMode;
  countdownSeconds: number;
  presenceAware: boolean;
  maxConsecutiveTurns: number;
  sessionPolicy: string;
  createdAt: string;
  updatedAt: string;
}

/** One pending auto-continue countdown as the server reports it. */
export interface WatcherCountdown {
  watcherId: string;
  state: 'running' | 'paused' | string;
  remainingSeconds: number;
  totalSeconds: number;
  prompt: string;
}

/** Why a pending auto-continue stopped; shown so every stop wakes the human. */
export interface WatcherStop {
  reason: string;
  message: string;
  at: string;
}

/** One profile joined with this project's enablement and last run state. */
export interface WatcherScopeView {
  profile: WatcherProfileView;
  enabled: boolean;
  lastSessionId?: string;
  consecutiveTurns: number;
  lastFinding?: string;
  countdown?: WatcherCountdown;
  stop?: WatcherStop;
}

/** Actions the human can take on one pending auto-continue countdown. */
export type WatcherCountdownAction = 'pause' | 'resume' | 'cancel' | 'take_over';

/** Body of POST /api/scopes/{id}/watchers/{watcher_id}/countdown. */
export interface WatcherCountdownResponse {
  ok: boolean;
  countdown?: WatcherCountdown;
  prompt?: string;
}

/** Body of GET /api/watchers. */
export interface WatcherProfileListResponse {
  watchers: WatcherProfileView[];
}

/** Body of GET /api/scopes/{id}/watchers. */
export interface WatcherScopeListResponse {
  watchers: WatcherScopeView[];
}

/** Body of POST /api/scopes/{id}/watchers/{watcher_id}/run. */
export interface WatcherRunResponse {
  ok: boolean;
  verdict: WatcherVerdict;
  rationale: string;
  nextPrompt?: string;
  findings: WatcherFinding[];
  sessionId?: string;
}

/** One watcher's read-only transcript and mapped engine session. */
export interface WatcherSessionResponse {
  watcherId: string;
  /** Persistent owner session metadata; null until the watcher first runs or chats. */
  session: AssistantSessionView | null;
  messages: AssistantArchiveMessage[];
  /** Agent session row used for event projection; null before a registered turn. */
  agentSession: AgentSessionView | null;
}

/** Body of POST /api/scopes/{id}/watchers/{watcher_id}/chat. */
export interface WatcherChatResponse extends WatcherSessionResponse {
  ok: boolean;
}

/** All-optional body for PUT /api/watchers/{id}; omitted fields keep their value. */
export interface WatcherProfileUpdate {
  name?: string;
  engineId?: string;
  model?: string;
  thinking?: string;
  instructions?: string;
  allowedTools?: string[];
  mode?: WatcherMode;
  countdownSeconds?: number;
  presenceAware?: boolean;
  maxConsecutiveTurns?: number;
}

/** Inclusive one-based source line span for an anchored annotation. */
export interface AnnotationLineRange {
  start: number;
  end: number;
}

/** Optional sub-target an annotation pins: step, field or source line range. */
export interface AnnotationAnchor {
  afterStep?: string;
  field?: string;
  lineRange?: AnnotationLineRange;
}

/** One issue from the internal five-check Blueprint inspection model. */
export interface BlueprintIssue {
  id: string;
  rule: string;
  severity: 'error' | 'warning' | 'info';
  title: string;
  detail: string;
  targetKind: string;
  targetId: string;
  targetName?: string;
  anchor?: AnnotationAnchor;
  autoFixable: boolean;
  patch?: BlueprintPatch;
}

/** Result of POST /api/scopes/{id}/blueprint/inspect. */
export interface BlueprintInspection {
  issues: BlueprintIssue[];
  checked: BlueprintChecked;
  unreviewedChanges: number;
  activeAnnotations: number;
}

/** Result of POST /api/scopes/{id}/blueprint/inspect/fix. */
export interface BlueprintInspectFixResult {
  inspection: BlueprintInspection;
  applied: string[];
  skipped: string[];
}

/** Result of POST /api/scopes/{id}/blueprint/inspect/annotations. */
export interface BlueprintInspectAnnotateResult {
  inspection: BlueprintInspection;
  annotations: import('./annotations').Annotation[];
  skipped: string[];
}
