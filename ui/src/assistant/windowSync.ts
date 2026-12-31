/**
 * Cross-window assistant state handoff.
 *
 * The main window owns the conversation; a detached assistant window asks for
 * one validated snapshot over a BroadcastChannel so it never boots from a stale
 * archive fetch while a turn is running.
 */
import { useEffect, useMemo, useRef } from 'react';
import type {
  AgentEventView,
  AssistantContextSummary,
  AssistantUsage,
  SessionPendingInput,
} from '../types/index';
import { nextWorkspaceStamp, shouldAcceptWorkspaceStamp } from '../state/panelSync';
import type { AssistantMention } from './askContext';
import type { ActionChip } from './actions';
import type { Turn } from './AssistantProvider';
import { orderTurns } from './turnMerge';

/** One channel name shared by the main window and the assistant pop-out. */
export const ASSISTANT_SYNC_CHANNEL = 'fnscope-assistant-sync';

/** Validated conversation state carried between windows. */
export interface AssistantWindowSnapshot {
  /** Project root/id that owns these turns; drops snapshots from another project. */
  scopeKey: string;
  sessionId: string | null;
  turns: Turn[];
  pending: SessionPendingInput[];
  busy: boolean;
  stamp: number;
}

/** Messages understood on the assistant sync channel. */
export type AssistantSyncMessage =
  | { type: 'hello' }
  | { type: 'state'; state: AssistantWindowSnapshot; reply?: boolean };

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value);
}

function finiteNumber(value: unknown): number | null {
  return typeof value === 'number' && Number.isFinite(value) ? value : null;
}

function stringList(value: unknown): string[] | null {
  if (!Array.isArray(value)) return null;
  return value.every((entry) => typeof entry === 'string') ? value.slice() : null;
}

function normalizeEvent(value: unknown): AgentEventView | null {
  if (!isRecord(value)) return null;
  const seq = finiteNumber(value.seq);
  if (seq === null || seq < 0 || typeof value.kind !== 'string' || !value.kind) return null;
  if (!isRecord(value.payload)) return null;
  if (typeof value.createdAt !== 'string') return null;
  if (value.callId !== undefined && value.callId !== null && typeof value.callId !== 'string') {
    return null;
  }
  return {
    seq,
    kind: value.kind,
    ...(value.callId === undefined ? {} : { callId: value.callId as string | null }),
    payload: value.payload,
    createdAt: value.createdAt,
  };
}

function normalizeEvents(value: unknown): AgentEventView[] | null {
  if (!Array.isArray(value)) return null;
  const events: AgentEventView[] = [];
  for (const entry of value) {
    const event = normalizeEvent(entry);
    if (!event) return null;
    events.push(event);
  }
  return events;
}

function normalizeUsage(value: unknown): AssistantUsage | null | undefined {
  if (value === undefined) return undefined;
  if (!isRecord(value)) return null;
  const keys = ['inputTokens', 'outputTokens', 'reasoningTokens', 'cachedTokens', 'totalTokens'] as const;
  const out = {} as AssistantUsage;
  for (const key of keys) {
    const count = finiteNumber(value[key]);
    if (count === null) return null;
    out[key] = count;
  }
  return out;
}

function normalizeContext(value: unknown): AssistantContextSummary | null | undefined {
  if (value === undefined) return undefined;
  if (!isRecord(value)) return null;
  if (typeof value.fnId !== 'string' || typeof value.name !== 'string') return null;
  if (typeof value.sourceIncluded !== 'boolean' || typeof value.sourceTruncated !== 'boolean') {
    return null;
  }
  const numbers = ['callers', 'callees', 'steps', 'included'] as const;
  const out: Partial<AssistantContextSummary> = {
    fnId: value.fnId,
    name: value.name,
    sourceIncluded: value.sourceIncluded,
    sourceTruncated: value.sourceTruncated,
  };
  for (const key of numbers) {
    const count = finiteNumber(value[key]);
    if (count === null) return null;
    out[key] = count;
  }
  const deduped = value.deduped === undefined ? undefined : stringList(value.deduped);
  const omittedInline =
    value.omittedInline === undefined ? undefined : stringList(value.omittedInline);
  if (deduped === null || omittedInline === null) return null;
  if (value.spilled !== undefined) {
    if (!isRecord(value.spilled)) return null;
    if (
      typeof value.spilled.path !== 'string' ||
      finiteNumber(value.spilled.chars) === null ||
      finiteNumber(value.spilled.lines) === null
    ) {
      return null;
    }
    out.spilled = {
      path: value.spilled.path,
      chars: value.spilled.chars as number,
      lines: value.spilled.lines as number,
    };
  }
  return out as AssistantContextSummary;
}

function normalizeMentions(value: unknown): AssistantMention[] | null | undefined {
  if (value === undefined) return undefined;
  if (!Array.isArray(value)) return null;
  const mentions: AssistantMention[] = [];
  for (const entry of value) {
    if (!isRecord(entry)) return null;
    const seq = finiteNumber(entry.seq);
    if (
      seq === null ||
      typeof entry.id !== 'string' ||
      typeof entry.label !== 'string' ||
      typeof entry.detail !== 'string'
    ) {
      return null;
    }
    mentions.push({ seq, id: entry.id, label: entry.label, detail: entry.detail });
  }
  return mentions;
}

function normalizeActions(value: unknown): ActionChip[] | null | undefined {
  if (value === undefined) return undefined;
  if (!Array.isArray(value)) return null;
  const statuses = ['queued', 'running', 'done', 'failed', 'confirmation-required', 'cancelled'];
  const actions: ActionChip[] = [];
  for (const entry of value) {
    if (!isRecord(entry) || !isRecord(entry.envelope)) return null;
    const envelope = entry.envelope;
    if (typeof envelope.verb !== 'string' || typeof envelope.action !== 'string') return null;
    if (!isRecord(envelope.args)) return null;
    if (typeof entry.id !== 'string' || typeof entry.message !== 'string') return null;
    if (typeof entry.status !== 'string' || !statuses.includes(entry.status)) return null;
    actions.push({
      id: entry.id,
      envelope: {
        verb: envelope.verb,
        action: envelope.action,
        args: envelope.args,
        ...(typeof envelope.reason === 'string' ? { reason: envelope.reason } : {}),
      },
      status: entry.status as ActionChip['status'],
      message: entry.message,
      ...(typeof entry.preview === 'string' ? { preview: entry.preview } : {}),
      ...(typeof entry.error === 'string' ? { error: entry.error } : {}),
      ...(entry.data === undefined ? {} : { data: entry.data }),
    });
  }
  return actions;
}

function normalizeTurn(value: unknown): Turn | null {
  if (!isRecord(value)) return null;
  const id = finiteNumber(value.id);
  if (id === null || (value.role !== 'user' && value.role !== 'assistant')) return null;
  if (typeof value.content !== 'string') return null;
  const turn: Turn = { id, role: value.role, content: value.content };
  if (value.seq !== undefined) {
    const seq = finiteNumber(value.seq);
    if (seq === null || seq <= 0) return null;
    turn.seq = seq;
  }
  const statuses = ['streaming', 'awaiting_confirmation', 'complete', 'interrupted', 'cancelled', 'error', 'failed'];
  if (value.status !== undefined) {
    if (typeof value.status !== 'string' || !statuses.includes(value.status)) return null;
    turn.status = value.status as Turn['status'];
  }
  const context = normalizeContext(value.context);
  if (context === null) return null;
  if (context) turn.context = context;
  const mentions = normalizeMentions(value.mentions);
  if (mentions === null) return null;
  if (mentions) turn.mentions = mentions;
  const actions = normalizeActions(value.actions);
  if (actions === null) return null;
  if (actions) turn.actions = actions;
  const usage = normalizeUsage(value.usage);
  if (usage === null) return null;
  if (usage) turn.usage = usage;
  if (value.events !== undefined) {
    const events = normalizeEvents(value.events);
    if (!events) return null;
    turn.events = events;
  }
  if (value.childScopes !== undefined) {
    if (!isRecord(value.childScopes)) return null;
    const childScopes: Record<string, AgentEventView[]> = {};
    for (const [key, list] of Object.entries(value.childScopes)) {
      const events = normalizeEvents(list);
      if (!events) return null;
      childScopes[key] = events;
    }
    turn.childScopes = childScopes;
  }
  if (value.model !== undefined) {
    if (typeof value.model !== 'string') return null;
    turn.model = value.model;
  }
  if (value.durationMs !== undefined) {
    const durationMs = finiteNumber(value.durationMs);
    if (durationMs === null) return null;
    turn.durationMs = durationMs;
  }
  if (value.origin !== undefined) {
    if (typeof value.origin !== 'string') return null;
    turn.origin = value.origin;
  }
  if (value.viewport !== undefined) {
    if (typeof value.viewport !== 'boolean') return null;
    if (value.viewport) turn.viewport = true;
  }
  if (value.replyTo !== undefined) {
    if (!isRecord(value.replyTo)) return null;
    const seq = finiteNumber(value.replyTo.seq);
    if (seq === null || typeof value.replyTo.snippet !== 'string') return null;
    turn.replyTo = { seq, snippet: value.replyTo.snippet };
  }
  return turn;
}

function normalizePending(value: unknown): SessionPendingInput[] | null {
  if (!Array.isArray(value)) return null;
  const pending: SessionPendingInput[] = [];
  for (const entry of value) {
    if (!isRecord(entry)) return null;
    const seq = finiteNumber(entry.seq);
    if (seq === null || typeof entry.id !== 'string' || !entry.id) return null;
    if (typeof entry.text !== 'string') return null;
    if (typeof entry.createdAt !== 'string') return null;
    if (entry.delivery !== 'queue' && entry.delivery !== 'steer') return null;
    pending.push({
      id: entry.id,
      seq,
      delivery: entry.delivery,
      text: entry.text,
      createdAt: entry.createdAt,
    });
  }
  return pending;
}

/** Accept only a complete, typed snapshot; one bad field drops the message. */
export function normalizeAssistantSnapshot(value: unknown): AssistantWindowSnapshot | null {
  if (!isRecord(value)) return null;
  if (typeof value.scopeKey !== 'string' || !value.scopeKey.trim()) return null;
  if (value.sessionId !== null && typeof value.sessionId !== 'string') return null;
  if (typeof value.busy !== 'boolean') return null;
  const stamp = finiteNumber(value.stamp);
  if (stamp === null || stamp < 0) return null;
  if (!Array.isArray(value.turns)) return null;
  const turns: Turn[] = [];
  for (const entry of value.turns) {
    const turn = normalizeTurn(entry);
    if (!turn) return null;
    turns.push(turn);
  }
  const pending = normalizePending(value.pending);
  if (!pending) return null;
  return {
    scopeKey: value.scopeKey.trim(),
    sessionId: value.sessionId as string | null,
    turns: orderTurns(turns),
    pending,
    busy: value.busy,
    stamp: Math.floor(stamp),
  };
}

/** Parse one channel payload; unknown message kinds are ignored. */
export function normalizeAssistantSyncMessage(value: unknown): AssistantSyncMessage | null {
  if (!isRecord(value)) return null;
  if (value.type === 'hello') return { type: 'hello' };
  if (value.type !== 'state') return null;
  const state = normalizeAssistantSnapshot(value.state);
  if (!state) return null;
  return value.reply === true
    ? { type: 'state', state, reply: true }
    : { type: 'state', state };
}

/** A live channel handle; `post` is a no-op where BroadcastChannel is unavailable. */
export interface AssistantSync {
  post: (message: AssistantSyncMessage) => void;
  close: () => void;
}

/** Opens the assistant handoff channel and delivers parsed messages. */
export function openAssistantSync(onMessage: (message: AssistantSyncMessage) => void): AssistantSync {
  if (typeof BroadcastChannel === 'undefined') return { post: () => {}, close: () => {} };
  const channel = new BroadcastChannel(ASSISTANT_SYNC_CHANNEL);
  channel.onmessage = (event: MessageEvent) => {
    const message = normalizeAssistantSyncMessage(event.data);
    if (message) onMessage(message);
  };
  return {
    post: (message) => {
      try {
        channel.postMessage(message);
      } catch {
        // A closed channel must not break the panel interaction.
      }
    },
    close: () => {
      channel.onmessage = null;
      channel.close();
    },
  };
}

export interface AssistantWindowSyncOptions {
  /** True only inside the detached assistant window. */
  panelWindow: boolean;
  scopeKey: string;
  sessionId: string | null;
  turns: Turn[];
  pending: SessionPendingInput[];
  busy: boolean;
  onApply: (snapshot: AssistantWindowSnapshot) => void;
}

/**
 * Main window broadcasts snapshots and answers hello; the pop-out asks once on
 * mount and accepts only newer snapshots for its current project.
 */
export function useAssistantWindowSync({
  panelWindow,
  scopeKey,
  sessionId,
  turns,
  pending,
  busy,
  onApply,
}: AssistantWindowSyncOptions): void {
  const syncRef = useRef<AssistantSync | null>(null);
  const stampRef = useRef(0);
  const acceptedRef = useRef(0);
  const onApplyRef = useRef(onApply);
  onApplyRef.current = onApply;
  const scopeRef = useRef(scopeKey);
  scopeRef.current = scopeKey;
  const panelRef = useRef(panelWindow);
  panelRef.current = panelWindow;
  const snapshot = useMemo<AssistantWindowSnapshot | null>(() => {
    if (!scopeKey) return null;
    const stamp = nextWorkspaceStamp(stampRef.current);
    stampRef.current = stamp;
    return { scopeKey, sessionId, turns, pending, busy, stamp };
  }, [scopeKey, sessionId, turns, pending, busy]);
  const stateRef = useRef(snapshot);
  stateRef.current = snapshot;

  useEffect(() => {
    const sync = openAssistantSync((message) => {
      if (message.type === 'hello') {
        if (!panelRef.current && stateRef.current) {
          syncRef.current?.post({ type: 'state', state: stateRef.current, reply: true });
        }
        return;
      }
      if (!panelRef.current) return;
      if (!shouldAcceptWorkspaceStamp(acceptedRef.current, message.state.stamp)) return;
      if (message.state.scopeKey !== scopeRef.current) return;
      acceptedRef.current = Math.max(acceptedRef.current, message.state.stamp);
      onApplyRef.current(message.state);
    });
    syncRef.current = sync;
    return () => {
      sync.close();
      syncRef.current = null;
    };
  }, [panelWindow]);

  // Ask again once the project scope resolves so an early empty-scope hello
  // never leaves the pop-out waiting for the next main-window change.
  useEffect(() => {
    if (!panelWindow || !scopeKey) return;
    syncRef.current?.post({ type: 'hello' });
  }, [panelWindow, scopeKey]);

  // Timers are not cancelled by later snapshots, so a fast stream still syncs.
  useEffect(() => {
    if (panelWindow || !snapshot) return undefined;
    const timer = window.setTimeout(() => {
      syncRef.current?.post({ type: 'state', state: snapshot });
    }, 50);
    return undefined;
  }, [panelWindow, snapshot]);
}
