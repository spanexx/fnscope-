import { graphSummary } from './graph/graph';
import type {
  AgentEngineDescriptor,
  AgentEnginesResponse,
  AgentSessionInteractionMode,
  AgentSessionKind,
  AgentSessionListResponse,
  AgentSessionView,
  AgentTraceEntry,
  AiSettings,
  AssistantEngineInfo,
  AiSettingsUpdate,
  AiTestResult,
  ProviderModelsResult,
  ProviderProfile,
  ProviderProfileUpdate,
  AssistantAction,
  AssistantArchiveMessage,
  AssistantCompactionMode,
  AssistantMessageStatus,
  AssistantRequest,
  AssistantResponse,
  AssistantSessionResponse,
  AssistantSessionView,
  AssistantTokenCeiling,
  AssistantTurnStatusResponse,
  AssistantUsage,
  BlueprintInspectAnnotateResult,
  BlueprintInspectFixResult,
  BlueprintInspection,
  CreateProjectPayload,
  DraftFnRecord,
  EnvRuntime,
  FnGraph,
  FnRecord,
  FilePeekView,
  GraphChangeEventView,
  GraphChangesResponse,
  GraphFunctionChangeView,
  HealthStatus,
  InvokeMode,
  InvokeReceiver,
  InvokeRequest,
  InvokeResponse,
  InvokeStage,
  ProjectBlueprint,
  ScopeDescriptor,
  ScopeEventsResponse,
  SessionPendingInput,
  ScopeLanguage,
  ScopeList,
  ScopeListResult,
  SchemaRecord,
  SymbolTraceView,
  TerminalOutput,
  TerminalOwner,
  TerminalSessionView,
  TerminalStatus,
  ToolManifestEntry,
  ScopeFinding,
  WatcherChatResponse,
  WatcherCountdown,
  WatcherCountdownAction,
  WatcherCountdownResponse,
  WatcherFinding,
  WatcherMode,
  WatcherProfileListResponse,
  WatcherProfileUpdate,
  WatcherProfileView,
  WatcherRunResponse,
  WatcherScopeListResponse,
  WatcherScopeView,
  WatcherSessionResponse,
  WatcherStop,
  WatcherVerdict,
} from './types/index';
import { normalizeDraftRecord } from './drafts/index';
import { normalizeTurnId, normalizeTurnStatus } from './assistant/turns';
import { normalizeToolMode } from './assistant/toolMode';
import { normalizeGeneratePlan, type GeneratePlan } from './blueprints/codegen';
import { normalizeSchemaLinks, type FunctionSchemaLink } from './schemas/schemaLinks';
import { normalizeSchemaRecord } from './schemas/schema';
import { normalizeBlueprintCheck, type BlueprintCheckResult, type BlueprintPatch } from './blueprints/blueprintCheck';
import {
  normalizeBlueprintInspectAnnotate,
  normalizeBlueprintInspection,
  normalizeBlueprintInspectFix,
} from './blueprints/blueprintInspect';
import {
  normalizeSkill,
  normalizeSkillList,
  normalizeGoalDetail,
  normalizeGoalList,
  normalizeGoalRecord,
  normalizeGoalRevision,
  normalizeGoalState,
  normalizePlanList,
  normalizePlanRecord,
  type SkillListResult,
  type SkillRecord,
  type GoalDetailResult,
  type GoalListResult,
  type GoalRecord,
  type GoalRevision,
  type GoalState,
  type PlanRecord,
} from './goals/goals';
import {
  normalizeTypeDefinition,
  normalizeTypeList,
  type TypeDefinition,
} from './types/typeDefs';
import {
  normalizeAnnotation,
  normalizeAnnotationList,
  normalizeAnnotationReply,
  type Annotation,
  type AnnotationListResult,
  type AnnotationReply,
} from './annotations/annotations';
import {
  normalizeChangeBlueprint,
  normalizeChangeList,
  type ChangeBlueprint,
  type ChangeListResult,
  type ChangePreviewRequest,
} from './blueprints/changeBlueprints';

const SCOPES_URL = '/api/scopes';
const DEFAULT_GRAPH_URL = '/api/fn-graph.json';

/**
 * Stable marker string: survives identifier minification and proves the
 * repaired-object-arg path is present in the built bundle.
 */
export const OBJECT_ARG_MARKER = 'fnscope:repaired-object-arg';

/** HTTP failure with the status kept for the compatibility fallback decision. */
export class ApiError extends Error {
  readonly status: number;
  /** Parsed JSON error body, when the server returned one (409 referrers). */
  readonly body?: unknown;

  constructor(message: string, status: number, body?: unknown) {
    super(message);
    this.name = 'ApiError';
    this.status = status;
    this.body = body;
  }
}

async function requestJson(url: string, init?: RequestInit): Promise<unknown> {
  const response = await fetch(url, {
    headers: { Accept: 'application/json' },
    ...init,
  });
  if (!response.ok) {
    throw new ApiError(`${url} returned HTTP ${response.status}`, response.status);
  }
  const text = await response.text();
  try {
    return JSON.parse(text);
  } catch {
    throw new SyntaxError(`${url} did not return JSON`);
  }
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value);
}

function asString(value: unknown, fallback = ''): string {
  return typeof value === 'string' ? value : fallback;
}

function asNumber(value: unknown, fallback = 0): number {
  return typeof value === 'number' && Number.isFinite(value) ? value : fallback;
}

function firstDefined(...values: unknown[]): unknown {
  return values.find((value) => value !== undefined && value !== null);
}

function normalizeInvokeMode(value: unknown): InvokeMode | null {
  const mode = asString(value).toLowerCase();
  if (mode === 'node') return 'node';
  if (mode === 'python') return 'python';
  if (mode === 'go') return 'go';
  if (mode === 'rust') return 'rust';
  if (mode === 'simulate') return 'simulate';
  return null;
}

function normalizeLanguages(value: unknown): ScopeLanguage[] {
  if (!Array.isArray(value)) return [];
  const counts = new Map<string, number>();
  for (const entry of value) {
    if (typeof entry === 'string' && entry) {
      counts.set(entry, (counts.get(entry) || 0) + 1);
    } else if (isRecord(entry)) {
      const name = asString(entry.name ?? entry.language).trim();
      if (name) counts.set(name, asNumber(entry.count, 0));
    }
  }
  return [...counts.entries()]
    .map(([name, count]) => ({ name, count }))
    .sort((a, b) => b.count - a.count || a.name.localeCompare(b.name));
}

function normalizeBlueprint(value: unknown): ProjectBlueprint | undefined {
  if (!isRecord(value)) return undefined;
  const name = asString(value.name).trim();
  const language = asString(value.language).trim();
  if (!name || !language) return undefined;

  const blueprint: ProjectBlueprint = { name, language };
  const framework = asString(value.framework).trim();
  if (framework) blueprint.framework = framework;
  const database = asString(value.database).trim();
  if (database) blueprint.database = database;
  const notes = asString(value.notes).trim();
  if (notes) blueprint.notes = notes;
  return blueprint;
}

function normalizeScope(value: unknown): ScopeDescriptor | null {
  if (!isRecord(value)) return null;
  const id = asString(value.id).trim();
  if (!id) return null;

  const counts = isRecord(value.counts) ? value.counts : {};
  const blueprint = normalizeBlueprint(value.blueprint);
  return {
    id,
    label: asString(value.label, id) || id,
    note: asString(value.note),
    rootDir: asString(
      firstDefined(value.rootDir, value.displayRoot, value.root, value.scanRoot) as unknown
    ),
    functionCount: asNumber(
      firstDefined(value.functionCount, value.functions, counts.functions)
    ),
    fileCount: asNumber(firstDefined(value.fileCount, value.files, counts.files)),
    languages: normalizeLanguages(value.languages),
    generatedAt: typeof value.generatedAt === 'string' ? value.generatedAt : null,
    available: value.available !== false,
    invokeMode: normalizeInvokeMode(firstDefined(value.invokeMode, value.invoke_mode)),
    defaultFunctionId: asString(firstDefined(value.defaultFunctionId, value.defaultFunction)) || null,
    error: typeof value.error === 'string' ? value.error : null,
    compatibility: false,
    removable: value.removable === true,
    ...(blueprint ? { blueprint } : {}),
  };
}

/**
 * Validate the additive scope list instead of trusting an arbitrary payload. An
 * empty list is a real workspace with no projects yet, not a missing route.
 */
export function normalizeScopeList(raw: unknown): ScopeList {
  const entries = Array.isArray(raw)
    ? raw
    : isRecord(raw) && Array.isArray(raw.scopes)
      ? raw.scopes
      : null;
  if (!entries) {
    throw new Error('/api/scopes did not return a scope list');
  }

  const requestedDefault = isRecord(raw)
    ? asString(firstDefined(raw.defaultScope, raw.default_scope))
    : '';
  const scopes = entries
    .map(normalizeScope)
    .filter((scope): scope is ScopeDescriptor => scope !== null);
  if (entries.length > 0 && scopes.length === 0) {
    throw new Error('/api/scopes returned no usable scope descriptors');
  }
  if (scopes.length === 0) {
    return { scopes: [], defaultScope: requestedDefault || 'default' };
  }

  const defaultScope = scopes.some((scope) => scope.id === requestedDefault)
    ? requestedDefault
    : scopes[0].id;

  return { scopes, defaultScope };
}

function displayRootName(rootDir: string): string {
  const trimmed = String(rootDir || '').replace(/[\\/]+$/, '');
  const parts = trimmed.split(/[\\/]/).filter(Boolean);
  return parts[parts.length - 1] || 'fnscope workspace';
}

/** Build the one-scope descriptor used when /api/scopes is absent. */
export function scopeListFromGraph(graph: FnGraph): ScopeList {
  const summary = graphSummary(graph);
  const rootDir = asString(graph.rootDir);
  return {
    scopes: [
      {
        id: 'default',
        label: displayRootName(rootDir),
        note: 'Single-scope compatibility API',
        rootDir,
        functionCount: summary.functionCount,
        fileCount: summary.fileCount,
        languages: summary.languages,
        generatedAt: typeof graph.generatedAt === 'string' ? graph.generatedAt : null,
        available: true,
        invokeMode: null,
        defaultFunctionId: null,
        compatibility: true,
      },
    ],
    defaultScope: 'default',
  };
}

function assertGraph(raw: unknown, url: string): FnGraph {
  if (!isRecord(raw) || !Array.isArray(raw.functions)) {
    throw new SyntaxError(`${url} is not an fnscope manifest`);
  }
  return raw as unknown as FnGraph;
}

/** Only an absent route or a non-JSON response may fall back to the old API. */
function isMissingScopesRoute(error: unknown): boolean {
  if (error instanceof ApiError) return error.status === 404 || error.status === 405;
  return error instanceof SyntaxError;
}

function isAbort(error: unknown): boolean {
  return error instanceof DOMException && error.name === 'AbortError';
}

/** Removes one scanned project from the store; source files are untouched. */
export async function removeScope(scopeId: string, signal?: AbortSignal): Promise<void> {
  await requestJsonDetailed(`${SCOPES_URL}/${encodeURIComponent(scopeId)}`, {
    method: 'DELETE',
    signal,
  });
}

/** Scans a local folder (or a file's folder) and returns the registered scope id. */
export async function openWorkspace(path: string, signal?: AbortSignal): Promise<string | null> {
  const raw = await requestJsonDetailed('/api/workspace/open', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ path }),
    signal,
  });
  if (!isRecord(raw) || raw.ok !== true) {
    throw new SyntaxError('/api/workspace/open did not return a scan result');
  }
  return typeof raw.scopeId === 'string' ? raw.scopeId : null;
}

/** Rebuilds the server's scope registry after an out-of-process scan. */
export async function refreshWorkspace(signal?: AbortSignal): Promise<void> {
  await requestJsonDetailed('/api/workspace/refresh', { method: 'POST', signal });
}

/**
 * Fetch /api/scopes, falling back to /api/fn-graph.json only when the route is
 * absent. Any other server error, including a valid empty list, is not hidden.
 */
export async function fetchScopeList(signal?: AbortSignal): Promise<ScopeListResult> {
  try {
    const raw = await requestJson(SCOPES_URL, { signal });
    return { list: normalizeScopeList(raw), compatibility: false };
  } catch (error) {
    if (isAbort(error)) throw error;
    if (!isMissingScopesRoute(error)) throw error;

    const raw = await requestJson(DEFAULT_GRAPH_URL, { signal });
    const graph = assertGraph(raw, DEFAULT_GRAPH_URL);
    const list = scopeListFromGraph(graph);
    return {
      list,
      compatibility: true,
      prefetchedScopeId: list.defaultScope,
      prefetched: graph,
    };
  }
}

function graphUrl(scope: ScopeDescriptor): string {
  if (scope.compatibility) return DEFAULT_GRAPH_URL;
  return `${SCOPES_URL}/${encodeURIComponent(scope.id)}/fn-graph.json`;
}

function invokeUrl(scope: ScopeDescriptor): string {
  if (scope.compatibility) return '/api/invoke';
  return `${SCOPES_URL}/${encodeURIComponent(scope.id)}/invoke`;
}

/** Load one scope's manifest; never substitute another scope's graph. */
export async function fetchScopeGraph(
  scope: ScopeDescriptor,
  signal?: AbortSignal
): Promise<FnGraph> {
  const url = graphUrl(scope);
  const raw = await requestJson(url, { signal });
  return assertGraph(raw, url);
}

function schemasUrl(scope: ScopeDescriptor): string | null {
  if (scope.compatibility) return null;
  return `${SCOPES_URL}/${encodeURIComponent(scope.id)}/schemas`;
}

/**
 * Load one scope's schemas. A legacy server without the route reads as an empty
 * list; any other failure is real and must not be hidden.
 */
export async function fetchSchemas(
  scope: ScopeDescriptor,
  signal?: AbortSignal
): Promise<SchemaRecord[]> {
  const url = schemasUrl(scope);
  if (!url) return [];
  try {
    const raw = await requestJson(url, { signal });
    const list = isRecord(raw) && Array.isArray(raw.schemas) ? raw.schemas : [];
    return list
      .map((entry) => normalizeSchemaRecord(entry))
      .filter((schema): schema is SchemaRecord => Boolean(schema));
  } catch (error) {
    if (isAbort(error)) throw error;
    if (error instanceof ApiError && (error.status === 404 || error.status === 405)) return [];
    throw error;
  }
}

function schemaLinksUrl(scope: ScopeDescriptor): string | null {
  if (scope.compatibility) return null;
  return `${SCOPES_URL}/${encodeURIComponent(scope.id)}/schema-links`;
}

/**
 * Load the touchpoints from the last scan. A legacy server without the route
 * reads as no links; every other failure is real and must not be hidden.
 */
export async function fetchSchemaLinks(
  scope: ScopeDescriptor,
  signal?: AbortSignal
): Promise<FunctionSchemaLink[]> {
  const url = schemaLinksUrl(scope);
  if (!url) return [];
  try {
    const raw = await requestJson(url, { signal });
    const list = isRecord(raw) && Array.isArray(raw.links) ? raw.links : [];
    return normalizeSchemaLinks(list);
  } catch (error) {
    if (isAbort(error)) throw error;
    if (error instanceof ApiError && (error.status === 404 || error.status === 405)) return [];
    throw error;
  }
}

function schemaFromResponse(raw: unknown, url: string): SchemaRecord {
  const schema = normalizeSchemaRecord(isRecord(raw) ? raw.schema : null);
  if (!schema) throw new Error(`${url} did not return a schema`);
  return schema;
}

/** Create a schema from the same body the HTTP route accepts. */
export async function createSchema(
  scope: ScopeDescriptor,
  payload: unknown,
  signal?: AbortSignal
): Promise<SchemaRecord> {
  const url = schemasUrl(scope);
  if (!url) throw new Error('schemas are unavailable in compatibility mode');
  const raw = await requestJsonDetailed(url, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(payload),
    signal,
  });
  return schemaFromResponse(raw, url);
}

/** Replace one schema; the payload carries every existing id. */
export async function updateSchema(
  scope: ScopeDescriptor,
  schemaId: string,
  payload: unknown,
  signal?: AbortSignal
): Promise<SchemaRecord> {
  const base = schemasUrl(scope);
  if (!base) throw new Error('schemas are unavailable in compatibility mode');
  const url = `${base}/${encodeURIComponent(schemaId)}`;
  const raw = await requestJsonDetailed(url, {
    method: 'PUT',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(payload),
    signal,
  });
  return schemaFromResponse(raw, url);
}

/** Delete one schema; a 409 keeps the parsed referrer body on ApiError. */
export async function deleteSchema(
  scope: ScopeDescriptor,
  schemaId: string,
  signal?: AbortSignal
): Promise<void> {
  const base = schemasUrl(scope);
  if (!base) throw new Error('schemas are unavailable in compatibility mode');
  await requestJsonDetailed(`${base}/${encodeURIComponent(schemaId)}`, {
    method: 'DELETE',
    signal,
  });
}

function draftsUrl(scope: ScopeDescriptor): string | null {
  if (scope.compatibility) return null;
  return `${SCOPES_URL}/${encodeURIComponent(scope.id)}/drafts`;
}

/**
 * Load one scope's draft functions. A legacy server without the route reads as
 * an empty list; any other failure is real and must not be hidden.
 */
export async function fetchDrafts(
  scope: ScopeDescriptor,
  signal?: AbortSignal
): Promise<DraftFnRecord[]> {
  const url = draftsUrl(scope);
  if (!url) return [];
  try {
    const raw = await requestJson(url, { signal });
    const list = isRecord(raw) && Array.isArray(raw.drafts) ? raw.drafts : [];
    return list
      .map((entry) => normalizeDraftRecord(entry))
      .filter((draft): draft is DraftFnRecord => Boolean(draft));
  } catch (error) {
    if (isAbort(error)) throw error;
    if (error instanceof ApiError && (error.status === 404 || error.status === 405)) return [];
    throw error;
  }
}

function draftFromResponse(raw: unknown, url: string): DraftFnRecord {
  const draft = normalizeDraftRecord(isRecord(raw) ? raw.draft : null);
  if (!draft) throw new Error(`${url} did not return a draft`);
  return draft;
}

/** Create a draft from the same body the HTTP route accepts. */
export async function createDraft(
  scope: ScopeDescriptor,
  payload: unknown,
  signal?: AbortSignal
): Promise<DraftFnRecord> {
  const url = draftsUrl(scope);
  if (!url) throw new Error('drafts are unavailable in compatibility mode');
  const raw = await requestJsonDetailed(url, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(payload),
    signal,
  });
  return draftFromResponse(raw, url);
}

/** Replace one draft; the payload carries every existing id and stamps each edge. */
export async function updateDraft(
  scope: ScopeDescriptor,
  fnId: string,
  payload: unknown,
  signal?: AbortSignal
): Promise<DraftFnRecord> {
  const base = draftsUrl(scope);
  if (!base) throw new Error('drafts are unavailable in compatibility mode');
  const url = `${base}/${encodeURIComponent(fnId)}`;
  const raw = await requestJsonDetailed(url, {
    method: 'PUT',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(payload),
    signal,
  });
  return draftFromResponse(raw, url);
}

/** Delete one draft; a missing id surfaces as a 404 from the server. */
export async function deleteDraft(
  scope: ScopeDescriptor,
  fnId: string,
  signal?: AbortSignal
): Promise<void> {
  const base = draftsUrl(scope);
  if (!base) throw new Error('drafts are unavailable in compatibility mode');
  await requestJsonDetailed(`${base}/${encodeURIComponent(fnId)}`, {
    method: 'DELETE',
    signal,
  });
}

function generateUrl(scope: ScopeDescriptor): string | null {
  if (scope.compatibility) return null;
  return `${SCOPES_URL}/${encodeURIComponent(scope.id)}/generate`;
}

/**
 * Plan or apply path-safe code generation. A dry run writes nothing; an apply
 * writes and re-scans server-side. HTTP failures keep their ApiError body.
 */
export async function generateCode(
  scope: ScopeDescriptor,
  options: { dryRun: boolean; overwrite?: boolean },
  signal?: AbortSignal
): Promise<GeneratePlan> {
  const url = generateUrl(scope);
  if (!url) throw new Error('code generation is unavailable in compatibility mode');
  const payload: Record<string, unknown> = { dryRun: options.dryRun === true };
  if (options.overwrite !== undefined) payload.overwrite = options.overwrite === true;
  const raw = await requestJsonDetailed(url, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(payload),
    signal,
  });
  return normalizeGeneratePlan(raw);
}

function blueprintCheckUrl(scope: ScopeDescriptor): string | null {
  if (scope.compatibility) return null;
  return `${SCOPES_URL}/${encodeURIComponent(scope.id)}/blueprint/check`;
}

/**
 * Run the read-only blueprint audit. A legacy scope has no blueprint route, so it
 * reads as an empty check; every real HTTP failure keeps its ApiError and status.
 */
export async function fetchBlueprintCheck(
  scope: ScopeDescriptor,
  signal?: AbortSignal
): Promise<BlueprintCheckResult> {
  const url = blueprintCheckUrl(scope);
  if (!url) return normalizeBlueprintCheck(null);
  const raw = await requestJsonDetailed(url, { method: 'POST', signal });
  return normalizeBlueprintCheck(raw);
}

function blueprintInspectUrl(scope: ScopeDescriptor, suffix = ''): string {
  if (scope.compatibility) {
    throw new Error('Blueprint inspection is unavailable in compatibility mode');
  }
  return `${SCOPES_URL}/${encodeURIComponent(scope.id)}/blueprint/inspect${suffix}`;
}

/** Runs the internal five-check Blueprint inspection; read-only. */
export async function fetchBlueprintInspect(
  scope: ScopeDescriptor,
  signal?: AbortSignal
): Promise<BlueprintInspection> {
  const raw = await requestJsonDetailed(blueprintInspectUrl(scope), {
    method: 'POST',
    signal,
  });
  return normalizeBlueprintInspection(raw);
}

/** Applies selected deterministic repairs and returns the refreshed inspection. */
export async function applyBlueprintInspectFixes(
  scope: ScopeDescriptor,
  issueIds: string[],
  signal?: AbortSignal
): Promise<BlueprintInspectFixResult> {
  const raw = await requestJsonDetailed(blueprintInspectUrl(scope, '/fix'), {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ issueIds }),
    signal,
  });
  return normalizeBlueprintInspectFix(raw);
}

/** Creates durable agent-authored annotation notes for selected review issues. */
export async function createBlueprintInspectAnnotations(
  scope: ScopeDescriptor,
  issueIds: string[],
  signal?: AbortSignal
): Promise<BlueprintInspectAnnotateResult> {
  const raw = await requestJsonDetailed(blueprintInspectUrl(scope, '/annotations'), {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ issueIds }),
    signal,
  });
  return normalizeBlueprintInspectAnnotate(raw);
}

/** Reads the workspace-wide breadcrumb trace for one symbol. */
export async function fetchSymbolBreadcrumbs(
  scope: ScopeDescriptor,
  symbol: string,
  file?: string,
  signal?: AbortSignal
): Promise<SymbolTraceView> {
  if (scope.compatibility) {
    return {
      ok: false,
      symbol,
      definitions: [],
      exports: [],
      callers: [],
      external: 0,
      indirect: 0,
      untrusted: false,
    };
  }
  const params = new URLSearchParams({ symbol });
  if (file) params.set('file', file);
  const url = `${SCOPES_URL}/${encodeURIComponent(scope.id)}/breadcrumbs?${params.toString()}`;
  const raw = await requestJson(url, { signal });
  if (!isRecord(raw) || typeof raw.symbol !== 'string') {
    throw new SyntaxError('breadcrumb response is malformed');
  }
  return raw as unknown as SymbolTraceView;
}

/** Reads one file from any registered root so a breadcrumb can jump to it. */
export async function fetchFilePeek(
  scope: ScopeDescriptor,
  path: string,
  line: number,
  root?: string,
  signal?: AbortSignal
): Promise<FilePeekView> {
  const params = new URLSearchParams({ path, line: String(Math.max(1, line)) });
  if (root) params.set('root', root);
  const url = `${SCOPES_URL}/${encodeURIComponent(scope.id)}/file?${params.toString()}`;
  const raw = await requestJsonDetailed(url, { signal });
  if (!isRecord(raw) || typeof raw.text !== 'string') {
    throw new SyntaxError('file response is malformed');
  }
  return raw as unknown as FilePeekView;
}

/**
 * Apply one deterministic finding patch through the existing write route. The check
 * route is read-only; this is the only write path and only runs on a user click.
 */
export async function applyBlueprintPatch(
  scope: ScopeDescriptor,
  patch: BlueprintPatch
): Promise<void> {
  if (patch.resource === 'schema') {
    await updateSchema(scope, patch.id, patch.body);
    return;
  }
  if (patch.resource === 'draft') {
    await updateDraft(scope, patch.id, patch.body);
    return;
  }
  throw new Error(`Unsupported blueprint patch resource: ${String(patch.resource)}`);
}

/** Post to the selected scope's invoke route with the real response type. */
export async function invokeFunction(
  scope: ScopeDescriptor,
  fnId: string,
  args: unknown,
  receiver?: InvokeReceiver,
  live?: boolean | null,
  signal?: AbortSignal
): Promise<InvokeResponse> {
  const url = invokeUrl(scope);
  const payload: InvokeRequest = { fnId, args };
  if (receiver?.className) payload.className = receiver.className;
  if (receiver?.receiverArgs !== undefined) payload.receiverArgs = receiver.receiverArgs;
  if (live === true || live === false) payload.live = live;
  const raw = await requestJson(url, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(payload),
    signal,
  });
  return assertInvokeResponse(raw, url);
}

/** Validate the shared invoke envelope for both JSON and NDJSON routes. */
function assertInvokeResponse(raw: unknown, url: string): InvokeResponse {
  if (!isRecord(raw) || typeof raw.ok !== 'boolean') {
    throw new SyntaxError(`${url} did not return an InvokeResponse`);
  }
  return raw as unknown as InvokeResponse;
}

/**
 * Stream a run as NDJSON so the drawer can name the current server stage.
 * A server without the stream route answers with one JSON envelope instead.
 */
export async function invokeFunctionStream(
  scope: ScopeDescriptor,
  fnId: string,
  args: unknown,
  receiver?: InvokeReceiver,
  live?: boolean | null,
  onStage?: (stage: InvokeStage) => void,
  signal?: AbortSignal
): Promise<InvokeResponse> {
  const url = `${invokeUrl(scope)}/stream`;
  const payload: InvokeRequest = { fnId, args };
  if (receiver?.className) payload.className = receiver.className;
  if (receiver?.receiverArgs !== undefined) payload.receiverArgs = receiver.receiverArgs;
  if (live === true || live === false) payload.live = live;
  const response = await fetch(url, {
    method: 'POST',
    headers: {
      Accept: 'application/x-ndjson',
      'Content-Type': 'application/json',
    },
    body: JSON.stringify(payload),
    signal,
  });
  if (response.status === 404 || response.status === 405) {
    // Older servers expose only the JSON route; the request never ran there.
    return invokeFunction(scope, fnId, args, receiver, signal);
  }
  if (!response.ok) {
    throw new ApiError(`${url} returned HTTP ${response.status}`, response.status);
  }

  const contentType = response.headers.get('content-type') ?? '';
  if (!response.body || !contentType.includes('application/x-ndjson')) {
    const raw: unknown = await response.json();
    return assertInvokeResponse(raw, url);
  }

  const reader = response.body.getReader();
  const decoder = new TextDecoder();
  const finals: InvokeResponse[] = [];
  let buffer = '';

  const handleLine = (line: string) => {
    if (!line.trim()) return;
    let event: unknown;
    try {
      event = JSON.parse(line);
    } catch {
      throw new SyntaxError(`${url} returned a bad stream line`);
    }
    if (!isRecord(event)) return;
    const stage = typeof event.stage === 'string' ? event.stage : '';
    if (stage === 'done') {
      finals.push(assertInvokeResponse(event.response, url));
      return;
    }
    if (stage === 'failed') {
      throw new Error(typeof event.error === 'string' ? event.error : `${url} stream failed`);
    }
    if (stage === 'loading' || stage === 'preparing' || stage === 'running') {
      onStage?.(stage);
    }
  };

  for (;;) {
    const { done, value } = await reader.read();
    if (done) break;
    buffer += decoder.decode(value, { stream: true });
    let newline = buffer.indexOf('\n');
    while (newline >= 0) {
      handleLine(buffer.slice(0, newline));
      buffer = buffer.slice(newline + 1);
      newline = buffer.indexOf('\n');
    }
  }
  buffer += decoder.decode();
  handleLine(buffer);
  if (finals.length === 0) {
    throw new SyntaxError(`${url} stream ended before the response`);
  }
  return finals[0];
}

/**
 * Rebuild an inline object parameter from the sandbox's flat fields. Only the
 * single-object-parameter case is repaired; scalar calls pass through exactly.
 */
export function repairArgsForFn(
  fn: Pick<FnRecord, 'parameters'>,
  flatArgs: Record<string, unknown>
): { args: Record<string, unknown>; repaired: boolean } {
  const objectParams = (fn.parameters || []).filter(
    (param) => typeof param.type === 'string' && param.type.trim().startsWith('{')
  );
  if (objectParams.length !== 1) return { args: flatArgs, repaired: false };

  console.debug(OBJECT_ARG_MARKER, objectParams[0].name);
  const builtObject = buildObjectArg(objectParams[0].type, flatArgs);
  // Keep the flat keys too: the Node runner passes the whole args object as the
  // single first argument for one-parameter functions.
  return { args: { ...flatArgs, [objectParams[0].name]: builtObject }, repaired: true };
}

/** Keeps a readable server `error` message instead of only the HTTP status. */
async function requestJsonDetailed(url: string, init?: RequestInit): Promise<unknown> {
  const response = await fetch(url, {
    ...init,
    headers: { Accept: 'application/json', ...(init?.headers || {}) },
  });
  let raw: unknown = null;
  try {
    raw = await response.json();
  } catch {
    if (!response.ok) throw new ApiError(`${url} returned HTTP ${response.status}`, response.status);
    throw new SyntaxError(`${url} returned a non-JSON body`);
  }
  if (!response.ok) {
    const message = isRecord(raw) ? asString(raw.error, `${url} returned HTTP ${response.status}`) : `${url} returned HTTP ${response.status}`;
    throw new ApiError(message, response.status, raw);
  }
  return raw;
}

/** Create a stored project; the server writes the blueprint and never scans or scaffolds. */
export async function createProject(
  payload: CreateProjectPayload,
  signal?: AbortSignal
): Promise<{ scopeId: string; project: ProjectBlueprint }> {
  const raw = await requestJsonDetailed('/api/workspace/create', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(payload),
    signal,
  });
  if (!isRecord(raw) || raw.ok !== true) {
    const message =
      isRecord(raw) && typeof raw.error === 'string'
        ? raw.error
        : '/api/workspace/create did not create the project';
    throw new Error(message);
  }
  const project = normalizeBlueprint(raw.project);
  if (typeof raw.scopeId !== 'string' || !raw.scopeId || !project) {
    throw new SyntaxError('/api/workspace/create did not return a project');
  }
  return { scopeId: raw.scopeId, project };
}

/** Read the intended stack for one stored scope; a manifest-only scope has none. */
export async function fetchBlueprint(
  scopeId: string,
  signal?: AbortSignal
): Promise<ProjectBlueprint> {
  const url = `${SCOPES_URL}/${encodeURIComponent(scopeId)}/blueprint`;
  const raw = await requestJson(url, { signal });
  const blueprint = normalizeBlueprint(raw);
  if (!blueprint) throw new SyntaxError(`${url} did not return a blueprint`);
  return blueprint;
}

/** Read-only toolchain check; it reports PATH readiness and never installs anything. */
export async function probeEnvironment(signal?: AbortSignal): Promise<EnvRuntime[]> {
  const raw = await requestJson('/api/env/probe', { signal });
  if (!isRecord(raw) || raw.ok !== true || !Array.isArray(raw.runtimes)) {
    throw new SyntaxError('/api/env/probe did not return runtimes');
  }
  return raw.runtimes.filter(isRecord).map((runtime) => ({
    id: asString(runtime.id),
    label: asString(runtime.label, asString(runtime.id)),
    command: asString(runtime.command),
    ready: runtime.ready === true,
    version: typeof runtime.version === 'string' ? runtime.version : null,
  }));
}

/**
 * Tool-mode fields are additive: an older server omits them and means MCP.
 * Keeping one normalizer here means every read (get/save/reset) agrees.
 */
export function normalizeAiSettings(raw: unknown): AiSettings {
  const value = raw as AiSettings;
  const cliBinary = asString(value.cliBinary).trim();
  const cliReason = asString(value.cliReason).trim();
  const activeProfileId = asString(value.activeProfileId).trim();
  const profiles = Array.isArray(value.profiles)
    ? value.profiles
        .filter(isRecord)
        .map((entry): ProviderProfile => ({
          id: asString(entry.id).trim(),
          name: asString(entry.name).trim(),
          baseUrl: asString(entry.baseUrl).trim(),
          apiKeySet: entry.apiKeySet === true,
          apiKeyHint: typeof entry.apiKeyHint === 'string' ? entry.apiKeyHint : null,
          loopback: entry.loopback === true,
          model: asString(entry.model).trim(),
          thinking: asString(entry.thinking).trim(),
          models: Array.isArray(entry.models)
            ? entry.models.filter((item): item is string => typeof item === 'string' && item.trim().length > 0)
            : [],
          active: entry.active === true,
        }))
        .filter((profile) => profile.id.length > 0)
    : [];
  return {
    ...value,
    toolMode: normalizeToolMode(value.toolMode),
    toolModeEnvOverride: value.toolModeEnvOverride === true,
    cliAvailable: value.cliAvailable === true,
    cliBinary,
    profiles,
    activeProfileId,
    ...(cliReason ? { cliReason } : {}),
  };
}

/** Read the effective AI setup; the key is always masked. */
export async function fetchAiSettings(signal?: AbortSignal): Promise<AiSettings> {
  const raw = await requestJson('/api/ai/settings', { signal });
  if (!isRecord(raw) || typeof raw.configured !== 'boolean') {
    throw new SyntaxError('/api/ai/settings did not return AI settings');
  }
  return normalizeAiSettings(raw);
}

/** Save browser-entered provider settings and apply them immediately. */
export async function saveAiSettings(
  update: AiSettingsUpdate,
  signal?: AbortSignal
): Promise<AiSettings> {
  // toolMode is optional: the server keeps the saved mode when it is omitted.
  const raw = await requestJsonDetailed('/api/ai/settings', {
    method: 'PUT',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(update),
    signal,
  });
  if (!isRecord(raw) || typeof raw.configured !== 'boolean') {
    throw new SyntaxError('/api/ai/settings did not return AI settings');
  }
  return normalizeAiSettings(raw);
}

/** Remove the saved file and fall back to environment variables or defaults. */
export async function resetAiSettings(signal?: AbortSignal): Promise<AiSettings> {
  const raw = await requestJsonDetailed('/api/ai/settings', { method: 'DELETE', signal });
  if (!isRecord(raw) || typeof raw.configured !== 'boolean') {
    throw new SyntaxError('/api/ai/settings did not return AI settings');
  }
  return normalizeAiSettings(raw);
}

/** Make one tiny model request to prove the endpoint, model and key work. */
export async function testAi(signal?: AbortSignal): Promise<AiTestResult> {
  const raw = await requestJsonDetailed('/api/ai/test', { method: 'POST', signal });
  if (!isRecord(raw) || typeof raw.ok !== 'boolean') {
    throw new SyntaxError('/api/ai/test did not return a result');
  }
  return raw as unknown as AiTestResult;
}

/** Save a new reusable provider profile. */
export async function createProviderProfile(
  update: ProviderProfileUpdate,
  signal?: AbortSignal
): Promise<{ profile: ProviderProfile; settings: AiSettings }> {
  const raw = await requestJsonDetailed('/api/ai/profiles', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(update),
    signal,
  });
  if (!isRecord(raw) || !isRecord(raw.profile) || !isRecord(raw.settings)) {
    throw new SyntaxError('/api/ai/profiles did not return a profile response');
  }
  return {
    profile: raw.profile as unknown as ProviderProfile,
    settings: normalizeAiSettings(raw.settings),
  };
}

/** Update an existing saved provider profile. */
export async function updateProviderProfile(
  id: string,
  update: ProviderProfileUpdate,
  signal?: AbortSignal
): Promise<{ profile: ProviderProfile; settings: AiSettings }> {
  const raw = await requestJsonDetailed(`/api/ai/profiles/${encodeURIComponent(id)}`, {
    method: 'PUT',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(update),
    signal,
  });
  if (!isRecord(raw) || !isRecord(raw.profile) || !isRecord(raw.settings)) {
    throw new SyntaxError('/api/ai/profiles did not return a profile response');
  }
  return {
    profile: raw.profile as unknown as ProviderProfile,
    settings: normalizeAiSettings(raw.settings),
  };
}

/** Delete one saved provider profile. */
export async function deleteProviderProfile(
  id: string,
  signal?: AbortSignal
): Promise<AiSettings> {
  const raw = await requestJsonDetailed(`/api/ai/profiles/${encodeURIComponent(id)}`, {
    method: 'DELETE',
    signal,
  });
  if (!isRecord(raw) || typeof raw.configured !== 'boolean') {
    throw new SyntaxError('/api/ai/profiles delete did not return AI settings');
  }
  return normalizeAiSettings(raw);
}

/** Activate a saved provider profile and optionally override its selected model. */
export async function activateProviderProfile(
  id: string,
  options: { model?: string; thinking?: string } = {},
  signal?: AbortSignal
): Promise<AiSettings> {
  const raw = await requestJsonDetailed(`/api/ai/profiles/${encodeURIComponent(id)}/activate`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(options),
    signal,
  });
  if (!isRecord(raw) || typeof raw.configured !== 'boolean') {
    throw new SyntaxError('/api/ai/profiles activate did not return AI settings');
  }
  return normalizeAiSettings(raw);
}

/** Fetch OpenAI-compatible `/models` for a saved or draft provider profile. */
export async function fetchProviderProfileModels(
  payload: { profileId?: string; baseUrl?: string; apiKey?: string },
  signal?: AbortSignal
): Promise<ProviderModelsResult> {
  const raw = await requestJsonDetailed('/api/ai/profiles/models', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(payload),
    signal,
  });
  if (!isRecord(raw) || typeof raw.ok !== 'boolean') {
    throw new SyntaxError('/api/ai/profiles/models did not return a models response');
  }
  return raw as unknown as ProviderModelsResult;
}

function assistantUrl(scope: ScopeDescriptor): string {
  if (scope.compatibility) return '/api/assistant';
  return `${SCOPES_URL}/${encodeURIComponent(scope.id)}/assistant`;
}

/**
 * Ask the bounded assistant. Error responses keep their JSON body so the panel
 * can tell an unconfigured backend apart from a bad question or a model failure.
 */
export async function askAssistant(
  scope: ScopeDescriptor,
  request: AssistantRequest,
  signal?: AbortSignal
): Promise<AssistantResponse> {
  const url = assistantUrl(scope);
  const response = await fetch(url, {
    method: 'POST',
    headers: { Accept: 'application/json', 'Content-Type': 'application/json' },
    body: JSON.stringify(request),
    signal,
  });
  let raw: unknown;
  try {
    raw = await response.json();
  } catch {
    if (!response.ok) throw new ApiError(`${url} returned HTTP ${response.status}`, response.status);
    throw new SyntaxError(`${url} returned a non-JSON body`);
  }
  if (!isRecord(raw) || typeof raw.ok !== 'boolean') {
    if (!response.ok) throw new ApiError(`${url} returned HTTP ${response.status}`, response.status);
    throw new SyntaxError(`${url} did not return an assistant response`);
  }
  return raw as unknown as AssistantResponse;
}

/**
 * Cancels the live server-side turn for one scope. Aborting the ask fetch only
 * closes this tab's connection; the blocking loop keeps stepping until cancelled.
 */
export async function cancelAssistantTurn(
  scope: ScopeDescriptor,
  signal?: AbortSignal
): Promise<number> {
  if (scope.compatibility) return 0;
  const raw = await requestJsonDetailed(`${assistantUrl(scope)}/cancel`, {
    method: 'POST',
    signal,
  });
  if (!isRecord(raw)) return 0;
  const cancelled = raw.cancelled;
  return typeof cancelled === 'number' && Number.isFinite(cancelled) && cancelled > 0
    ? Math.floor(cancelled)
    : 0;
}

/** Cancels one specific server-owned turn id, leaving other turns untouched. */
export async function cancelAssistantTurnById(
  scope: ScopeDescriptor,
  turnId: string,
  signal?: AbortSignal
): Promise<boolean> {
  if (scope.compatibility) return false;
  const id = normalizeTurnId(turnId);
  if (!id) return false;
  const url = `${SCOPES_URL}/${encodeURIComponent(scope.id)}/turns/${encodeURIComponent(
    id
  )}/cancel`;
  const raw = await requestJsonDetailed(url, { method: 'POST', signal });
  return isRecord(raw) && raw.cancelled === true;
}

function sessionInboxUrl(scope: ScopeDescriptor): string {
  if (scope.compatibility) {
    throw new Error('assistant inbox is unavailable in compatibility mode');
  }
  return `${assistantUrl(scope)}/inbox`;
}

/** Validates one pending inbox row from the session snapshot or inbox route. */
export function normalizeSessionPendingInput(raw: unknown): SessionPendingInput | null {
  if (!isRecord(raw)) return null;
  const id = asString(raw.id).trim();
  const seq = asNumber(raw.seq, 0);
  const textValue = asString(raw.text).trim();
  if (!id || !textValue) return null;
  const delivery = raw.delivery === 'steer' ? 'steer' : 'queue';
  return {
    id,
    seq,
    delivery,
    text: textValue,
    createdAt: asString(raw.createdAt),
  };
}

/** Validates and orders pending inbox rows oldest-first. */
export function normalizeSessionPendingList(raw: unknown): SessionPendingInput[] {
  if (!Array.isArray(raw)) return [];
  return raw
    .map(normalizeSessionPendingInput)
    .filter((item): item is SessionPendingInput => item !== null)
    .sort((left, right) => left.seq - right.seq);
}

/** Admits a human prompt while a turn is active. */
export async function enqueueAssistantMessage(
  scope: ScopeDescriptor,
  request: AssistantRequest,
  delivery: 'queue' | 'steer' = 'queue',
  signal?: AbortSignal
): Promise<{ sessionId: string; pending: SessionPendingInput }> {
  const url = sessionInboxUrl(scope);
  const raw = await requestJsonDetailed(url, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ ...request, delivery }),
    signal,
  });
  if (!isRecord(raw) || raw.ok !== true) {
    throw new SyntaxError('assistant inbox did not accept the prompt');
  }
  const pending = normalizeSessionPendingInput(raw.pending);
  if (!pending) throw new SyntaxError('assistant inbox returned no pending row');
  return { sessionId: asString(raw.sessionId), pending };
}

/** Lists the pending prompts for one scope's main session. */
export async function fetchAssistantInbox(
  scope: ScopeDescriptor,
  signal?: AbortSignal
): Promise<SessionPendingInput[]> {
  const raw = await requestJson(sessionInboxUrl(scope), { signal });
  if (!isRecord(raw)) throw new SyntaxError('assistant inbox response is malformed');
  return normalizeSessionPendingList(raw.pending);
}

/** Changes one pending prompt to steer delivery and wakes its session boundary. */
export async function steerAssistantPending(
  scope: ScopeDescriptor,
  itemId: string,
  signal?: AbortSignal
): Promise<SessionPendingInput> {
  const url = `${sessionInboxUrl(scope)}/${encodeURIComponent(itemId)}/steer`;
  const raw = await requestJsonDetailed(url, { method: 'POST', signal });
  const pending = isRecord(raw) ? normalizeSessionPendingInput(raw.pending) : null;
  if (!isRecord(raw) || raw.ok !== true || !pending) {
    throw new SyntaxError('assistant inbox did not steer the prompt');
  }
  return pending;
}

/** Changes one pending prompt back to queue delivery. */
export async function queueAssistantPending(
  scope: ScopeDescriptor,
  itemId: string,
  signal?: AbortSignal
): Promise<SessionPendingInput> {
  const url = `${sessionInboxUrl(scope)}/${encodeURIComponent(itemId)}/queue`;
  const raw = await requestJsonDetailed(url, { method: 'POST', signal });
  const pending = isRecord(raw) ? normalizeSessionPendingInput(raw.pending) : null;
  if (!isRecord(raw) || raw.ok !== true || !pending) {
    throw new SyntaxError('assistant inbox did not queue the prompt');
  }
  return pending;
}

/** Removes one pending prompt without calling the model. */
export async function cancelAssistantPending(
  scope: ScopeDescriptor,
  itemId: string,
  signal?: AbortSignal
): Promise<boolean> {
  const url = `${sessionInboxUrl(scope)}/${encodeURIComponent(itemId)}/cancel`;
  const raw = await requestJsonDetailed(url, { method: 'POST', signal });
  return isRecord(raw) && raw.cancelled === true;
}

/** Reads the active/queued turns for one scope's main conversation. */
export async function fetchAssistantTurnStatus(
  scope: ScopeDescriptor,
  signal?: AbortSignal
): Promise<AssistantTurnStatusResponse> {
  if (scope.compatibility) return { queued: [] };
  const raw = await requestJsonDetailed(`${assistantUrl(scope)}/status`, { signal });
  return normalizeTurnStatus(raw);
}

/**
 * Best-effort cancel when the page is going away. `sendBeacon` survives an
 * unload where a normal fetch would be dropped with the tab.
 */
export function cancelAssistantTurnOnUnload(scope: ScopeDescriptor): void {
  if (scope.compatibility) return;
  try {
    navigator.sendBeacon(`${assistantUrl(scope)}/cancel`);
  } catch {
    // No beacon support or a blocked call: the next stop or delete still cancels.
  }
}

/**
 * Reports human typing/focus so presence-aware watcher countdowns pause.
 * Returns how many pending countdowns paused; failures stay non-fatal.
 */
export async function postAssistantActivity(
  scope: ScopeDescriptor,
  kind: 'typing' | 'focus' | 'send' | 'edit',
  signal?: AbortSignal
): Promise<number> {
  if (scope.compatibility) return 0;
  const raw = await requestJsonDetailed(`${assistantUrl(scope)}/activity`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ kind }),
    signal,
  });
  if (!isRecord(raw)) return 0;
  const paused = raw.paused;
  return typeof paused === 'number' && Number.isFinite(paused)
    ? Math.max(0, Math.trunc(paused))
    : 0;
}

/** URL of one scope's archive; compatibility scopes have no server-side session. */
function assistantSessionUrl(scope: ScopeDescriptor): string {
  if (scope.compatibility) {
    throw new Error('assistant session memory is unavailable in compatibility mode');
  }
  return `${SCOPES_URL}/${encodeURIComponent(scope.id)}/assistant/session`;
}

/** URL of one Execution Scope's event log. */
function assistantScopeEventsUrl(scope: ScopeDescriptor, scopeId: string): string {
  if (scope.compatibility) {
    throw new Error('assistant scope events are unavailable in compatibility mode');
  }
  return `${SCOPES_URL}/${encodeURIComponent(scope.id)}/assistant/scopes/${encodeURIComponent(
    scopeId
  )}/events`;
}

/** URL of one Execution Scope's persisted diagnostic trace. */
function assistantScopeTraceUrl(scope: ScopeDescriptor, scopeId: string): string {
  if (scope.compatibility) {
    throw new Error('assistant scope trace is unavailable in compatibility mode');
  }
  return `${SCOPES_URL}/${encodeURIComponent(scope.id)}/assistant/scopes/${encodeURIComponent(
    scopeId
  )}/trace`;
}

/** URL of the live Execution Scope event feed. */
export function assistantScopeStreamUrl(scope: ScopeDescriptor): string {
  if (scope.compatibility) {
    throw new Error('assistant scope events are unavailable in compatibility mode');
  }
  return `${SCOPES_URL}/${encodeURIComponent(scope.id)}/assistant/stream`;
}

/** Shared envelope check for the scope and session event routes. */
function normalizeScopeEventsResponse(raw: unknown, label: string): ScopeEventsResponse {
  if (!isRecord(raw) || typeof raw.scopeId !== 'string' || !Array.isArray(raw.events)) {
    throw new SyntaxError(`${label} is malformed`);
  }
  return raw as unknown as ScopeEventsResponse;
}

/**
 * Reads one scope's durable events. An older server has no route; the caller
 * keeps its action-chip fallback when this rejects.
 */
export async function fetchScopeEvents(
  scope: ScopeDescriptor,
  scopeId: string,
  signal?: AbortSignal
): Promise<ScopeEventsResponse> {
  const raw = await requestJson(assistantScopeEventsUrl(scope, scopeId), { signal });
  return normalizeScopeEventsResponse(raw, 'scope events response');
}

/**
 * Reads one scope's persisted diagnostic trace. An older server has no route;
 * the caller treats a failure as "no trace" and keeps the export unchanged.
 */
export async function fetchScopeTrace(
  scope: ScopeDescriptor,
  scopeId: string,
  signal?: AbortSignal
): Promise<AgentTraceEntry[]> {
  const raw = await requestJson(assistantScopeTraceUrl(scope, scopeId), { signal });
  if (!isRecord(raw) || !Array.isArray(raw.entries)) {
    throw new SyntaxError('scope trace response is malformed');
  }
  return raw.entries as AgentTraceEntry[];
}

/** URL of one project's fnscope-owned session tree. */
function agentSessionsUrl(scope: ScopeDescriptor): string {
  if (scope.compatibility) {
    throw new Error('agent sessions are unavailable in compatibility mode');
  }
  return `${SCOPES_URL}/${encodeURIComponent(scope.id)}/sessions`;
}

function normalizeAgentSessionKind(value: unknown): AgentSessionKind | null {
  if (value === 'main') return 'main';
  if (value === 'subagent') return 'subagent';
  if (value === 'watcher') return 'watcher';
  return null;
}

/** Anything unknown is treated as interactive; only an explicit flag is read-only. */
function normalizeAgentSessionInteractionMode(
  value: unknown
): AgentSessionInteractionMode {
  if (value === 'read_only') return 'read_only';
  if (value === 'supervised') return 'supervised';
  return 'interactive';
}

function optionalSessionString(value: unknown): string | null {
  const text = asString(value).trim();
  return text ? text : null;
}

/** Keeps one well-formed session row; a row without an id or kind is dropped. */
function normalizeAgentSession(raw: unknown): AgentSessionView | null {
  if (!isRecord(raw)) return null;
  const id = asString(raw.id).trim();
  const sessionKind = normalizeAgentSessionKind(raw.sessionKind);
  if (!id || !sessionKind) return null;
  return {
    id,
    projectScopeId: asString(raw.projectScopeId),
    sessionKind,
    parentSessionId: optionalSessionString(raw.parentSessionId),
    parentActionId: optionalSessionString(raw.parentActionId),
    ownerKey: optionalSessionString(raw.ownerKey),
    engineId: asString(raw.engineId),
    externalSessionId: optionalSessionString(raw.externalSessionId),
    eventScopeId: asString(raw.eventScopeId),
    label: asString(raw.label),
    interactionMode: normalizeAgentSessionInteractionMode(raw.interactionMode),
    model: optionalSessionString(raw.model),
    thinking: optionalSessionString(raw.thinking),
    status: asString(raw.status, 'idle') || 'idle',
    createdAt: asString(raw.createdAt),
    updatedAt: asString(raw.updatedAt),
  };
}

/** Drops malformed rows instead of failing the list; a missing envelope reads empty. */
function normalizeAgentSessionList(raw: unknown): AgentSessionListResponse {
  const entries = isRecord(raw) && Array.isArray(raw.sessions) ? raw.sessions : [];
  return {
    sessions: entries
      .map(normalizeAgentSession)
      .filter((session): session is AgentSessionView => session !== null),
  };
}

/** Lists the session tree; an older server or a bad row never hides the rest. */
export async function fetchAgentSessions(
  scope: ScopeDescriptor,
  signal?: AbortSignal
): Promise<AgentSessionView[]> {
  if (scope.compatibility) return [];
  try {
    const raw = await requestJson(agentSessionsUrl(scope), { signal });
    return normalizeAgentSessionList(raw).sessions;
  } catch (error) {
    if (isAbort(error)) throw error;
    if (error instanceof ApiError && (error.status === 404 || error.status === 405)) return [];
    throw error;
  }
}

/**
 * Reads one session's events through the same projection as a turn scope.
 * Passing `scopeId` selects an earlier archived turn (`s2`) in that session.
 */
export async function fetchAgentSessionEvents(
  scope: ScopeDescriptor,
  sessionId: string,
  signal?: AbortSignal,
  options?: { scopeId?: string }
): Promise<ScopeEventsResponse> {
  const requested = options?.scopeId?.trim();
  const query = requested ? `?scopeId=${encodeURIComponent(requested)}` : '';
  const url = `${agentSessionsUrl(scope)}/${encodeURIComponent(sessionId)}/events${query}`;
  return normalizeScopeEventsResponse(
    await requestJson(url, { signal }),
    'session events response'
  );
}

const WATCHERS_URL = '/api/watchers';

/** Watcher routes are project state; the compatibility lane has none. */
function scopeWatchersUrl(scope: ScopeDescriptor): string {
  if (scope.compatibility) throw new Error('watchers are unavailable in compatibility mode');
  return `${SCOPES_URL}/${encodeURIComponent(scope.id)}/watchers`;
}

function normalizeWatcherMode(value: unknown): WatcherMode {
  return value === 'auto_continue' || value === 'audit_only' ? value : 'nudge';
}

/** A malformed verdict must never read as continue; halt wakes the human. */
function normalizeWatcherVerdict(value: unknown): WatcherVerdict {
  if (value === 'continue' || value === 'nudge' || value === 'halt' || value === 'complete') {
    return value;
  }
  return 'halt';
}

/** Optional server strings arrive as null or blank; both mean absent. */
function optionalWatcherString(value: unknown): string | undefined {
  const text = asString(value).trim();
  return text ? text : undefined;
}

/** Trims, drops junk and dedupes a tool allowlist without losing its order. */
function watcherToolList(value: unknown): string[] {
  if (!Array.isArray(value)) return [];
  const tools: string[] = [];
  for (const entry of value) {
    if (typeof entry !== 'string') continue;
    const name = entry.trim();
    if (name && !tools.includes(name)) tools.push(name);
  }
  return tools;
}

/** Keeps one well-formed profile; a row without an id or name is dropped. */
function normalizeWatcherProfile(raw: unknown): WatcherProfileView | null {
  if (!isRecord(raw)) return null;
  const id = asString(raw.id).trim();
  const name = asString(raw.name).trim();
  if (!id || !name) return null;
  const model = optionalWatcherString(raw.model);
  const thinking = optionalWatcherString(raw.thinking);
  return {
    id,
    name,
    enabled: raw.enabled === true,
    engineId: asString(raw.engineId),
    ...(model ? { model } : {}),
    ...(thinking ? { thinking } : {}),
    instructions: asString(raw.instructions),
    allowedTools: watcherToolList(raw.allowedTools),
    mode: normalizeWatcherMode(raw.mode),
    countdownSeconds: asNumber(raw.countdownSeconds, 0),
    presenceAware: raw.presenceAware === true,
    maxConsecutiveTurns: asNumber(raw.maxConsecutiveTurns, 0),
    sessionPolicy: asString(raw.sessionPolicy, 'persistent') || 'persistent',
    createdAt: asString(raw.createdAt),
    updatedAt: asString(raw.updatedAt),
  };
}

/** Keeps one pending auto-continue countdown; a row without a prompt drops. */
function normalizeWatcherCountdown(raw: unknown): WatcherCountdown | undefined {
  if (!isRecord(raw)) return undefined;
  const watcherId = asString(raw.watcherId).trim();
  const prompt = asString(raw.prompt);
  if (!watcherId || !prompt.trim()) return undefined;
  return {
    watcherId,
    state: raw.state === 'paused' ? 'paused' : 'running',
    remainingSeconds: Math.max(0, Math.trunc(asNumber(raw.remainingSeconds, 0))),
    totalSeconds: Math.max(0, Math.trunc(asNumber(raw.totalSeconds, 0))),
    prompt,
  };
}

/** Keeps one stop notice; without a reason or message there is nothing to wake to. */
function normalizeWatcherStop(raw: unknown): WatcherStop | undefined {
  if (!isRecord(raw)) return undefined;
  const reason = asString(raw.reason).trim();
  const message = asString(raw.message).trim();
  if (!reason || !message) return undefined;
  return { reason, message, at: asString(raw.at) };
}

/** Joins one profile with this project's state; a bad profile drops the row. */
function normalizeWatcherScopeView(raw: unknown): WatcherScopeView | null {
  if (!isRecord(raw)) return null;
  const profile = normalizeWatcherProfile(raw.profile);
  if (!profile) return null;
  const lastSessionId = optionalWatcherString(raw.lastSessionId);
  const lastFinding = optionalWatcherString(raw.lastFinding);
  const countdown = normalizeWatcherCountdown(raw.countdown);
  const stop = normalizeWatcherStop(raw.stop);
  return {
    profile,
    enabled: raw.enabled === true,
    ...(lastSessionId ? { lastSessionId } : {}),
    consecutiveTurns: asNumber(raw.consecutiveTurns, 0),
    ...(lastFinding ? { lastFinding } : {}),
    ...(countdown ? { countdown } : {}),
    ...(stop ? { stop } : {}),
  };
}

function normalizeWatcherProfileList(raw: unknown): WatcherProfileListResponse {
  const entries = isRecord(raw) && Array.isArray(raw.watchers) ? raw.watchers : [];
  return {
    watchers: entries
      .map(normalizeWatcherProfile)
      .filter((profile): profile is WatcherProfileView => profile !== null),
  };
}

function normalizeWatcherScopeList(raw: unknown): WatcherScopeListResponse {
  const entries = isRecord(raw) && Array.isArray(raw.watchers) ? raw.watchers : [];
  return {
    watchers: entries
      .map(normalizeWatcherScopeView)
      .filter((entry): entry is WatcherScopeView => entry !== null),
  };
}

/** One finding survives only with a key and a title; bad severities read info. */
function normalizeWatcherFinding(raw: unknown): WatcherFinding | null {
  if (!isRecord(raw)) return null;
  const key = asString(raw.key).trim();
  const title = asString(raw.title).trim();
  if (!key || !title) return null;
  const severity: WatcherFinding['severity'] =
    raw.severity === 'error' ? 'error' : raw.severity === 'warn' ? 'warn' : 'info';
  return { key, severity, title, detail: asString(raw.detail) };
}

/** Keeps one persisted open finding; rows without a watcher, key or title drop. */
function normalizeScopeFinding(raw: unknown): ScopeFinding | null {
  const base = normalizeWatcherFinding(raw);
  if (!base || !isRecord(raw)) return null;
  const watcherId = asString(raw.watcherId).trim();
  if (!watcherId) return null;
  return {
    ...base,
    watcherId,
    createdAt: asString(raw.createdAt),
  };
}

/** Lists unresolved watcher findings for one project, optionally one watcher. */
export async function fetchScopeFindings(
  scope: ScopeDescriptor,
  watcherId?: string,
  signal?: AbortSignal
): Promise<ScopeFinding[]> {
  if (scope.compatibility) return [];
  const query = watcherId ? `?watcher=${encodeURIComponent(watcherId)}` : '';
  const url = `${SCOPES_URL}/${encodeURIComponent(scope.id)}/findings${query}`;
  try {
    const raw = await requestJson(url, { signal });
    const entries = isRecord(raw) && Array.isArray(raw.findings) ? raw.findings : [];
    return entries
      .map(normalizeScopeFinding)
      .filter((finding): finding is ScopeFinding => finding !== null);
  } catch (error) {
    if (isAbort(error)) throw error;
    if (error instanceof ApiError && (error.status === 404 || error.status === 405)) return [];
    throw error;
  }
}

/** Validates the run envelope so a malformed answer never stages as success. */
function normalizeWatcherRun(raw: unknown, url: string): WatcherRunResponse {
  if (!isRecord(raw) || typeof raw.ok !== 'boolean') {
    throw new SyntaxError(`${url} did not return a watcher run`);
  }
  const nextPrompt = optionalWatcherString(raw.nextPrompt);
  const sessionId = optionalWatcherString(raw.sessionId);
  return {
    ok: raw.ok,
    verdict: normalizeWatcherVerdict(raw.verdict),
    rationale: asString(raw.rationale),
    ...(nextPrompt ? { nextPrompt } : {}),
    findings: Array.isArray(raw.findings)
      ? raw.findings
          .map(normalizeWatcherFinding)
          .filter((finding): finding is WatcherFinding => finding !== null)
      : [],
    ...(sessionId ? { sessionId } : {}),
  };
}

/** Lists every watcher profile; malformed rows are dropped, not fatal. */
export async function fetchWatcherProfiles(
  signal?: AbortSignal
): Promise<WatcherProfileView[]> {
  try {
    const raw = await requestJson(WATCHERS_URL, { signal });
    return normalizeWatcherProfileList(raw).watchers;
  } catch (error) {
    if (isAbort(error)) throw error;
    if (error instanceof ApiError && (error.status === 404 || error.status === 405)) return [];
    throw error;
  }
}

/** One profile from a create/update reply; direct and `{watcher}` envelopes both read. */
function watcherProfileFrom(raw: unknown, url: string): WatcherProfileView {
  const profile = normalizeWatcherProfile(isRecord(raw) && 'watcher' in raw ? raw.watcher : raw);
  if (!profile) throw new SyntaxError(`${url} did not return a watcher profile`);
  return profile;
}

/** Creates one watcher profile; the server fills defaults for omitted fields. */
export async function createWatcherProfile(
  body: WatcherProfileUpdate & { name: string },
  signal?: AbortSignal
): Promise<WatcherProfileView> {
  const raw = await requestJsonDetailed(WATCHERS_URL, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(body),
    signal,
  });
  return watcherProfileFrom(raw, WATCHERS_URL);
}

/** Updates one profile; omitted fields keep their stored value. */
export async function updateWatcherProfile(
  id: string,
  body: WatcherProfileUpdate,
  signal?: AbortSignal
): Promise<WatcherProfileView> {
  const url = `${WATCHERS_URL}/${encodeURIComponent(id)}`;
  const raw = await requestJsonDetailed(url, {
    method: 'PUT',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(body),
    signal,
  });
  const direct = normalizeWatcherProfile(isRecord(raw) && 'watcher' in raw ? raw.watcher : raw);
  if (direct) return direct;
  // Older servers acknowledge updates with `{ ok: true }`; re-read the profile.
  const listed = await fetchWatcherProfiles(signal);
  const saved = listed.find((entry) => entry.id === id);
  if (saved) return saved;
  throw new SyntaxError(`${url} did not return a watcher profile`);
}

/** Deletes one profile; its per-project state goes with it. */
export async function deleteWatcherProfile(
  id: string,
  signal?: AbortSignal
): Promise<void> {
  await requestNoContent(`${WATCHERS_URL}/${encodeURIComponent(id)}`, {
    method: 'DELETE',
    signal,
  });
}

/** Lists watchers joined with this project's enablement and last run. */
export async function fetchScopeWatchers(
  scope: ScopeDescriptor,
  signal?: AbortSignal
): Promise<WatcherScopeView[]> {
  if (scope.compatibility) return [];
  try {
    const raw = await requestJson(scopeWatchersUrl(scope), { signal });
    return normalizeWatcherScopeList(raw).watchers;
  } catch (error) {
    if (isAbort(error)) throw error;
    if (error instanceof ApiError && (error.status === 404 || error.status === 405)) return [];
    throw error;
  }
}

/** Enables or disables one watcher for this project only. */
export async function setScopeWatcherEnabled(
  scope: ScopeDescriptor,
  id: string,
  enabled: boolean,
  signal?: AbortSignal
): Promise<void> {
  await requestNoContent(`${scopeWatchersUrl(scope)}/${encodeURIComponent(id)}/enable`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ enabled }),
    signal,
  });
}

/** Runs the manual check; it stages a prompt and never sends a turn. */
export async function runScopeWatcher(
  scope: ScopeDescriptor,
  id: string,
  signal?: AbortSignal
): Promise<WatcherRunResponse> {
  const url = `${scopeWatchersUrl(scope)}/${encodeURIComponent(id)}/run`;
  const raw = await requestJsonDetailed(url, { method: 'POST', signal });
  return normalizeWatcherRun(raw, url);
}

/** Pauses, resumes, cancels or takes over one pending auto-continue countdown. */
export async function controlScopeWatcherCountdown(
  scope: ScopeDescriptor,
  id: string,
  action: WatcherCountdownAction,
  signal?: AbortSignal
): Promise<WatcherCountdownResponse> {
  const url = `${scopeWatchersUrl(scope)}/${encodeURIComponent(id)}/countdown`;
  const raw = await requestJsonDetailed(url, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ action }),
    signal,
  });
  if (!isRecord(raw) || typeof raw.ok !== 'boolean') {
    throw new SyntaxError(`${url} did not return a countdown response`);
  }
  const countdown = normalizeWatcherCountdown(raw.countdown);
  const prompt = optionalWatcherString(raw.prompt);
  return {
    ok: raw.ok,
    ...(countdown ? { countdown } : {}),
    ...(prompt ? { prompt } : {}),
  };
}

/** Clears the watcher's mapped session for this project. */
export async function resetScopeWatcher(
  scope: ScopeDescriptor,
  id: string,
  signal?: AbortSignal
): Promise<void> {
  await requestNoContent(`${scopeWatchersUrl(scope)}/${encodeURIComponent(id)}/reset`, {
    method: 'POST',
    signal,
  });
}

/** Validates one watcher transcript, reusing the assistant session normalizers. */
function normalizeWatcherSessionPayload(
  raw: unknown,
  url: string
): WatcherSessionResponse {
  if (!isRecord(raw) || typeof raw.watcherId !== 'string') {
    throw new SyntaxError(`${url} did not return a watcher session`);
  }
  const watcherId = raw.watcherId.trim();
  if (!watcherId || !Array.isArray(raw.messages)) {
    throw new SyntaxError(`${url} did not return a watcher session`);
  }
  let session: AssistantSessionView | null = null;
  if (raw.session !== null && raw.session !== undefined) {
    session = normalizeAssistantSessionView(raw.session);
    if (!session) {
      throw new SyntaxError(`${url} returned a malformed watcher session`);
    }
  }
  let agentSession: AgentSessionView | null = null;
  if (raw.agentSession !== null && raw.agentSession !== undefined) {
    agentSession = normalizeAgentSession(raw.agentSession);
    if (!agentSession) {
      throw new SyntaxError(`${url} returned a malformed watcher agent session`);
    }
  }
  const messages = raw.messages
    .map(normalizeAssistantArchiveMessage)
    .filter((message): message is AssistantArchiveMessage => message !== null)
    .sort((left, right) => left.seq - right.seq);
  return { watcherId, session, messages, agentSession };
}

/** Loads one watcher's owner session transcript and mapped agent session row. */
export async function fetchWatcherSession(
  scope: ScopeDescriptor,
  watcherId: string,
  signal?: AbortSignal
): Promise<WatcherSessionResponse> {
  const watcher = watcherId.trim();
  if (!watcher) throw new Error('watcher id is required');
  if (scope.compatibility) {
    return { watcherId: watcher, session: null, messages: [], agentSession: null };
  }
  const url = `${scopeWatchersUrl(scope)}/${encodeURIComponent(watcher)}/session`;
  return normalizeWatcherSessionPayload(
    await requestJsonDetailed(url, { signal }),
    url
  );
}

/** Sends one bounded read-only human chat turn in the watcher's own session. */
export async function sendWatcherChat(
  scope: ScopeDescriptor,
  watcherId: string,
  message: string,
  signal?: AbortSignal
): Promise<WatcherChatResponse> {
  const watcher = watcherId.trim();
  if (!watcher) throw new Error('watcher id is required');
  if (scope.compatibility) {
    throw new Error('watchers are unavailable in compatibility mode');
  }
  const question = message.trim();
  if (!question) throw new Error('watcher message is required');
  const url = `${scopeWatchersUrl(scope)}/${encodeURIComponent(watcher)}/chat`;
  const raw = await requestJsonDetailed(url, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ message: question }),
    signal,
  });
  const payload = normalizeWatcherSessionPayload(raw, url);
  if (!isRecord(raw) || raw.ok !== true) {
    throw new SyntaxError(`${url} did not return a watcher chat response`);
  }
  return { ...payload, ok: true };
}

/** Lists installed agent engines and the active operating-system selection. */
export async function fetchAgentCatalog(
  signal?: AbortSignal
): Promise<AgentCatalogResponse> {
  const raw = await requestJson('/api/agent/catalog', { signal });
  if (!isRecord(raw) || !Array.isArray(raw.engines) || !Array.isArray(raw.models)) {
    throw new SyntaxError('agent catalog response is malformed');
  }
  return raw as unknown as AgentCatalogResponse;
}

export async function fetchAgentEngines(
  signal?: AbortSignal
): Promise<AgentEnginesResponse> {
  const raw = await requestJson('/api/agent/engines', { signal });
  if (!isRecord(raw) || typeof raw.active !== 'string' || !Array.isArray(raw.engines)) {
    throw new SyntaxError('agent engines response is malformed');
  }
  return raw as unknown as AgentEnginesResponse;
}

/** One-click installs the pinned OpenCode engine; returns the refreshed registry. */
export async function installOpencodeEngine(
  signal?: AbortSignal
): Promise<AgentEnginesResponse> {
  const raw = await requestJson('/api/agent/engines/opencode/install', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ engine: 'opencode' }),
    signal,
  });
  if (!isRecord(raw) || typeof raw.active !== 'string' || !Array.isArray(raw.engines)) {
    throw new SyntaxError('engine install response is malformed');
  }
  return raw as unknown as AgentEnginesResponse;
}

/** Reads the active engine and the mapped external session id for this conversation. */
export async function fetchAssistantEngine(
  scope: ScopeDescriptor,
  signal?: AbortSignal
): Promise<AssistantEngineInfo> {
  const url = `${SCOPES_URL}/${encodeURIComponent(scope.id)}/assistant/engine`;
  const raw = await requestJson(url, { signal });
  if (!isRecord(raw) || typeof raw.engineId !== 'string' || !Array.isArray(raw.sessions)) {
    throw new SyntaxError('assistant engine response is malformed');
  }
  return raw as unknown as AssistantEngineInfo;
}

/** Finds one engine descriptor by id. */
export function engineDescriptor(
  engines: readonly AgentEngineDescriptor[] | null | undefined,
  id: string | null | undefined
): AgentEngineDescriptor | undefined {
  if (!engines || !id) return undefined;
  return engines.find((engine) => engine.id === id);
}

/** Resolves one suspended permission request inside a scope. */
export async function replyScopePermission(
  scope: ScopeDescriptor,
  scopeId: string,
  callId: string,
  reply: 'once' | 'always' | 'reject',
  feedback?: string,
  signal?: AbortSignal
): Promise<void> {
  const url = `${SCOPES_URL}/${encodeURIComponent(scope.id)}/assistant/scopes/${encodeURIComponent(
    scopeId
  )}/permissions/${encodeURIComponent(callId)}`;
  await requestJsonDetailed(url, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ reply, ...(feedback ? { feedback } : {}) }),
    signal,
  });
}

/** Acknowledges one UI command with the refreshed snapshot and optional payload. */
export async function ackUiCommand(
  scope: ScopeDescriptor,
  commandId: string,
  snapshotOrAck: unknown,
  signal?: AbortSignal
): Promise<void> {
  const url = `${SCOPES_URL}/${encodeURIComponent(scope.id)}/assistant/ui-ack/${encodeURIComponent(
    commandId
  )}`;
  const body =
    isRecord(snapshotOrAck) && 'snapshot' in snapshotOrAck
      ? snapshotOrAck
      : { snapshot: snapshotOrAck };
  await requestJsonDetailed(url, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(body),
    signal,
  });
}

function normalizeAssistantMessageStatus(value: unknown): AssistantMessageStatus | null {
  if (value === 'streaming') return 'streaming';
  if (value === 'awaiting_confirmation') return 'awaiting_confirmation';
  if (value === 'complete') return 'complete';
  if (value === 'interrupted') return 'interrupted';
  return null;
}

/** Keeps only envelopes that carry a verb and an action; the UI catalog validates the rest. */
function normalizeAssistantActions(raw: unknown): AssistantAction[] | undefined {
  if (!Array.isArray(raw)) return undefined;
  const actions: AssistantAction[] = [];
  for (const entry of raw) {
    if (!isRecord(entry)) continue;
    const verb = asString(entry.verb).trim();
    const action = asString(entry.action).trim();
    if (!verb || !action) continue;
    actions.push({
      verb,
      action,
      args: isRecord(entry.args) ? entry.args : {},
      ...(typeof entry.reason === 'string' ? { reason: entry.reason } : {}),
    });
  }
  return actions.length ? actions : undefined;
}

function normalizeAssistantSessionView(raw: unknown): AssistantSessionView | null {
  if (!isRecord(raw)) return null;
  const id = asString(raw.id).trim();
  const scopeId = asString(raw.scopeId).trim();
  if (!id || !scopeId) return null;
  return {
    id,
    scopeId,
    createdAt: asString(raw.createdAt),
    updatedAt: asString(raw.updatedAt),
    compactionMode: asString(raw.compactionMode, 'deterministic'),
    tokenCeiling: asNumber(raw.tokenCeiling, 200000),
    focusSeq: asNumber(raw.focusSeq, 0),
    cultureNotes: asString(raw.cultureNotes),
  };
}

/** Validates a stored usage object; a shape with no numbers is dropped, not zeroed. */
function normalizeAssistantUsage(raw: unknown): AssistantUsage | undefined {
  if (!isRecord(raw)) return undefined;
  const usage: AssistantUsage = {
    inputTokens: asNumber(raw.inputTokens, 0),
    outputTokens: asNumber(raw.outputTokens, 0),
    reasoningTokens: asNumber(raw.reasoningTokens, 0),
    cachedTokens: asNumber(raw.cachedTokens, 0),
    totalTokens: asNumber(raw.totalTokens, 0),
  };
  if (
    usage.inputTokens === 0 &&
    usage.outputTokens === 0 &&
    usage.reasoningTokens === 0 &&
    usage.cachedTokens === 0 &&
    usage.totalTokens === 0
  ) {
    return undefined;
  }
  return usage;
}

function normalizeAssistantArchiveMessage(raw: unknown): AssistantArchiveMessage | null {
  if (!isRecord(raw)) return null;
  const id = asString(raw.id).trim();
  const seq = asNumber(raw.seq, 0);
  const role = raw.role === 'user' || raw.role === 'assistant' ? raw.role : null;
  const status = normalizeAssistantMessageStatus(raw.status);
  if (!id || seq <= 0 || !role || !status) return null;
  const actions = normalizeAssistantActions(raw.actions);
  const replySeq = asNumber(raw.replyToSeq, 0);
  const model = asString(raw.model).trim();
  const durationMs = asNumber(raw.durationMs, 0);
  const usage = normalizeAssistantUsage(raw.usage);
  const origin = asString(raw.origin).trim();
  return {
    id,
    seq,
    ref: asString(raw.ref, `m${seq}`) || `m${seq}`,
    role,
    content: asString(raw.content),
    status,
    ...(actions ? { actions } : {}),
    ...(replySeq > 0 ? { replyToSeq: replySeq } : {}),
    ...(replySeq > 0 && typeof raw.replySnippet === 'string'
      ? { replySnippet: raw.replySnippet }
      : {}),
    ...(model ? { model } : {}),
    ...(usage ? { usage } : {}),
    ...(durationMs > 0 ? { durationMs } : {}),
    ...(origin ? { origin } : {}),
    createdAt: asString(raw.createdAt),
  };
}

/** Validates the archive payload so a malformed row never becomes a rendered turn. */
function normalizeAssistantSession(raw: unknown, url: string): AssistantSessionResponse {
  if (!isRecord(raw)) throw new SyntaxError(`${url} did not return an assistant session`);
  const session = normalizeAssistantSessionView(raw.session);
  if (!session || !Array.isArray(raw.messages)) {
    throw new SyntaxError(`${url} did not return an assistant session`);
  }
  const messages = raw.messages
    .map(normalizeAssistantArchiveMessage)
    .filter((message): message is AssistantArchiveMessage => message !== null)
    .sort((left, right) => left.seq - right.seq);
  const pending = normalizeSessionPendingList(raw.pending);
  return { session, messages, ...(pending.length ? { pending } : {}) };
}

/** Load one scope's archived conversation for drawer hydration. */
export async function fetchAssistantSession(
  scope: ScopeDescriptor,
  signal?: AbortSignal
): Promise<AssistantSessionResponse> {
  const url = assistantSessionUrl(scope);
  return normalizeAssistantSession(await requestJson(url, { signal }), url);
}

/** Clear Working Focus: the server advances focus and keeps every message archived. */
export async function resetAssistantSession(
  scope: ScopeDescriptor,
  signal?: AbortSignal
): Promise<AssistantSessionResponse> {
  if (scope.compatibility) {
    throw new Error('assistant session memory is unavailable in compatibility mode');
  }
  const url = `/api/assistant/session/reset?scopeId=${encodeURIComponent(scope.id)}`;
  return normalizeAssistantSession(
    await requestJsonDetailed(url, { method: 'POST', signal }),
    url
  );
}

/** Push the ai.json ceiling and mode onto the active session for one scope. */
export async function saveAssistantSessionSettings(
  scope: ScopeDescriptor,
  settings: {
    tokenCeiling: AssistantTokenCeiling;
    compactionMode: AssistantCompactionMode;
  },
  signal?: AbortSignal
): Promise<AssistantSessionResponse> {
  const url = `${assistantSessionUrl(scope)}/settings`;
  return normalizeAssistantSession(
    await requestJsonDetailed(url, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(settings),
      signal,
    }),
    url
  );
}

/** Read liveness and whether a model backend is configured. */
export async function fetchHealth(signal?: AbortSignal): Promise<HealthStatus> {
  const raw = await requestJson('/api/health', { signal });
  if (!isRecord(raw) || typeof raw.ok !== 'boolean') {
    throw new SyntaxError('/api/health did not return a status');
  }
  return raw as unknown as HealthStatus;
}

/** Read the one server-driven tool manifest used by the chip validator. */
export async function fetchToolManifest(signal?: AbortSignal): Promise<ToolManifestEntry[]> {
  const raw = await requestJson('/api/tools', { signal });
  if (!isRecord(raw) || !Array.isArray(raw.tools)) {
    throw new SyntaxError('/api/tools did not return a tool list');
  }
  return raw.tools.filter(isRecord).flatMap((entry) => {
    const name = asString(entry.name);
    const description = asString(entry.description);
    const schema = isRecord(entry.schema)
      ? entry.schema
      : isRecord(entry.parameters)
        ? entry.parameters
        : null;
    if (!name || !schema) return [];
    const origin = entry.origin === 'frontend' ? 'frontend' : 'backend';
    const permission = entry.permission === 'ask' || entry.permission === 'deny'
      ? entry.permission
      : 'allow';
    return [{ name, description, schema, origin, permission }];
  });
}

const TERMINAL_SESSIONS_URL = '/api/terminal/sessions';

function normalizeTerminalOwner(value: unknown): TerminalOwner | null {
  return value === 'user' || value === 'agent' ? value : null;
}

function normalizeTerminalStatus(value: unknown): TerminalStatus | null {
  return value === 'idle' || value === 'running' || value === 'awaiting_input' || value === 'exited'
    ? value
    : null;
}

/** Validates one session row; malformed rows never become tabs. */
export function normalizeTerminalSession(raw: unknown): TerminalSessionView | null {
  if (!isRecord(raw)) return null;
  const id = asString(raw.id).trim();
  const owner = normalizeTerminalOwner(raw.owner);
  const status = normalizeTerminalStatus(raw.status);
  if (!id || !owner || !status) return null;
  return {
    id,
    title: asString(raw.title, id).trim() || id,
    owner,
    status,
    exitCode:
      typeof raw.exitCode === 'number' && Number.isFinite(raw.exitCode)
        ? raw.exitCode
        : null,
    command: typeof raw.command === 'string' ? raw.command : null,
  };
}

/** Validates the output-tail envelope; a malformed frame never seeds a tab. */
export function normalizeTerminalOutput(
  raw: unknown,
  url = '/api/terminal/output'
): TerminalOutput {
  if (!isRecord(raw) || typeof raw.sessionId !== 'string' || typeof raw.text !== 'string') {
    throw new SyntaxError(`${url} did not return a terminal output tail`);
  }
  const status = normalizeTerminalStatus(raw.status);
  if (!status) throw new SyntaxError(`${url} returned an unknown terminal status`);
  return {
    sessionId: raw.sessionId,
    status,
    exitCode:
      typeof raw.exitCode === 'number' && Number.isFinite(raw.exitCode)
        ? raw.exitCode
        : null,
    command: typeof raw.command === 'string' ? raw.command : null,
    digest: typeof raw.digest === 'string' ? raw.digest : null,
    durationMs:
      typeof raw.durationMs === 'number' && Number.isFinite(raw.durationMs)
        ? raw.durationMs
        : null,
    text: raw.text,
  };
}

/** Lists live PTY sessions; a malformed row is skipped, not rendered. */
export async function listTerminalSessions(signal?: AbortSignal): Promise<TerminalSessionView[]> {
  const raw = await requestJson(TERMINAL_SESSIONS_URL, { signal });
  if (!isRecord(raw) || !Array.isArray(raw.sessions)) {
    throw new SyntaxError('/api/terminal/sessions did not return a session list');
  }
  const sessions = raw.sessions
    .map(normalizeTerminalSession)
    .filter((session): session is TerminalSessionView => session !== null);
  if (raw.sessions.length > 0 && sessions.length === 0) {
    throw new SyntaxError('/api/terminal/sessions returned no usable sessions');
  }
  return sessions;
}

/** Spawns one user shell or agent command session. */
export async function createTerminalSession(
  payload: {
    owner: TerminalOwner;
    title?: string;
    command?: string;
    cwd?: string;
    rows?: number;
    cols?: number;
  },
  signal?: AbortSignal
): Promise<TerminalSessionView> {
  const raw = await requestJsonDetailed(TERMINAL_SESSIONS_URL, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(payload),
    signal,
  });
  const session = normalizeTerminalSession(raw);
  if (!session) throw new SyntaxError('/api/terminal/sessions did not return a session');
  return session;
}

/**
 * Per-session write chain: keystrokes are POSTed one at a time so a slow first
 * request cannot let a later key overtake it. A failed write does not wedge the
 * queue; the caller still sees that write's rejection.
 */
const terminalInputQueues = new Map<string, Promise<void>>();

/** Writes raw bytes, including `\x03` for Ctrl+C, in the order keys arrived. */
export async function writeTerminalInput(
  sessionId: string,
  input: string,
  signal?: AbortSignal
): Promise<void> {
  const previous = terminalInputQueues.get(sessionId) ?? Promise.resolve();
  const write = previous
    .catch(() => undefined)
    .then(() =>
      requestNoContent(`${TERMINAL_SESSIONS_URL}/${encodeURIComponent(sessionId)}/input`, {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ input }),
        signal,
      })
    );
  terminalInputQueues.set(sessionId, write);
  const settle = () => {
    if (terminalInputQueues.get(sessionId) === write) terminalInputQueues.delete(sessionId);
  };
  write.then(settle, settle);
  await write;
}

/** Keeps the PTY size in step with the visible xterm. */
export async function resizeTerminalSession(
  sessionId: string,
  rows: number,
  cols: number,
  signal?: AbortSignal
): Promise<void> {
  await requestNoContent(
    `${TERMINAL_SESSIONS_URL}/${encodeURIComponent(sessionId)}/resize`,
    {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ rows, cols }),
      signal,
    }
  );
}

/** Reads the ANSI-stripped tail used to seed a reopened tab. */
export async function fetchTerminalOutput(
  sessionId: string,
  lines = 100,
  signal?: AbortSignal
): Promise<TerminalOutput> {
  const url = `${TERMINAL_SESSIONS_URL}/${encodeURIComponent(
    sessionId
  )}/output?lines=${encodeURIComponent(String(lines))}`;
  return normalizeTerminalOutput(await requestJson(url, { signal }), url);
}

/** Kills and removes one session. */
export async function deleteTerminalSession(
  sessionId: string,
  signal?: AbortSignal
): Promise<void> {
  await requestNoContent(`${TERMINAL_SESSIONS_URL}/${encodeURIComponent(sessionId)}`, {
    method: 'DELETE',
    signal,
  });
}

/** Same-origin SSE URL for one session. */
export function terminalSessionStreamUrl(sessionId: string): string {
  return `${TERMINAL_SESSIONS_URL}/${encodeURIComponent(sessionId)}/stream`;
}

/** Decodes the base64 payload of one `output` event into raw PTY bytes. */
export function decodeTerminalBytes(encoded: string): Uint8Array {
  const binary = atob(encoded);
  const bytes = new Uint8Array(binary.length);
  for (let index = 0; index < binary.length; index += 1) {
    bytes[index] = binary.charCodeAt(index) & 0xff;
  }
  return bytes;
}

export interface TerminalStreamHandlers {
  onOutput: (bytes: Uint8Array) => void;
  onStatus: (status: TerminalStatus, exitCode: number | null) => void;
  /** The server dropped frames; the caller must re-seed instead of ignoring it. */
  onGap?: (missed: number) => void;
}

/**
 * Parses the server's `gap` frame. A malformed frame returns null so a bad
 * payload can never make the caller throw inside an EventSource listener.
 */
export function parseTerminalGap(data: string): number | null {
  try {
    const payload: unknown = JSON.parse(data);
    if (!isRecord(payload)) return null;
    const missed = payload.missed;
    if (typeof missed !== 'number' || !Number.isFinite(missed) || missed < 0) return null;
    return Math.floor(missed);
  } catch {
    return null;
  }
}

/** Opens the live SSE stream; the caller owns and closes the EventSource. */
export function subscribeTerminalSession(
  sessionId: string,
  handlers: TerminalStreamHandlers
): EventSource {
  const source = new EventSource(terminalSessionStreamUrl(sessionId));
  source.addEventListener('output', (event) => {
    const encoded = (event as MessageEvent<string>).data;
    try {
      handlers.onOutput(decodeTerminalBytes(encoded));
    } catch {
      // A malformed frame is dropped; the next frame still renders.
    }
  });
  source.addEventListener('status', (event) => {
    try {
      const payload: unknown = JSON.parse((event as MessageEvent<string>).data);
      if (!isRecord(payload)) return;
      const status = normalizeTerminalStatus(payload.status);
      if (!status) return;
      const exitCode =
        typeof payload.exitCode === 'number' && Number.isFinite(payload.exitCode)
          ? payload.exitCode
          : null;
      handlers.onStatus(status, exitCode);
    } catch {
      // Ignore a malformed status frame; the next one may be valid.
    }
  });
  source.addEventListener('gap', (event) => {
    const missed = parseTerminalGap((event as MessageEvent<string>).data);
    if (missed === null) return;
    handlers.onGap?.(missed);
  });
  return source;
}

/** Fetch wrapper for 204 routes; keeps the server's JSON error text. */
async function requestNoContent(url: string, init?: RequestInit): Promise<void> {
  const response = await fetch(url, {
    ...init,
    headers: { Accept: 'application/json', ...(init?.headers || {}) },
  });
  if (response.ok) return;
  let raw: unknown = null;
  try {
    raw = await response.json();
  } catch {
    // A non-JSON error still carries its status.
  }
  const message = isRecord(raw) ? asString(raw.error, `${url} returned HTTP ${response.status}`) : `${url} returned HTTP ${response.status}`;
  throw new ApiError(message, response.status, raw);
}

function buildObjectArg(
  typeText: string,
  flatArgs: Record<string, unknown>
): Record<string, unknown> {
  const built: Record<string, unknown> = {};
  const declaration = /([A-Za-z_$][\w$]*)\??\s*:\s*([^;\n}]+)/g;
  let match: RegExpExecArray | null;
  while ((match = declaration.exec(typeText)) !== null) {
    const name = match[1];
    const declaredType = match[2].trim();
    let value: unknown = '';
    if (name === 'sentence') value = 'The quick fox jumped over the lazy dog.';
    else if (name === 'targetWord') value = 'fox';
    else if (/\bboolean\b/.test(declaredType)) value = true;
    else if (/\bnumber\b/.test(declaredType)) value = 0;
    built[name] = Object.prototype.hasOwnProperty.call(flatArgs, name) ? flatArgs[name] : value;
  }
  return built;
}

function goalScopeUrl(scope: ScopeDescriptor): string {
  if (scope.compatibility) throw new Error('goals are unavailable in compatibility mode');
  return `${SCOPES_URL}/${encodeURIComponent(scope.id)}`;
}

function goalRecordFrom(raw: unknown, label: string): GoalRecord {
  const goal = normalizeGoalRecord(isRecord(raw) && 'goal' in raw ? raw.goal : raw);
  if (!goal) throw new SyntaxError(`${label} did not return a goal`);
  return goal;
}

/** Load every goal in the scope plus the active goal/skill pointers. */
export async function fetchGoals(
  scope: ScopeDescriptor,
  signal?: AbortSignal
): Promise<GoalListResult> {
  const raw = await requestJsonDetailed(`${goalScopeUrl(scope)}/goals`, { signal });
  return normalizeGoalList(raw);
}

/** Import a goal from `{ title, intent, constraints? }` or `{ text }`. */
export async function createGoal(
  scope: ScopeDescriptor,
  payload: unknown,
  signal?: AbortSignal
): Promise<GoalRecord> {
  const url = `${goalScopeUrl(scope)}/goals`;
  const raw = await requestJsonDetailed(url, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(payload),
    signal,
  });
  return goalRecordFrom(raw, url);
}

/** Read one goal with its revisions and plans. */
export async function fetchGoalDetail(
  scope: ScopeDescriptor,
  goalId: string,
  signal?: AbortSignal
): Promise<GoalDetailResult> {
  const raw = await requestJsonDetailed(
    `${goalScopeUrl(scope)}/goals/${encodeURIComponent(goalId)}`,
    { signal }
  );
  return normalizeGoalDetail(raw);
}

/** Apply a user edit as a new approved goal revision. */
export async function updateGoal(
  scope: ScopeDescriptor,
  goalId: string,
  payload: unknown,
  signal?: AbortSignal
): Promise<GoalRecord> {
  const url = `${goalScopeUrl(scope)}/goals/${encodeURIComponent(goalId)}`;
  const raw = await requestJsonDetailed(url, {
    method: 'PUT',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(payload),
    signal,
  });
  return goalRecordFrom(raw, url);
}

/** Delete one goal with its revisions and plans. */
export async function deleteGoal(
  scope: ScopeDescriptor,
  goalId: string,
  signal?: AbortSignal
): Promise<void> {
  await requestJsonDetailed(
    `${goalScopeUrl(scope)}/goals/${encodeURIComponent(goalId)}`,
    { method: 'DELETE', signal }
  );
}

/** Approve a proposed goal revision; it becomes the live goal. */
export async function approveGoalRevision(
  scope: ScopeDescriptor,
  goalId: string,
  revision: number,
  signal?: AbortSignal
): Promise<GoalRecord> {
  const url = `${goalScopeUrl(scope)}/goals/${encodeURIComponent(goalId)}/revisions/${revision}/approve`;
  const raw = await requestJsonDetailed(url, { method: 'POST', signal });
  return goalRecordFrom(raw, url);
}

/** Reject a proposed goal revision; the live goal stays unchanged. */
export async function rejectGoalRevision(
  scope: ScopeDescriptor,
  goalId: string,
  revision: number,
  signal?: AbortSignal
): Promise<GoalRevision> {
  const url = `${goalScopeUrl(scope)}/goals/${encodeURIComponent(goalId)}/revisions/${revision}/reject`;
  const raw = await requestJsonDetailed(url, { method: 'POST', signal });
  const parsed = normalizeGoalRevision(raw);
  if (!parsed) throw new SyntaxError(`${url} did not return a goal revision`);
  return parsed;
}

/** List the builtin and custom skills with the active skill id. */
export async function fetchSkills(
  scope: ScopeDescriptor,
  signal?: AbortSignal
): Promise<SkillListResult> {
  const raw = await requestJsonDetailed(`${goalScopeUrl(scope)}/skills`, { signal });
  return normalizeSkillList(raw);
}

function skillFrom(raw: unknown, label: string): SkillRecord {
  const skill = normalizeSkill(isRecord(raw) && 'skill' in raw ? raw.skill : raw);
  if (!skill) throw new SyntaxError(`${label} did not return a skill`);
  return skill;
}

/** Import a custom skill. */
export async function createSkill(
  scope: ScopeDescriptor,
  payload: { name: string; description?: string; instructions: string },
  signal?: AbortSignal
): Promise<SkillRecord> {
  const url = `${goalScopeUrl(scope)}/skills`;
  const raw = await requestJsonDetailed(url, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(payload),
    signal,
  });
  return skillFrom(raw, url);
}

/** Update a custom skill (the builtin skill is immutable). */
export async function updateSkill(
  scope: ScopeDescriptor,
  skillId: string,
  payload: { name: string; description?: string; instructions: string },
  signal?: AbortSignal
): Promise<SkillRecord> {
  const url = `${goalScopeUrl(scope)}/skills/${encodeURIComponent(skillId)}`;
  const raw = await requestJsonDetailed(url, {
    method: 'PUT',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(payload),
    signal,
  });
  return skillFrom(raw, url);
}

/** Delete a custom skill. */
export async function deleteSkill(
  scope: ScopeDescriptor,
  skillId: string,
  signal?: AbortSignal
): Promise<void> {
  await requestJsonDetailed(
    `${goalScopeUrl(scope)}/skills/${encodeURIComponent(skillId)}`,
    { method: 'DELETE', signal }
  );
}

/** List project type/model definitions (schema 21). */
export async function fetchTypes(
  scope: ScopeDescriptor,
  signal?: AbortSignal
): Promise<TypeDefinition[]> {
  const raw = await requestJsonDetailed(`${goalScopeUrl(scope)}/types`, { signal });
  return normalizeTypeList(raw);
}

function typeFrom(raw: unknown, label: string): TypeDefinition {
  const definition = normalizeTypeDefinition(raw);
  if (!definition) throw new SyntaxError(`${label} did not return a type definition`);
  return definition;
}

/** Create one project type/model definition. */
export async function createType(
  scope: ScopeDescriptor,
  payload: Partial<TypeDefinition>,
  signal?: AbortSignal
): Promise<TypeDefinition> {
  const url = `${goalScopeUrl(scope)}/types`;
  const raw = await requestJsonDetailed(url, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(payload),
    signal,
  });
  return typeFrom(raw, url);
}

/** Update one type/model definition. */
export async function updateType(
  scope: ScopeDescriptor,
  typeId: string,
  payload: Partial<TypeDefinition>,
  signal?: AbortSignal
): Promise<TypeDefinition> {
  const url = `${goalScopeUrl(scope)}/types/${encodeURIComponent(typeId)}`;
  const raw = await requestJsonDetailed(url, {
    method: 'PUT',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(payload),
    signal,
  });
  return typeFrom(raw, url);
}

/** Delete one type/model definition. */
export async function deleteType(
  scope: ScopeDescriptor,
  typeId: string,
  signal?: AbortSignal
): Promise<void> {
  await requestJsonDetailed(
    `${goalScopeUrl(scope)}/types/${encodeURIComponent(typeId)}`,
    { method: 'DELETE', signal }
  );
}

/** List annotations and exact status counts; filter defaults to all. */
export async function fetchAnnotations(
  scope: ScopeDescriptor,
  status: string = 'all',
  signal?: AbortSignal
): Promise<AnnotationListResult> {
  const raw = await requestJsonDetailed(
    `${goalScopeUrl(scope)}/annotations?status=${encodeURIComponent(status)}`,
    { signal }
  );
  return normalizeAnnotationList(raw);
}

function annotationFrom(raw: unknown, label: string): Annotation {
  const annotation = normalizeAnnotation(raw);
  if (!annotation) throw new SyntaxError(`${label} did not return an annotation`);
  return annotation;
}

/** Create one user annotation; the target id/kind should name an existing object. */
export async function createAnnotation(
  scope: ScopeDescriptor,
  payload: {
    targetKind: string;
    targetId: string;
    targetName?: string;
    title: string;
    body: string;
  },
  signal?: AbortSignal
): Promise<Annotation> {
  const url = `${goalScopeUrl(scope)}/annotations`;
  const raw = await requestJsonDetailed(url, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(payload),
    signal,
  });
  return annotationFrom(raw, url);
}

/** Read one annotation with its replies. */
export async function fetchAnnotationDetail(
  scope: ScopeDescriptor,
  annotationId: string,
  signal?: AbortSignal
): Promise<{ annotation: Annotation; replies: AnnotationReply[] }> {
  const url = `${goalScopeUrl(scope)}/annotations/${encodeURIComponent(annotationId)}`;
  const raw = await requestJsonDetailed(url, { signal });
  const record = isRecord(raw) ? raw : {};
  const annotation = annotationFrom(record, url);
  const replies = Array.isArray(record.replies)
    ? record.replies
        .map(normalizeAnnotationReply)
        .filter((reply): reply is AnnotationReply => Boolean(reply))
    : [];
  return { annotation, replies };
}

/** Explicit user click: mark one annotation resolved. */
export async function resolveAnnotation(
  scope: ScopeDescriptor,
  annotationId: string,
  signal?: AbortSignal
): Promise<Annotation> {
  const url = `${goalScopeUrl(scope)}/annotations/${encodeURIComponent(annotationId)}/resolve`;
  const raw = await requestJsonDetailed(url, { method: 'POST', signal });
  return annotationFrom(raw, url);
}

/** Explicit user click: dismiss one annotation (kept as history, not deleted). */
export async function dismissAnnotation(
  scope: ScopeDescriptor,
  annotationId: string,
  signal?: AbortSignal
): Promise<Annotation> {
  const url = `${goalScopeUrl(scope)}/annotations/${encodeURIComponent(annotationId)}/dismiss`;
  const raw = await requestJsonDetailed(url, { method: 'POST', signal });
  return annotationFrom(raw, url);
}

/** Reopen a resolved or dismissed annotation. */
export async function reopenAnnotation(
  scope: ScopeDescriptor,
  annotationId: string,
  signal?: AbortSignal
): Promise<Annotation> {
  const url = `${goalScopeUrl(scope)}/annotations/${encodeURIComponent(annotationId)}/reopen`;
  const raw = await requestJsonDetailed(url, { method: 'POST', signal });
  return annotationFrom(raw, url);
}

/** Mark one annotation in progress when its prompt is actually sent to the assistant. */
export async function markAnnotationInProgress(
  scope: ScopeDescriptor,
  annotationId: string,
  signal?: AbortSignal
): Promise<Annotation> {
  const url = `${goalScopeUrl(scope)}/annotations/${encodeURIComponent(annotationId)}/in-progress`;
  const raw = await requestJsonDetailed(url, { method: 'POST', signal });
  return annotationFrom(raw, url);
}

/** List change blueprint previews/apply history with status counts. */
export async function fetchChangeBlueprints(
  scope: ScopeDescriptor,
  status: string = 'all',
  signal?: AbortSignal
): Promise<ChangeListResult> {
  const raw = await requestJsonDetailed(
    `${goalScopeUrl(scope)}/change-blueprints?status=${encodeURIComponent(status)}`,
    { signal }
  );
  return normalizeChangeList(raw);
}

function changeBlueprintFrom(raw: unknown, label: string): ChangeBlueprint {
  const blueprint = normalizeChangeBlueprint(raw);
  if (!blueprint) throw new SyntaxError(`${label} did not return a change blueprint`);
  return blueprint;
}

/** Always create a preview; the server fills base hashes from current files. */
export async function createChangeBlueprint(
  scope: ScopeDescriptor,
  payload: ChangePreviewRequest,
  signal?: AbortSignal
): Promise<ChangeBlueprint> {
  const url = `${goalScopeUrl(scope)}/change-blueprints`;
  const raw = await requestJsonDetailed(url, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(payload),
    signal,
  });
  return changeBlueprintFrom(raw, url);
}

/** Guarded apply: verifies base hashes/spans, writes spans, rescans, resolves annotations. */
export async function applyChangeBlueprint(
  scope: ScopeDescriptor,
  blueprintId: string,
  signal?: AbortSignal
): Promise<ChangeBlueprint> {
  const url = `${goalScopeUrl(scope)}/change-blueprints/${encodeURIComponent(blueprintId)}/apply`;
  const raw = await requestJsonDetailed(url, { method: 'POST', signal });
  return changeBlueprintFrom(raw, url);
}

/** Explicit user promotion of an already-applied blueprint. */
export async function promoteChangeBlueprint(
  scope: ScopeDescriptor,
  blueprintId: string,
  signal?: AbortSignal
): Promise<ChangeBlueprint> {
  const url = `${goalScopeUrl(scope)}/change-blueprints/${encodeURIComponent(blueprintId)}/promote`;
  const raw = await requestJsonDetailed(url, { method: 'POST', signal });
  return changeBlueprintFrom(raw, url);
}

/** Reject a preview blueprint without touching files. */
export async function rejectChangeBlueprint(
  scope: ScopeDescriptor,
  blueprintId: string,
  signal?: AbortSignal
): Promise<ChangeBlueprint> {
  const url = `${goalScopeUrl(scope)}/change-blueprints/${encodeURIComponent(blueprintId)}/reject`;
  const raw = await requestJsonDetailed(url, { method: 'POST', signal });
  return changeBlueprintFrom(raw, url);
}

/** List saved plans, optionally for one goal. */
export async function fetchPlans(
  scope: ScopeDescriptor,
  goalId?: string,
  signal?: AbortSignal
): Promise<PlanRecord[]> {
  const base = `${goalScopeUrl(scope)}/plans`;
  const url = goalId ? `${base}?goalId=${encodeURIComponent(goalId)}` : base;
  const raw = await requestJsonDetailed(url, { signal });
  return normalizePlanList(raw);
}

/** Read one plan with its ordered patches. */
export async function fetchPlan(
  scope: ScopeDescriptor,
  planId: string,
  signal?: AbortSignal
): Promise<PlanRecord> {
  const url = `${goalScopeUrl(scope)}/plans/${encodeURIComponent(planId)}`;
  const raw = await requestJsonDetailed(url, { signal });
  const plan = normalizePlanRecord(isRecord(raw) && 'plan' in raw ? raw.plan : raw);
  if (!plan) throw new SyntaxError(`${url} did not return a plan`);
  return plan;
}

/** Create or replace one plan; the server validates referenced blocks. */
export async function savePlan(
  scope: ScopeDescriptor,
  plan: unknown,
  signal?: AbortSignal
): Promise<PlanRecord> {
  const url = `${goalScopeUrl(scope)}/plans`;
  const raw = await requestJsonDetailed(url, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(plan),
    signal,
  });
  const saved = normalizePlanRecord(isRecord(raw) && 'plan' in raw ? raw.plan : raw);
  if (!saved) throw new SyntaxError(`${url} did not return a plan`);
  return saved;
}

/** Delete one saved plan. */
export async function deletePlan(
  scope: ScopeDescriptor,
  planId: string,
  signal?: AbortSignal
): Promise<void> {
  await requestJsonDetailed(
    `${goalScopeUrl(scope)}/plans/${encodeURIComponent(planId)}`,
    { method: 'DELETE', signal }
  );
}

/** Read the active goal/skill pointers. */
export async function fetchGoalState(
  scope: ScopeDescriptor,
  signal?: AbortSignal
): Promise<GoalState> {
  const raw = await requestJsonDetailed(`${goalScopeUrl(scope)}/goal-state`, { signal });
  return normalizeGoalState(raw);
}

/** Select the active goal and/or skill. */
export async function updateGoalState(
  scope: ScopeDescriptor,
  patch: { activeGoalId?: string | null; activeSkillId?: string | null },
  signal?: AbortSignal
): Promise<GoalState> {
  const raw = await requestJsonDetailed(`${goalScopeUrl(scope)}/goal-state`, {
    method: 'PUT',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(patch),
    signal,
  });
  return normalizeGoalState(raw);
}

function changesUrl(scope: ScopeDescriptor): string | null {
  if (scope.compatibility) return null;
  return `${SCOPES_URL}/${encodeURIComponent(scope.id)}/changes`;
}

/** Same-origin SSE URL for one scope's live graph-change stream. */
export function scopeEventsUrl(scope: ScopeDescriptor): string {
  return `${SCOPES_URL}/${encodeURIComponent(scope.id)}/events`;
}

function stringList(value: unknown): string[] {
  return Array.isArray(value)
    ? value.filter((entry): entry is string => typeof entry === 'string' && entry.length > 0)
    : [];
}

/** Step ids arrive as an array on new servers and as stored JSON on older rows. */
function normalizeChangedStepIds(value: unknown): string[] {
  if (Array.isArray(value)) return stringList(value);
  if (typeof value !== 'string' || !value.trim()) return [];
  try {
    const parsed: unknown = JSON.parse(value);
    return stringList(parsed);
  } catch {
    return [];
  }
}

function normalizeGraphChangeEvent(raw: unknown): GraphChangeEventView | null {
  if (!isRecord(raw)) return null;
  const id = asString(raw.id).trim();
  if (!id) return null;
  return {
    id,
    projectId: asString(firstDefined(raw.projectId, raw.project_id)),
    revision: asNumber(raw.revision, 0),
    source: asString(raw.source, 'manual') || 'manual',
    changedPaths: stringList(firstDefined(raw.changedPaths, raw.changed_paths)),
    addedCount: asNumber(firstDefined(raw.addedCount, raw.added_count), 0),
    modifiedCount: asNumber(firstDefined(raw.modifiedCount, raw.modified_count), 0),
    removedCount: asNumber(firstDefined(raw.removedCount, raw.removed_count), 0),
    movedCount: asNumber(firstDefined(raw.movedCount, raw.moved_count), 0),
    formattedCount: asNumber(firstDefined(raw.formattedCount, raw.formatted_count), 0),
    createdAt: asString(firstDefined(raw.createdAt, raw.created_at)),
  };
}

function normalizeGraphFunctionChange(raw: unknown): GraphFunctionChangeView | null {
  if (!isRecord(raw)) return null;
  const id = asString(raw.id).trim();
  const functionId = asString(firstDefined(raw.functionId, raw.function_id)).trim();
  if (!id || !functionId) return null;
  const diffText = asString(firstDefined(raw.diffText, raw.diff_text));
  const prevAstHash = asString(firstDefined(raw.prevAstHash, raw.prev_ast_hash));
  const nextAstHash = asString(firstDefined(raw.nextAstHash, raw.next_ast_hash));
  const reviewedAt = asString(firstDefined(raw.reviewedAt, raw.reviewed_at));
  return {
    id,
    eventId: asString(firstDefined(raw.eventId, raw.event_id)),
    revision: asNumber(raw.revision, 0),
    functionId,
    functionName: asString(firstDefined(raw.functionName, raw.function_name), functionId),
    filePath: asString(firstDefined(raw.filePath, raw.file_path)),
    changeKind: asString(firstDefined(raw.changeKind, raw.change_kind), 'modified'),
    addedLines: asNumber(firstDefined(raw.addedLines, raw.added_lines), 0),
    removedLines: asNumber(firstDefined(raw.removedLines, raw.removed_lines), 0),
    ...(diffText ? { diffText } : {}),
    ...(prevAstHash ? { prevAstHash } : {}),
    ...(nextAstHash ? { nextAstHash } : {}),
    changedStepIds: normalizeChangedStepIds(
      firstDefined(raw.changedStepIds, raw.changedStepIdsJson, raw.changed_step_ids_json)
    ),
    ...(reviewedAt ? { reviewedAt } : {}),
    createdAt: asString(firstDefined(raw.createdAt, raw.created_at)),
  };
}

/**
 * Read the change ledger for one scope. Rows are normalized one by one so one
 * malformed row never hides the rest; an older server without the route reads
 * as no changes, like the other additive blueprint routes.
 */
export async function fetchProjectChanges(
  scope: ScopeDescriptor,
  unreviewedOnly = true,
  signal?: AbortSignal
): Promise<GraphChangesResponse> {
  const url = changesUrl(scope);
  if (!url) return { events: [], changes: [] };
  const params = new URLSearchParams();
  if (unreviewedOnly) params.set('unreviewed', 'true');
  params.set('limit', '50');
  try {
    const raw = await requestJson(`${url}?${params.toString()}`, { signal });
    if (!isRecord(raw)) throw new SyntaxError(`${url} did not return a change list`);
    return {
      events: Array.isArray(raw.events)
        ? raw.events
            .map(normalizeGraphChangeEvent)
            .filter((event): event is GraphChangeEventView => event !== null)
        : [],
      changes: Array.isArray(raw.changes)
        ? raw.changes
            .map(normalizeGraphFunctionChange)
            .filter((change): change is GraphFunctionChangeView => change !== null)
        : [],
    };
  } catch (error) {
    if (isAbort(error)) throw error;
    if (error instanceof ApiError && (error.status === 404 || error.status === 405)) {
      return { events: [], changes: [] };
    }
    throw error;
  }
}

/** Mark ledger rows reviewed (named ids, or every row); returns the server count. */
export async function reviewProjectChanges(
  scope: ScopeDescriptor,
  body: { functionIds?: string[]; all?: boolean },
  signal?: AbortSignal
): Promise<{ reviewed: number }> {
  const url = changesUrl(scope);
  if (!url) return { reviewed: 0 };
  const raw = await requestJsonDetailed(`${url}/review`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(body),
    signal,
  });
  return { reviewed: isRecord(raw) ? asNumber(raw.reviewed, 0) : 0 };
}
