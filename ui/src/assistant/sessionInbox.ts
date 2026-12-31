/** Validation and ordering for the server-owned pending inbox rows. */
import { asNumber, asString, isRecord } from '../api/http';
import type { SessionPendingInput } from '../types/index';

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
