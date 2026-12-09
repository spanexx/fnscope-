import {
  isDestructiveEnvelope,
  previewAction,
  serializeContextHeader,
  summarizeAction,
  validateEnvelope,
  type ActionEnvelope,
  type ActionOutcome,
  type ActiveContextHeader,
} from '../actions';
import type { AssistantAction } from '../lib/types';

/** Lifecycle of one inline action chip. */
export type ActionChipStatus =
  | 'queued'
  | 'running'
  | 'done'
  | 'failed'
  | 'confirmation-required'
  | 'cancelled';

/** One rendered instruction from the assistant's answer. */
export interface ActionChip {
  id: string;
  envelope: ActionEnvelope;
  status: ActionChipStatus;
  message: string;
  preview?: string;
  error?: string;
}

/**
 * Re-validates every server-supplied action with the UI catalog.
 * A malformed entry is dropped; it never reaches the dispatcher.
 */
export function hydrateActionChips(raw: AssistantAction[] | undefined): ActionChip[] {
  const chips: ActionChip[] = [];
  for (const [index, item] of (raw ?? []).entries()) {
    const parsed = validateEnvelope(item);
    if (!parsed.ok) continue;
    const envelope = parsed.envelope;
    chips.push({
      id: `action-${index}`,
      envelope,
      status: 'queued',
      message: summarizeAction(envelope),
      ...(isDestructiveEnvelope(envelope) ? { preview: previewAction(envelope) } : {}),
    });
  }
  return chips;
}

/** Marks the chip whose handler is about to run. */
export function markChipRunning(chip: ActionChip): ActionChip {
  return { ...chip, status: 'running' };
}

/** Folds one dispatcher outcome back into the chip. */
export function applyChipOutcome(chip: ActionChip, outcome: ActionOutcome): ActionChip {
  if (outcome.status === 'done') {
    return { ...chip, status: 'done', message: outcome.message };
  }
  if (outcome.status === 'confirmation-required') {
    return {
      ...chip,
      status: 'confirmation-required',
      message: outcome.message,
      preview: outcome.preview ?? chip.preview,
    };
  }
  return {
    ...chip,
    status: 'failed',
    message: outcome.message,
    error: outcome.error ?? outcome.message,
  };
}

/** Cancels this chip and every instruction that has not started. */
export function cancelChip(chip: ActionChip): ActionChip {
  return { ...chip, status: 'cancelled', message: 'Cancelled' };
}

/** Appends the compact surface header so an operator turn is grounded. */
export function contextNote(header: ActiveContextHeader | null): string {
  if (!header) return '';
  return `Active context: ${serializeContextHeader(header)}`;
}

/** Clips a spoken summary so a voice reply stays short. */
export function spokenSummary(text: string, limit = 240): string {
  const clean = text
    .replace(/```[\s\S]*?```/g, ' ')
    .replace(/[#*_`>]/g, '')
    .replace(/\s+/g, ' ')
    .trim();
  return clean.length > limit ? `${clean.slice(0, limit - 1)}\u2026` : clean;
}
