/** Small HTTP adapter owned by the Source Control UI module. */
import type {
  GraphChangeEventView,
  GraphFunctionChangeView,
  ScopeDescriptor,
  SourceControlArtifactView,
  SourceControlResponse,
} from '../types/index';

const SCOPES_URL = '/api/scopes';

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value);
}

function text(value: unknown, fallback = ''): string {
  return typeof value === 'string' && value.trim() ? value.trim() : fallback;
}

function number(value: unknown, fallback = 0): number {
  return typeof value === 'number' && Number.isFinite(value) ? value : fallback;
}

function list(value: unknown): string[] {
  return Array.isArray(value)
    ? value.filter((entry): entry is string => typeof entry === 'string' && entry.length > 0)
    : [];
}

function artifactFromRaw(raw: unknown): SourceControlArtifactView | null {
  if (!isRecord(raw)) return null;
  const id = text(raw.id);
  if (!id) return null;
  const diffText = text(raw.diffText ?? raw.diff_text);
  const reviewedAt = text(raw.reviewedAt ?? raw.reviewed_at);
  const pendingApproval =
    raw.pendingApproval === true || raw.pending_approval === true;
  return {
    id,
    projectId: text(raw.projectId ?? raw.project_id),
    kind: text(raw.kind, 'blueprint'),
    artifactId: text(raw.artifactId ?? raw.artifact_id),
    title: text(raw.title, 'Change'),
    changeKind: text(raw.changeKind ?? raw.change_kind, 'modified'),
    subtitle: text(raw.subtitle),
    ...(diffText ? { diffText } : {}),
    source: text(raw.source, 'user'),
    ...(reviewedAt ? { reviewedAt } : {}),
    ...(pendingApproval ? { pendingApproval: true } : {}),
    createdAt: text(raw.createdAt ?? raw.created_at),
  };
}

function eventFromRaw(raw: unknown): GraphChangeEventView | null {
  if (!isRecord(raw)) return null;
  const id = text(raw.id);
  if (!id) return null;
  return {
    id,
    projectId: text(raw.projectId ?? raw.project_id),
    revision: number(raw.revision),
    source: text(raw.source, 'manual'),
    changedPaths: list(raw.changedPaths ?? raw.changed_paths),
    addedCount: number(raw.addedCount ?? raw.added_count),
    modifiedCount: number(raw.modifiedCount ?? raw.modified_count),
    removedCount: number(raw.removedCount ?? raw.removed_count),
    movedCount: number(raw.movedCount ?? raw.moved_count),
    formattedCount: number(raw.formattedCount ?? raw.formatted_count),
    createdAt: text(raw.createdAt ?? raw.created_at),
  };
}

function changeFromRaw(raw: unknown): GraphFunctionChangeView | null {
  if (!isRecord(raw)) return null;
  const id = text(raw.id);
  const functionId = text(raw.functionId ?? raw.function_id);
  if (!id || !functionId) return null;
  const diffText = text(raw.diffText ?? raw.diff_text);
  const prevAstHash = text(raw.prevAstHash ?? raw.prev_ast_hash);
  const nextAstHash = text(raw.nextAstHash ?? raw.next_ast_hash);
  const reviewedAt = text(raw.reviewedAt ?? raw.reviewed_at);
  const changedStepIds = Array.isArray(raw.changedStepIds)
    ? list(raw.changedStepIds)
    : list(raw.changedStepIdsJson);
  return {
    id,
    eventId: text(raw.eventId ?? raw.event_id),
    revision: number(raw.revision),
    functionId,
    functionName: text(raw.functionName ?? raw.function_name, functionId),
    filePath: text(raw.filePath ?? raw.file_path),
    changeKind: text(raw.changeKind ?? raw.change_kind, 'modified'),
    addedLines: number(raw.addedLines ?? raw.added_lines),
    removedLines: number(raw.removedLines ?? raw.removed_lines),
    ...(diffText ? { diffText } : {}),
    ...(prevAstHash ? { prevAstHash } : {}),
    ...(nextAstHash ? { nextAstHash } : {}),
    changedStepIds,
    ...(reviewedAt ? { reviewedAt } : {}),
    createdAt: text(raw.createdAt ?? raw.created_at),
  };
}

function emptyResponse(): SourceControlResponse {
  return {
    events: [],
    changes: [],
    artifacts: [],
    counts: { changedFiles: 0, changedBlueprints: 0, pending: 0, total: 0 },
  };
}

function sourceControlUrl(scope: ScopeDescriptor): string | null {
  if (scope.compatibility) return null;
  return `${SCOPES_URL}/${encodeURIComponent(scope.id)}/source-control`;
}

/** Fetch the unified Source Control view; missing route reads as empty. */
export async function fetchSourceControl(
  scope: ScopeDescriptor,
  signal?: AbortSignal
): Promise<SourceControlResponse> {
  const url = sourceControlUrl(scope);
  if (!url) return emptyResponse();
  const response = await fetch(`${url}?limit=200`, { signal });
  if (response.status === 404 || response.status === 405) return emptyResponse();
  if (!response.ok) throw new Error(`Source Control request failed (${response.status})`);
  const raw: unknown = await response.json();
  if (!isRecord(raw)) throw new SyntaxError(`${url} did not return a source control view`);
  const events = Array.isArray(raw.events)
    ? raw.events.map(eventFromRaw).filter((row): row is GraphChangeEventView => row !== null)
    : [];
  const changes = Array.isArray(raw.changes)
    ? raw.changes.map(changeFromRaw).filter((row): row is GraphFunctionChangeView => row !== null)
    : [];
  const artifacts = Array.isArray(raw.artifacts)
    ? raw.artifacts.map(artifactFromRaw).filter((row): row is SourceControlArtifactView => row !== null)
    : [];
  const countsRaw = isRecord(raw.counts) ? raw.counts : {};
  return {
    events,
    changes,
    artifacts,
    counts: {
      changedFiles: number(countsRaw.changedFiles ?? countsRaw.changed_files),
      changedBlueprints: number(countsRaw.changedBlueprints ?? countsRaw.changed_blueprints),
      pending: number(countsRaw.pending),
      total: number(countsRaw.total),
    },
  };
}

/** Mark artifact and/or graph ledger rows reviewed on the unified route. */
export async function reviewSourceControl(
  scope: ScopeDescriptor,
  body: { artifactIds?: string[]; functionIds?: string[]; all?: boolean },
  signal?: AbortSignal
): Promise<{ reviewed: number }> {
  const url = sourceControlUrl(scope);
  if (!url) return { reviewed: 0 };
  const response = await fetch(`${url}/review`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(body),
    signal,
  });
  if (!response.ok) throw new Error(`Source Control review failed (${response.status})`);
  const raw: unknown = await response.json();
  return { reviewed: isRecord(raw) ? number(raw.reviewed) : 0 };
}
