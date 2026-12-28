/**
 * Pure formatting for the reply metadata row (model, duration, tokens).
 * Kept DOM-free so the display rules are unit-testable.
 */
import type { AssistantUsage } from '../types/index';

/** Everything the hover row can show for one assistant reply. */
export interface ReplyMeta {
  model?: string;
  durationMs?: number;
  usage?: AssistantUsage;
}

/**
 * Human duration: `850ms`, `32s`, `1m 05s`, `1h 02m`. Empty for absent values
 * so a caller can omit the part instead of printing `0s`.
 */
export function formatReplyDuration(ms: number | undefined): string {
  if (typeof ms !== 'number' || !Number.isFinite(ms) || ms < 0) return '';
  if (ms < 1000) return `${Math.round(ms)}ms`;
  const seconds = Math.round(ms / 1000);
  if (seconds < 60) return `${seconds}s`;
  const minutes = Math.floor(seconds / 60);
  if (minutes < 60) return `${minutes}m ${String(seconds % 60).padStart(2, '0')}s`;
  const hours = Math.floor(minutes / 60);
  return `${hours}h ${String(minutes % 60).padStart(2, '0')}m`;
}

/** Compact token count: `980`, `24.9k`, `1.2M`. Empty for absent or zero. */
export function formatReplyTokens(tokens: number | undefined): string {
  if (typeof tokens !== 'number' || !Number.isFinite(tokens) || tokens <= 0) return '';
  if (tokens < 1000) return String(Math.round(tokens));
  if (tokens < 1_000_000) {
    const thousands = tokens / 1000;
    const text = thousands >= 100 ? String(Math.round(thousands)) : thousands.toFixed(1);
    return `${text.replace(/\.0$/, '')}k`;
  }
  return `${(tokens / 1_000_000).toFixed(1).replace(/\.0$/, '')}M`;
}

/**
 * Token headline parts. The server stores disjoint buckets: input is already
 * uncached and output already excludes reasoning, so nothing is folded here.
 * Reasoning stays in the hover title.
 */
function tokenHeadline(usage: AssistantUsage | undefined): string[] {
  if (!usage) return [];
  const input = formatReplyTokens(usage.inputTokens);
  const cached = formatReplyTokens(usage.cachedTokens);
  const output = formatReplyTokens(usage.outputTokens);
  if (cached) {
    const parts: string[] = [];
    if (input) parts.push(`${input} in`);
    parts.push(`${cached} cached`);
    if (output) parts.push(`${output} out`);
    return parts;
  }
  if (input || output) {
    const parts: string[] = [];
    if (input) parts.push(`${input} in`);
    if (output) parts.push(`${output} out`);
    return parts;
  }
  const total = formatReplyTokens(usage.totalTokens);
  return total ? [`${total} tokens`] : [];
}

/** Row parts in display order, omitting anything the engine did not report. */
export function replyMetaItems(meta: ReplyMeta): string[] {
  const items: string[] = [];
  const model = meta.model?.trim();
  if (model) items.push(model);
  const duration = formatReplyDuration(meta.durationMs);
  if (duration) items.push(duration);
  items.push(...tokenHeadline(meta.usage));
  return items;
}

/** Full hover text with the provider breakdown; empty when there is nothing. */
export function replyMetaTitle(meta: ReplyMeta): string {
  const items = replyMetaItems(meta);
  if (!items.length) return '';
  const lines = [items.join(' \u00b7 ')];
  const usage = meta.usage;
  if (usage) {
    const detail: string[] = [];
    const count = (value: number) => value.toLocaleString('en-US');
    if (usage.inputTokens) detail.push(`input (uncached) ${count(usage.inputTokens)}`);
    if (usage.cachedTokens) detail.push(`cached ${count(usage.cachedTokens)}`);
    if (usage.outputTokens) detail.push(`output ${count(usage.outputTokens)}`);
    if (usage.reasoningTokens) detail.push(`reasoning ${count(usage.reasoningTokens)}`);
    if (usage.totalTokens) detail.push(`total processed ${count(usage.totalTokens)}`);
    if (detail.length) lines.push(detail.join(' \u00b7 '));
  }
  return lines.join('\n');
}
