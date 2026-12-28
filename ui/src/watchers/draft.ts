/**
 * Pure watcher editor state: draft shape, payload normalization, dirty tracking
 * and numeric coercion. Kept DOM-free so the settings footer can be unit-tested.
 */
import { READ_ONLY_WATCHER_TOOLS, sanitizeWatcherTools } from './tools';
import type { AgentEnginesResponse } from '../types/index';
import type {
  WatcherMode,
  WatcherProfileUpdate,
  WatcherProfileView,
} from './types';

/** One editable watcher profile; counts stay text so half-typed values survive. */
export interface WatcherDraft {
  name: string;
  instructions: string;
  mode: WatcherMode;
  countdownSeconds: string;
  presenceAware: boolean;
  maxConsecutiveTurns: string;
  allowedTools: string[];
  engineId: string;
  model: string;
  thinking: string;
}

/** New profiles start with every read-only tool and no mutating one. */
export function emptyWatcherDraft(): WatcherDraft {
  return {
    name: '',
    instructions: '',
    mode: 'nudge',
    countdownSeconds: '20',
    presenceAware: false,
    maxConsecutiveTurns: '1',
    allowedTools: [...READ_ONLY_WATCHER_TOOLS],
    engineId: 'builtin',
    model: '',
    thinking: '',
  };
}

/** Draft initialized from one saved watcher profile. */
export function watcherDraftFromProfile(profile: WatcherProfileView): WatcherDraft {
  return {
    name: profile.name,
    instructions: profile.instructions,
    mode: profile.mode,
    countdownSeconds: String(profile.countdownSeconds),
    presenceAware: profile.presenceAware,
    maxConsecutiveTurns: String(profile.maxConsecutiveTurns),
    allowedTools: sanitizeWatcherTools(profile.allowedTools),
    engineId: (profile.engineId ?? '').trim(),
    model: (profile.model ?? '').trim(),
    thinking: (profile.thinking ?? '').trim(),
  };
}

/** Clamps a free-typed whole number; blank or junk falls back. */
export function wholeNumber(text: string, fallback: number, min: number): number {
  const parsed = Number.parseInt(text, 10);
  if (!Number.isFinite(parsed)) return fallback;
  return Math.max(min, parsed);
}

/** Exact create/update body sent for a watcher draft. */
export function watcherDraftPayload(
  draft: WatcherDraft
): WatcherProfileUpdate & { name: string } {
  const model = draft.model.trim();
  const thinking = draft.thinking.trim();
  return {
    name: draft.name.trim(),
    instructions: draft.instructions.trim(),
    mode: draft.mode,
    countdownSeconds: wholeNumber(draft.countdownSeconds, 20, 0),
    presenceAware: draft.presenceAware,
    maxConsecutiveTurns: wholeNumber(draft.maxConsecutiveTurns, 1, 1),
    allowedTools: sanitizeWatcherTools(draft.allowedTools),
    engineId: draft.engineId.trim(),
    // Empty strings clear a saved override back to the assistant model; the
    // create route normalizes them to absent.
    model,
    thinking,
  };
}

/** Normalized payload key so tool order and stray whitespace never read as dirty. */
function draftKey(draft: WatcherDraft): string {
  const payload = watcherDraftPayload(draft);
  return JSON.stringify({
    ...payload,
    allowedTools: [...(payload.allowedTools ?? [])].sort(),
  });
}

/** One selectable supervisor engine, including built-in and inherited runtimes. */
export interface WatcherEngineChoice {
  id: string;
  label: string;
  note: string;
  disabled: boolean;
}

/**
 * Engine options for the profile editor. Every available runtime is selectable
 * now that watcher turns enforce read-only on each backend and fail closed.
 */
export function watcherEngineChoices(
  engines: AgentEnginesResponse | null,
  draftEngineId: string
): WatcherEngineChoice[] {
  const activeEngine = engines?.engines.find((engine) => engine.active);
  const selected = draftEngineId.trim();
  const choices: WatcherEngineChoice[] = [
    {
      id: 'builtin',
      label: 'Built-in',
      note: "fnscope's local agent loop",
      disabled: false,
    },
    {
      id: '',
      label: activeEngine ? `Active engine (${activeEngine.name})` : 'Active engine',
      note: 'Follows the active assistant runtime',
      disabled: false,
    },
  ];
  for (const engine of engines?.engines ?? []) {
    if (engine.id === 'builtin') continue;
    choices.push({
      id: engine.id,
      label: engine.name,
      note: engine.available
        ? 'Read-only watcher turns on this engine'
        : engine.reason?.trim() || 'Unavailable on this machine',
      disabled: !engine.available,
    });
  }
  if (selected && !choices.some((choice) => choice.id === selected)) {
    const extra = engines?.engines.find((engine) => engine.id === selected);
    choices.push({
      id: selected,
      label: extra?.name ?? selected,
      note: extra?.available
        ? 'Read-only watcher turns on this engine'
        : extra?.reason?.trim() || 'Not available on this machine',
      disabled: !extra?.available,
    });
  }
  return choices;
}

/** True when the editor differs from its saved baseline (or blank new draft). */
export function watcherDraftDirty(draft: WatcherDraft, baseline: WatcherDraft): boolean {
  return draftKey(draft) !== draftKey(baseline);
}
