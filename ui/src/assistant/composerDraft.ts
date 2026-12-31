/** Per-scope composer draft persistence across reloads and computer restarts. */

import type { ContextRef, ContextTargetKind } from '../types/index';
import type { AssistantMention } from './askContext';
import { normalizeQuotedRange, type QuotedFileRange } from './quotedRanges';

export interface StoredComposerDraft {
  question: string;
  mode: 'plan' | 'build';
  access: 'full' | 'limited';
  attachViewport: boolean;
  mentions: AssistantMention[];
  include: string[];
  contextRefs: ContextRef[];
  quotedRanges: QuotedFileRange[];
  replyTo: { seq: number; content: string } | null;
}

const PREFIX = 'fnscope-assistant-composer:';
const CONTEXT_KINDS: ReadonlySet<ContextTargetKind> = new Set([
  'project',
  'view',
  'schema',
  'annotation',
  'draft',
  'type',
  'function',
  'file',
  'goal',
  'skill',
]);

export function composerDraftKey(scopeId: string): string {
  return `${PREFIX}${scopeId}`;
}

function normalizeMention(value: unknown): AssistantMention | null {
  if (typeof value !== 'object' || value === null || Array.isArray(value)) return null;
  const record = value as Record<string, unknown>;
  if (
    typeof record.id !== 'string' ||
    typeof record.label !== 'string' ||
    typeof record.detail !== 'string'
  ) {
    return null;
  }
  const id = record.id.trim();
  if (!id) return null;
  const seq = Number(record.seq);
  return {
    seq: Number.isFinite(seq) ? seq : 0,
    id,
    label: record.label,
    detail: record.detail,
  };
}

function normalizeContextRef(value: unknown): ContextRef | null {
  if (typeof value !== 'object' || value === null || Array.isArray(value)) return null;
  const record = value as Record<string, unknown>;
  if (typeof record.kind !== 'string' || typeof record.id !== 'string') return null;
  if (!CONTEXT_KINDS.has(record.kind as ContextTargetKind)) return null;
  const id = record.id.trim();
  if (!id) return null;
  return { kind: record.kind as ContextTargetKind, id };
}

export function readComposerDraft(scopeId: string): Partial<StoredComposerDraft> | null {
  if (typeof window === 'undefined') return null;
  try {
    const raw = window.localStorage.getItem(composerDraftKey(scopeId));
    if (!raw) return null;
    const parsed = JSON.parse(raw) as unknown;
    if (typeof parsed !== 'object' || parsed === null || Array.isArray(parsed)) return null;
    const record = parsed as Record<string, unknown>;
    const draft: Partial<StoredComposerDraft> = {};
    if (typeof record.question === 'string') draft.question = record.question;
    if (record.mode === 'plan' || record.mode === 'build') draft.mode = record.mode;
    if (record.access === 'full' || record.access === 'limited') draft.access = record.access;
    if (typeof record.attachViewport === 'boolean') draft.attachViewport = record.attachViewport;
    if (Array.isArray(record.mentions)) {
      draft.mentions = record.mentions
        .map(normalizeMention)
        .filter((entry): entry is AssistantMention => entry !== null);
    }
    if (Array.isArray(record.include)) {
      draft.include = record.include.filter((item): item is string => typeof item === 'string');
    }
    if (Array.isArray(record.contextRefs)) {
      draft.contextRefs = record.contextRefs
        .map(normalizeContextRef)
        .filter((entry): entry is ContextRef => entry !== null);
    }
    if (Array.isArray(record.quotedRanges)) {
      draft.quotedRanges = record.quotedRanges
        .map(normalizeQuotedRange)
        .filter((entry): entry is QuotedFileRange => entry !== null);
    }
    if (typeof record.replyTo === 'object' && record.replyTo !== null) {
      const reply = record.replyTo as Record<string, unknown>;
      if (
        typeof reply.seq === 'number' &&
        Number.isFinite(reply.seq) &&
        typeof reply.content === 'string'
      ) {
        draft.replyTo = { seq: reply.seq, content: reply.content };
      }
    } else if (record.replyTo === null) {
      draft.replyTo = null;
    }
    return draft;
  } catch {
    return null;
  }
}

export function isComposerDraftEmpty(draft: StoredComposerDraft): boolean {
  return (
    !draft.question.trim() &&
    draft.mentions.length === 0 &&
    draft.include.length === 0 &&
    draft.contextRefs.length === 0 &&
    draft.quotedRanges.length === 0 &&
    !draft.replyTo &&
    !draft.attachViewport &&
    draft.mode === 'build' &&
    draft.access === 'full'
  );
}

export function writeComposerDraft(scopeId: string, draft: StoredComposerDraft): void {
  if (typeof window === 'undefined') return;
  try {
    if (isComposerDraftEmpty(draft)) {
      window.localStorage.removeItem(composerDraftKey(scopeId));
      return;
    }
    window.localStorage.setItem(composerDraftKey(scopeId), JSON.stringify(draft));
  } catch {
    // Storage can be blocked; the live composer state still works.
  }
}

export function clearComposerDraft(scopeId: string): void {
  if (typeof window === 'undefined') return;
  try {
    window.localStorage.removeItem(composerDraftKey(scopeId));
  } catch {
    // Ignore blocked storage.
  }
}

/** Updates only the stored agent mode immediately so an instant reload keeps it. */
export function persistComposerMode(scopeId: string, mode: 'plan' | 'build'): void {
  if (typeof window === 'undefined' || !scopeId) return;
  try {
    const existing = readComposerDraft(scopeId) ?? {};
    window.localStorage.setItem(composerDraftKey(scopeId), JSON.stringify({ ...existing, mode }));
  } catch {
    // Storage can be blocked; the project-level agent mode key still applies on reload.
  }
}
