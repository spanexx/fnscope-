/**
 * Pure tool-mode rules shared by the settings dialog, the assistant header
 * badge and the session export. Kept DOM-free so the copy and the CLI status
 * are unit-testable without rendering.
 */
import type { ToolMode } from './types';

/** Selector order; MCP stays first because it is the default. */
export const TOOL_MODES: ToolMode[] = ['mcp', 'code', 'cli', 'both'];

/** Short labels used by the segmented control and the mode badge. */
export const TOOL_MODE_LABEL: Record<ToolMode, string> = {
  mcp: 'MCP',
  code: 'Code',
  cli: 'CLI',
  both: 'Both',
};

/** One-line explanation per mode, shown under the selector. */
export const TOOL_MODE_HELP: Record<ToolMode, string> = {
  mcp: "Uses fnscope's MCP tool bridge. Full UI and permission integration.",
  code: 'Code Mode gives the model one small code runner plus a tiny fnscope SDK instead of a large tool menu. Best for multi-step Blueprint and file workflows; legacy MCP/CLI remain available.',
  cli: 'Unplugs MCP completely (zero MCP tool schemas) and instructs the assistant to use the fnscope CLI. Starts a fresh engine session.',
  both: 'Keeps MCP enabled and also exposes the CLI (experimental; MCP schemas still sent).',
};

/** Server values are open strings; anything unknown reads as the MCP default. */
export function normalizeToolMode(value: unknown): ToolMode {
  return value === 'code' || value === 'cli' || value === 'both' ? value : 'mcp';
}

/** Badge text for the assistant header; empty when no mode is loaded yet. */
export function toolModeBadge(mode: ToolMode | undefined): string {
  return mode ? TOOL_MODE_LABEL[normalizeToolMode(mode)] : '';
}

/**
 * Session warning: a mode change respawns the engine, while fnscope's own
 * conversation archive is untouched. Null while the selection matches.
 */
export function toolModeSwitchWarning(
  selected: ToolMode,
  active: ToolMode
): string | null {
  if (selected === active) return null;
  return 'Changing tool mode starts a fresh engine session on the next turn. The fnscope conversation archive stays intact.';
}

/** Shape the CLI status line reads; a partial settings view is enough. */
export interface ToolModeStatusInput {
  toolMode: ToolMode;
  cliAvailable?: boolean;
  cliBinary?: string;
  cliReason?: string | null;
}

/**
 * Resolved-binary line for CLI/Both. MCP and Code Mode never need the CLI, so
 * they render nothing; a missing binary is an error the user must see before a turn.
 */
export function toolModeBinaryStatus(
  settings: ToolModeStatusInput
): { tone: 'ok' | 'err'; text: string } | null {
  const mode = normalizeToolMode(settings.toolMode);
  if (mode === 'mcp' || mode === 'code') return null;
  if (settings.cliAvailable === true) {
    const binary = settings.cliBinary?.trim();
    return { tone: 'ok', text: `fnscope CLI: ${binary || 'on PATH'}` };
  }
  const reason = settings.cliReason?.trim();
  return {
    tone: 'err',
    text: `fnscope CLI unavailable: ${reason || 'fnscope binary not found'}`,
  };
}

/** Env override note; the startup variable wins over the saved value. */
export function toolModeEnvOverrideNote(overridden: boolean | undefined): string | null {
  return overridden
    ? 'FNSCOPE_OPENCODE_TOOL_MODE is overriding the saved tool mode until the server restarts without it.'
    : null;
}
