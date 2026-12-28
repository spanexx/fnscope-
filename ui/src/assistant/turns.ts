/**
 * Pure helpers for server-owned turn ids and turn status responses. Kept
 * DOM-free so the assistant can capture Stop targets deterministically.
 */
import type {
  AssistantResponse,
  AssistantTurnStatusResponse,
  AssistantTurnView,
} from '../types/index';

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value);
}

/** Accepts only a safe `trn_…` id; malformed ids fall back to legacy cancel. */
export function normalizeTurnId(value: unknown): string | null {
  if (typeof value !== 'string') return null;
  const trimmed = value.trim();
  if (!trimmed || trimmed.length > 80 || !trimmed.startsWith('trn_')) return null;
  if (trimmed.includes('/') || trimmed.includes('\\')) return null;
  return trimmed;
}

/** Reads the turn id from an ask response, when the server returned one. */
export function responseTurnId(
  response: Pick<AssistantResponse, 'turnId'> | null | undefined
): string | null {
  return normalizeTurnId(response?.turnId);
}

/** Reads the turn id from one live SSE frame payload. */
export function streamTurnId(frame: unknown): string | null {
  if (!isRecord(frame)) return null;
  return normalizeTurnId(frame.turnId);
}

/** Normalizes one active/queued turn row from the status route. */
export function normalizeTurnView(value: unknown): AssistantTurnView | null {
  if (!isRecord(value)) return null;
  const id = normalizeTurnId(value.id);
  if (!id) return null;
  const ownerKind = typeof value.ownerKind === 'string' ? value.ownerKind.trim() : '';
  const status = typeof value.status === 'string' ? value.status.trim() : '';
  if (!ownerKind || !status) return null;
  return {
    id,
    ...(typeof value.projectScopeId === 'string' && value.projectScopeId.trim()
      ? { projectScopeId: value.projectScopeId.trim() }
      : {}),
    ...(typeof value.ownerKey === 'string' && value.ownerKey.trim()
      ? { ownerKey: value.ownerKey.trim() }
      : {}),
    ...(typeof value.origin === 'string' && value.origin.trim()
      ? { origin: value.origin.trim() }
      : {}),
    ownerKind,
    status,
    ...(typeof value.queuedAt === 'string' && value.queuedAt.trim()
      ? { queuedAt: value.queuedAt.trim() }
      : {}),
    ...(typeof value.startedAt === 'string' && value.startedAt.trim()
      ? { startedAt: value.startedAt.trim() }
      : {}),
  };
}

/** Normalizes the assistant status route response, dropping malformed rows. */
export function normalizeTurnStatus(raw: unknown): AssistantTurnStatusResponse {
  if (!isRecord(raw)) return { queued: [] };
  const activeTurn = normalizeTurnView(raw.activeTurn);
  const queued = Array.isArray(raw.queued)
    ? raw.queued
        .map(normalizeTurnView)
        .filter((turn): turn is AssistantTurnView => turn !== null)
    : [];
  return {
    ...(activeTurn ? { activeTurn } : {}),
    queued,
  };
}
