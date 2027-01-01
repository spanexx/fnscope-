/**
 * Locked manifest and API shapes from docs/contract/rust-api.md, plus the
 * additive scope descriptor that the workspace server lists.
 */
import type { BlueprintChecked, BlueprintPatch } from '../blueprints/blueprintCheck';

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

/** One fnscope-native artifact mutation (blueprint, schema, draft, goal, skill, annotation). */
export interface SourceControlArtifactView {
  id: string;
  projectId: string;
  kind: string;
  artifactId: string;
  title: string;
  changeKind: string;
  subtitle: string;
  diffText?: string;
  source: string;
  reviewedAt?: string;
  /** Goal proposals wait for approval in the GOAL.md inspector, not the drawer. */
  pendingApproval?: boolean;
  createdAt: string;
}

/** Counts shown in the status bar badge and drawer header. */
export interface SourceControlCounts {
  changedFiles: number;
  changedBlueprints: number;
  pending: number;
  total: number;
}

/** Unified Source Control view: file/function ledger plus artifact changes. */
export interface SourceControlResponse extends GraphChangesResponse {
  artifacts: SourceControlArtifactView[];
  counts: SourceControlCounts;
}

