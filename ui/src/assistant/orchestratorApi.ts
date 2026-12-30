import { isRecord, requestJsonDetailed } from '../api/http';
import type { ScopeDescriptor } from '../api';

export interface OrchestratorQuestion {
  id: string;
  turnId: string;
  question: {
    header?: string;
    question: string;
    options?: Array<{ label: string; description?: string }>;
    multiple?: boolean;
  };
  status: string;
}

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
  return raw.questions.flatMap((row) => {
    if (!isRecord(row) || typeof row.id !== 'string' || typeof row.question !== 'object') return [];
    const question = row.question as Record<string, unknown>;
    if (typeof question.question !== 'string') return [];
    return [
      {
        id: row.id,
        turnId: typeof row.turnId === 'string' ? row.turnId : '',
        status: typeof row.status === 'string' ? row.status : 'pending',
        question: {
          header: typeof question.header === 'string' ? question.header : undefined,
          question: question.question,
          multiple: question.multiple === true,
          options: Array.isArray(question.options)
            ? question.options.flatMap((option) => {
                if (!isRecord(option) || typeof option.label !== 'string') return [];
                return [
                  {
                    label: option.label,
                    description:
                      typeof option.description === 'string' ? option.description : undefined,
                  },
                ];
              })
            : [],
        },
      },
    ];
  });
}

/** Answers one pending question and resumes the session with that answer. */
export async function answerOrchestratorQuestion(
  scope: ScopeDescriptor,
  questionId: string,
  answer: string,
  choice?: string
): Promise<void> {
  await requestJsonDetailed(
    scopeApi(scope, `/assistant/questions/${encodeURIComponent(questionId)}/answer`),
    {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ answer, choice }),
    }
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
