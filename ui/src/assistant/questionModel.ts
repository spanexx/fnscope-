/** Normalized OpenCode-shaped question model and pure dock helpers. */

export interface QuestionOption {
  label: string;
  description: string;
}

export interface QuestionPrompt {
  header: string;
  question: string;
  options: QuestionOption[];
  multiple: boolean;
  custom: boolean;
}

export interface OrchestratorQuestion {
  id: string;
  sessionId?: string;
  turnId: string;
  questions: QuestionPrompt[];
  status: string;
  answers: string[][];
}

function record(value: unknown): Record<string, unknown> | null {
  return typeof value === 'object' && value !== null && !Array.isArray(value)
    ? (value as Record<string, unknown>)
    : null;
}

function text(value: unknown): string {
  return typeof value === 'string' ? value : '';
}

function normalizePrompt(value: unknown): QuestionPrompt | null {
  const row = record(value);
  if (!row) return null;
  const question = text(row.question).trim();
  if (!question) return null;
  const header = text(row.header).trim() || 'Question';
  const options = Array.isArray(row.options)
    ? row.options.flatMap((option) => {
        const item = record(option);
        const label = text(item?.label).trim();
        if (!item || !label) return [];
        return [{ label, description: text(item.description).trim() }];
      })
    : [];
  const multiple = row.multiple === true;
  const custom = row.custom === false ? false : row.freeText === false ? false : true;
  return { header, question, options, multiple, custom };
}

function normalizeAnswersRow(value: unknown): string[][] {
  if (!Array.isArray(value)) return [];
  return value.map((entry) =>
    Array.isArray(entry)
      ? entry.flatMap((item) => {
          const label = text(item).trim();
          return label ? [label] : [];
        })
      : []
  );
}

/** Accepts both the OpenCode `questions` array payload and legacy single-question rows. */
export function normalizeQuestionRow(value: unknown): OrchestratorQuestion | null {
  const row = record(value);
  if (!row || typeof row.id !== 'string') return null;
  const payload = record(row.question);
  const rawQuestions = Array.isArray(row.questions) && row.questions.length
    ? row.questions
    : Array.isArray(payload?.questions) && payload.questions.length
      ? payload.questions
      : payload && typeof payload.question === 'string'
        ? [payload]
        : [];
  const questions = rawQuestions
    .map(normalizePrompt)
    .filter((item): item is QuestionPrompt => item !== null);
  if (!questions.length) return null;
  let answers = normalizeAnswersRow(row.answers);
  if (!answers.length && row.status === 'answered') {
    const legacy = text(row.answer).trim() || text(row.choice).trim();
    if (legacy) answers = [[legacy]];
  }
  return {
    id: row.id,
    sessionId: typeof row.sessionId === 'string' ? row.sessionId : undefined,
    turnId: text(row.turnId),
    questions,
    status: text(row.status) || 'pending',
    answers,
  };
}

/** Final answer array for one question given selected labels and custom text state. */
export function questionAnswer(
  selected: string[],
  custom: string,
  customOn: boolean,
  multiple: boolean
): string[] {
  const picked = selected.filter(Boolean);
  const typed = custom.trim();
  if (customOn && typed) {
    if (!multiple) return [typed];
    return picked.includes(typed) ? picked : [...picked, typed];
  }
  return multiple ? picked : picked.slice(0, 1);
}

/** Single-select replaces the pick; multi-select toggles the label. */
export function pickQuestionOption(
  selected: string[],
  label: string,
  multiple: boolean
): string[] {
  if (!multiple) return [label];
  return selected.includes(label)
    ? selected.filter((item) => item !== label)
    : [...selected, label];
}

/** Builds the ordered `answers` matrix posted to the server. */
export function answersForRequest(
  questions: QuestionPrompt[],
  selected: string[][],
  custom: string[],
  customOn: boolean[]
): string[][] {
  return questions.map((question, index) =>
    questionAnswer(
      selected[index] ?? [],
      custom[index] ?? '',
      customOn[index] === true && question.custom,
      question.multiple
    )
  );
}

export function clampQuestionTab(tab: number, total: number): number {
  if (total <= 0) return 0;
  return Math.max(0, Math.min(total - 1, tab));
}

export function movedQuestionTab(tab: number, total: number, step: number): number {
  return clampQuestionTab(tab + step, total);
}

export function questionProgressLabel(index: number, total: number): string {
  return `Question ${clampQuestionTab(index, total) + 1} of ${Math.max(1, total)}`;
}

export function questionAnswered(question: QuestionPrompt, answer: string[]): boolean {
  return answer.length > 0 && answer.some((item) => item.trim().length > 0);
}
