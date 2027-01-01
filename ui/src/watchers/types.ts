/**
 * Watcher API shapes shared by the watcher workspace, settings editor and
 * assistant stickers. Re-exported from `lib/types.ts` for older callers.
 */
import type {
  AgentSessionView,
  AssistantArchiveMessage,
  AssistantSessionView,
} from '../types/index';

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
  builtin?: boolean;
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

/** One durable auto-continue claim owned by a watcher intent. */
export interface WatcherClaim {
  claimId: string;
  intentKey: string;
  kind: string;
  targetId: string;
  planId: string;
  action: string;
  status: string;
  generation: number;
  sourceWatcherId: string;
  outcome?: string | null;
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
  claim?: WatcherClaim;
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
