import { isRecord, requestJsonDetailed } from '../api/http';
import type { ScopeDescriptor } from '../api';
import {
  normalizeQuestionRow,
  type OrchestratorQuestion,
  type QuestionOption,
  type QuestionPrompt,
} from './questionModel';

export type { OrchestratorQuestion, QuestionOption, QuestionPrompt };

export interface OrchestratorWait {
  waitId: string;
  kind: string;
  status: string;
  dueAt?: string | null;
  predicate?: unknown;
}

export interface SuspendedTurn {
  id: string;
  ownerKind: string;
  ownerKey: string;
  checkpointSummary?: string | null;
  resumeMode?: string;
}

function scopeApi(scope: ScopeDescriptor, suffix: string): string {
  return `/api/scopes/${encodeURIComponent(scope.id)}${suffix}`;
}

/** Lists durable structured questions for the main session. */
export async function fetchOrchestratorQuestions(
  scope: ScopeDescriptor,
  signal?: AbortSignal
): Promise<OrchestratorQuestion[]> {
  if (scope.compatibility) return [];
  const raw = await requestJsonDetailed(scopeApi(scope, '/assistant/questions'), { signal });
  if (!isRecord(raw) || !Array.isArray(raw.questions)) return [];
  return raw.questions
    .map(normalizeQuestionRow)
    .filter((row): row is OrchestratorQuestion => row !== null);
}

/** Answers a pending question request (ordered string arrays, OpenCode parity). */
export async function answerOrchestratorQuestion(
  scope: ScopeDescriptor,
  questionId: string,
  answers: string[][]
): Promise<void> {
  await requestJsonDetailed(
    scopeApi(scope, `/assistant/questions/${encodeURIComponent(questionId)}/answer`),
    {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ answers }),
    }
  );
}

/** Dismisses a pending question request without answering it. */
export async function rejectOrchestratorQuestion(
  scope: ScopeDescriptor,
  questionId: string
): Promise<void> {
  await requestJsonDetailed(
    scopeApi(scope, `/assistant/questions/${encodeURIComponent(questionId)}/reject`),
    { method: 'POST' }
  );
}

/** Lists active persistent waits for the main session. */
export async function fetchOrchestratorWaits(
  scope: ScopeDescriptor,
  signal?: AbortSignal
): Promise<OrchestratorWait[]> {
  if (scope.compatibility) return [];
  const raw = await requestJsonDetailed(scopeApi(scope, '/assistant/waits'), { signal });
  if (!isRecord(raw) || !Array.isArray(raw.waits)) return [];
  return raw.waits.flatMap((row) => {
    if (!isRecord(row) || typeof row.waitId !== 'string') return [];
    return [
      {
        waitId: row.waitId,
        kind: typeof row.kind === 'string' ? row.kind : 'wait',
        status: typeof row.status === 'string' ? row.status : 'waiting',
        dueAt: typeof row.dueAt === 'string' ? row.dueAt : null,
        predicate: row.predicate,
      },
    ];
  });
}

/** Cancels one active wait. */
export async function cancelOrchestratorWait(
  scope: ScopeDescriptor,
  waitId: string
): Promise<void> {
  await requestJsonDetailed(
    scopeApi(scope, `/assistant/waits/${encodeURIComponent(waitId)}/cancel`),
    { method: 'POST' }
  );
}

/** Lists parked turns that were interrupted by a restart. */
export async function fetchSuspendedTurns(
  scope: ScopeDescriptor,
  signal?: AbortSignal
): Promise<SuspendedTurn[]> {
  if (scope.compatibility) return [];
  const raw = await requestJsonDetailed(scopeApi(scope, '/turns/suspended'), { signal });
  if (!isRecord(raw) || !Array.isArray(raw.turns)) return [];
  return raw.turns.flatMap((row) => {
    if (!isRecord(row) || typeof row.id !== 'string') return [];
    return [
      {
        id: row.id,
        ownerKind: typeof row.ownerKind === 'string' ? row.ownerKind : 'system',
        ownerKey: typeof row.ownerKey === 'string' ? row.ownerKey : '',
        checkpointSummary:
          typeof row.checkpointSummary === 'string' ? row.checkpointSummary : null,
        resumeMode: typeof row.resumeMode === 'string' ? row.resumeMode : undefined,
      },
    ];
  });
}

/** Discards one suspended turn without re-running it. */
export async function discardSuspendedTurn(scope: ScopeDescriptor, turnId: string): Promise<void> {
  await requestJsonDetailed(scopeApi(scope, `/turns/${encodeURIComponent(turnId)}/discard`), {
    method: 'POST',
  });
}

/** Continues one suspended turn from a checkpoint prompt. */
export async function resumeSuspendedTurn(scope: ScopeDescriptor, turnId: string): Promise<void> {
  await requestJsonDetailed(scopeApi(scope, `/turns/${encodeURIComponent(turnId)}/resume`), {
    method: 'POST',
  });
}

/** Signals the step-limit watcher to resume the same paused turn/transcript. */
export async function continueStepLimit(
  scopeId: string,
  executionScopeId?: string
): Promise<void> {
  if (!scopeId.trim()) throw new Error('Select a project before continuing.');
  await requestJsonDetailed(
    `/api/scopes/${encodeURIComponent(scopeId)}/assistant/step-limit/continue`,
    {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(executionScopeId ? { scopeId: executionScopeId } : {}),
    }
  );
}
