/**
 * Pure Source Control view model: group graph-ledger rows into changed files
 * and expose artifact rows beside them for the drawer and trigger badge.
 */
import type {
  GraphFunctionChangeView,
  SourceControlArtifactView,
  SourceControlResponse,
} from '../types/index';

export type ChangeBadge = 'A' | 'M' | 'D';

/** One selectable changed-file row in the drawer's left column. */
export interface ChangedFileRow {
  id: string;
  path: string;
  badge: ChangeBadge;
  addedLines: number;
  removedLines: number;
  diffText?: string;
  revision: number;
  source: string;
  rows: GraphFunctionChangeView[];
  title: string;
  subtitle: string;
  typeChip: string;
}

/** One selectable changed-artifact row in the drawer's left column. */
export interface ChangedArtifactRow {
  id: string;
  artifactId: string;
  kind: string;
  title: string;
  badge: ChangeBadge;
  subtitle: string;
  diffText?: string;
  source: string;
  reviewedAt?: string;
  createdAt: string;
  typeChip: string;
}

export type SourceControlSelection =
  | { kind: 'artifact'; row: ChangedArtifactRow }
  | { kind: 'file'; row: ChangedFileRow };

export interface SourceControlFocus {
  kind: 'artifact' | 'file';
  id: string;
}

export interface SourceControlModel {
  artifacts: ChangedArtifactRow[];
  files: ChangedFileRow[];
  total: number;
  pending: number;
}

function badgeForChangeKind(kind: string): ChangeBadge {
  if (kind === 'added') return 'A';
  if (kind === 'removed') return 'D';
  return 'M';
}

function fileBadge(rows: GraphFunctionChangeView[]): ChangeBadge {
  if (rows.length && rows.every((row) => row.changeKind === 'added')) return 'A';
  if (rows.length && rows.every((row) => row.changeKind === 'removed')) return 'D';
  return 'M';
}

/** Group per-function ledger rows into one row per source file. */
export function groupChangedFiles(response: SourceControlResponse): ChangedFileRow[] {
  const sourceByEvent = new Map<string, string>();
  for (const event of response.events) sourceByEvent.set(event.id, event.source);
  const byPath = new Map<string, GraphFunctionChangeView[]>();
  for (const row of response.changes) {
    const path = row.filePath || 'unknown';
    const list = byPath.get(path) ?? [];
    list.push(row);
    byPath.set(path, list);
  }
  const files: ChangedFileRow[] = [];
  for (const [path, rows] of byPath) {
    const sorted = [...rows].sort((a, b) => b.revision - a.revision);
    const latest = sorted[0];
    const addedLines = rows.reduce((sum, row) => sum + Math.max(0, row.addedLines), 0);
    const removedLines = rows.reduce((sum, row) => sum + Math.max(0, row.removedLines), 0);
    const diffRow = rows.find((row) => row.diffText) ?? latest;
    const badge = fileBadge(rows);
    const source = sourceByEvent.get(latest.eventId) || '';
    const names = rows.map((row) => row.functionName).filter(Boolean);
    const subtitle =
      addedLines || removedLines
        ? `+${addedLines} −${removedLines}`
        : names.length
          ? `${names.length} function${names.length === 1 ? '' : 's'}`
          : latest.changeKind;
    files.push({
      id: path,
      path,
      badge,
      addedLines,
      removedLines,
      ...(diffRow.diffText ? { diffText: diffRow.diffText } : {}),
      revision: latest.revision,
      source,
      rows,
      title: path,
      subtitle,
      typeChip: 'file change',
    });
  }
  return files.sort((a, b) => b.revision - a.revision || a.path.localeCompare(b.path));
}

/** Normalize artifact rows for the drawer. */
export function artifactRows(artifacts: SourceControlArtifactView[]): ChangedArtifactRow[] {
  return artifacts.map((artifact) => ({
    id: artifact.id,
    artifactId: artifact.artifactId,
    kind: artifact.kind,
    title: artifact.title,
    badge: badgeForChangeKind(artifact.changeKind),
    subtitle: artifact.subtitle || artifact.changeKind,
    ...(artifact.diffText ? { diffText: artifact.diffText } : {}),
    source: artifact.source,
    ...(artifact.reviewedAt ? { reviewedAt: artifact.reviewedAt } : {}),
    createdAt: artifact.createdAt,
    typeChip: 'blueprint change',
  }));
}

/** Derive counts from rows when an older server omits the counts block. */
export function sourceControlModel(response: SourceControlResponse): SourceControlModel {
  const artifacts = artifactRows(response.artifacts);
  const files = groupChangedFiles(response);
  const pendingArtifacts = artifacts.filter((row) => !row.reviewedAt).length;
  const pendingFiles = files.filter((file) => file.rows.some((row) => !row.reviewedAt)).length;
  const derivedPending = pendingArtifacts + pendingFiles;
  const derivedTotal = artifacts.length + files.length;
  const counts = response.counts;
  const hasCounts = counts && (counts.total > 0 || counts.pending > 0 || counts.changedFiles > 0);
  return {
    artifacts,
    files,
    total: hasCounts && counts.total > 0 ? counts.total : derivedTotal,
    // The badge counts distinct pending files + unreviewed artifacts, matching
    // the grouped list; fall back to the server count when rows are absent.
    pending: derivedPending > 0 ? derivedPending : hasCounts ? counts.pending : 0,
  };
}

/** Pick the initial selection, honoring a focus requested by the popover. */
export function initialSelection(
  model: SourceControlModel,
  focus?: SourceControlFocus | null,
  preferredArtifactId?: string
): SourceControlSelection | null {
  if (focus?.kind === 'artifact') {
    const row = model.artifacts.find((entry) => entry.id === focus.id || entry.artifactId === focus.id);
    if (row) return { kind: 'artifact', row };
  }
  if (focus?.kind === 'file') {
    const row = model.files.find((entry) => entry.path === focus.id || entry.rows.some((fn) => fn.functionId === focus.id));
    if (row) return { kind: 'file', row };
  }
  if (preferredArtifactId) {
    const row = model.artifacts.find((entry) => entry.id === preferredArtifactId);
    if (row) return { kind: 'artifact', row };
  }
  if (model.artifacts.length) return { kind: 'artifact', row: model.artifacts[0] };
  if (model.files.length) return { kind: 'file', row: model.files[0] };
  return null;
}

/** Source-control awareness for one open file: pending vs accepted function rows. */
export interface FileSourceControlSummary {
  filePath: string;
  pendingCount: number;
  reviewedCount: number;
  totalCount: number;
  pendingFunctionIds: string[];
  reviewedFunctionIds: string[];
  pendingAddedLines: number;
  pendingRemovedLines: number;
  status: 'clean' | 'pending' | 'accepted';
}

function normalizedPath(path: string): string {
  return path
    .replace(/\\/g, '/')
    .replace(/\/+/g, '/')
    .replace(/^\.\//, '')
    .replace(/^\/+/, '');
}

export function sourceControlForFile(
  response: SourceControlResponse,
  filePath: string
): FileSourceControlSummary {
  const target = normalizedPath(filePath);
  const rows = response.changes.filter((row) => normalizedPath(row.filePath) === target);
  const pending = rows.filter((row) => !row.reviewedAt);
  const reviewed = rows.filter((row) => Boolean(row.reviewedAt));
  return {
    filePath: target,
    pendingCount: pending.length,
    reviewedCount: reviewed.length,
    totalCount: rows.length,
    pendingFunctionIds: pending.map((row) => row.functionId),
    reviewedFunctionIds: reviewed.map((row) => row.functionId),
    pendingAddedLines: pending.reduce((sum, row) => sum + Math.max(0, row.addedLines), 0),
    pendingRemovedLines: pending.reduce((sum, row) => sum + Math.max(0, row.removedLines), 0),
    status: pending.length ? 'pending' : reviewed.length ? 'accepted' : 'clean',
  };
}

/** History rows merged newest first from graph events and artifact mutations. */
export interface HistoryRow {
  id: string;
  title: string;
  detail: string;
  createdAt: string;
  tone: 'file' | 'artifact';
}

export function historyRows(response: SourceControlResponse): HistoryRow[] {
  const rows: HistoryRow[] = [];
  for (const event of response.events) {
    rows.push({
      id: `event-${event.id}`,
      title: `${event.source} rescan · r${event.revision}`,
      detail: `${event.changedPaths.length} file${event.changedPaths.length === 1 ? '' : 's'} · +${event.addedCount} ~${event.modifiedCount} −${event.removedCount}`,
      createdAt: event.createdAt,
      tone: 'file',
    });
  }
  for (const artifact of response.artifacts) {
    rows.push({
      id: `artifact-${artifact.id}`,
      title: artifact.title,
      detail: `${artifact.changeKind} · ${artifact.subtitle}`,
      createdAt: artifact.createdAt,
      tone: 'artifact',
    });
  }
  return rows.sort((a, b) => (a.createdAt < b.createdAt ? 1 : a.createdAt > b.createdAt ? -1 : 0));
}
