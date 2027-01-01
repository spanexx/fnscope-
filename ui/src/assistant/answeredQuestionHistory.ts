/**
 * Pure projection for the subtle answered-question history shown in the
 * transcript. Kept DOM-free so replay, answers and dismissals are testable
 * without React.
 */
import type { OrchestratorQuestion, QuestionPrompt } from './questionModel';

/** One answered question prompt with its selected labels or free text. */
export interface AnsweredQuestionItem {
  header: string;
  question: string;
  answers: string[];
}

/** One durable question request ready to render as a quiet timeline output. */
export interface AnsweredQuestionEntry {
  id: string;
  turnId: string;
  status: 'answered' | 'rejected';
  /** Short status label: `Answered` or `Dismissed`. */
  outcome: string;
  /** Short label for the request, preferring the first question header. */
  label: string;
  /** Every prompt in the request in tab order, with its recorded answers. */
  items: AnsweredQuestionItem[];
}

function clean(value: unknown): string {
  return typeof value === 'string' ? value.trim() : '';
}

function cleanAnswers(value: readonly (readonly string[])[] | undefined, index: number): string[] {
  const row = value?.[index];
  if (!Array.isArray(row)) return [];
  return row.map((item) => clean(item)).filter(Boolean);
}

function shortLabel(prompt: { header?: unknown; question?: unknown } | undefined): string {
  const header = clean(prompt?.header);
  if (header) return header;
  const question = clean(prompt?.question);
  if (!question) return 'Question';
  return question.length > 48 ? `${question.slice(0, 47).trimEnd()}\u2026` : question;
}

function asRecord(value: unknown): Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value)
    ? (value as Record<string, unknown>)
    : {};
}

/** Projects a durable `QuestionAnswered` event payload onto one quiet summary. */
export function answeredQuestionEntryFromEvent(
  payload: Record<string, unknown>
): AnsweredQuestionEntry | null {
  const id = clean(payload.questionId);
  const statusRaw = clean(payload.status);
  const status = statusRaw === 'rejected' ? 'rejected' : statusRaw === 'answered' ? 'answered' : null;
  if (!id || !status) return null;
  const rawQuestions = Array.isArray(payload.questions) ? payload.questions : [];
  if (!rawQuestions.length) return null;
  const rawAnswers = Array.isArray(payload.answers) ? payload.answers : [];
  const items: AnsweredQuestionItem[] = rawQuestions.map((raw, index) => {
    const prompt = asRecord(raw);
    const answerRow = Array.isArray(rawAnswers[index]) ? rawAnswers[index] : [];
    return {
      header: shortLabel(prompt),
      question: clean(prompt.question),
      answers: answerRow.map((value) => clean(value)).filter(Boolean),
    };
  });
  return {
    id,
    turnId: clean(payload.turnId),
    status,
    outcome: status === 'answered' ? 'Answered' : 'Dismissed',
    label: items[0]?.header ?? 'Question',
    items,
  };
}

/** Projects durable question rows into non-pending, ordered timeline entries. */
export function answeredQuestionEntries(
  rows: readonly OrchestratorQuestion[]
): AnsweredQuestionEntry[] {
  const entries: AnsweredQuestionEntry[] = [];
  for (const row of rows) {
    if (!row || row.status === 'pending') continue;
    const status = row.status === 'rejected' ? 'rejected' : row.status === 'answered' ? 'answered' : null;
    if (!status || !Array.isArray(row.questions) || row.questions.length === 0) continue;
    const items = row.questions.map((prompt, index) => ({
      header: shortLabel(prompt),
      question: clean(prompt.question),
      answers: cleanAnswers(row.answers, index),
    }));
    entries.push({
      id: row.id,
      turnId: clean(row.turnId),
      status,
      outcome: status === 'answered' ? 'Answered' : 'Dismissed',
      label: items[0]?.header ?? 'Question',
      items,
    });
  }
  return entries;
}

/** Formats one answer list for the compact output; empty answers stay explicit. */
export function answeredQuestionAnswerText(answers: readonly string[]): string {
  const picked = answers.map((item) => clean(item)).filter(Boolean);
  return picked.length ? picked.join(', ') : 'No answer recorded';
}

/** Custom event that asks the transcript history to refetch after a dock settle. */
export const ANSWERED_QUESTIONS_EVENT = 'fnscope:questions-updated';
