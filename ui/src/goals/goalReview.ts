/**
 * Pure helpers for the GOAL.md inspector and pending revision review.
 * Kept DOM-free so tests can bundle them without React.
 */
import { goalMarkdownBody, type GoalRevision } from './goals';

/** Canonical approval-owned goal file path inside a project. */
export const GOAL_FILE_PATH = '.agents/goals/GOAL.md';

/** Normalizes a displayed workspace path for comparisons. */
export function normalizeGoalPath(path: string): string {
  return path.replace(/\\/g, '/').replace(/\/+/g, '/').replace(/^\.\//, '').replace(/^\/+/, '');
}

/** True when an open editor path is the canonical GOAL.md file. */
export function isGoalFilePath(path: string): boolean {
  return normalizeGoalPath(path).toLowerCase() === GOAL_FILE_PATH.toLowerCase();
}

/** Pending agent revisions, newest first, for the goal approval card. */
export function pendingGoalRevisions(revisions: readonly GoalRevision[]): GoalRevision[] {
  return revisions
    .filter((revision) => revision.status.trim().toLowerCase() === 'proposed')
    .sort((left, right) => right.revision - left.revision);
}

/** Rebuilds the Markdown body an approved goal revision would write to GOAL.md. */
export function goalRevisionMarkdown(
  revision: Pick<GoalRevision, 'title' | 'intent' | 'constraints'>
): string {
  const title = revision.title.trim();
  const body = goalMarkdownBody(revision.intent, title);
  const lines = [`# ${title}`];
  if (body) lines.push('', body);
  if (revision.constraints.length) {
    lines.push('', '## Constraints', ...revision.constraints.map((item) => `- ${item}`));
  }
  return `${lines.join('\n')}\n`;
}
