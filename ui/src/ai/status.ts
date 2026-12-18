/**
 * Pure presentation rules for the AI settings header and key field. Kept DOM-free
 * so the collapsed status pill and the masked placeholder stay unit-testable.
 */
import type { AiSettings } from '../lib/types';

/** Colour family the compact header pill may use. */
export type AiStatusTone = 'ok' | 'info' | 'warn';

/** One short label plus the tone of its status dot. */
export interface AiStatusPill {
  label: string;
  tone: AiStatusTone;
}

/** A loopback endpoint may be keyless; anything else needs a saved key. */
export function isLoopbackBaseUrl(value: string): boolean {
  try {
    const host = new URL(value).hostname.toLowerCase().replace(/^\[|\]$/g, '');
    return (
      host === 'localhost' ||
      host === '::1' ||
      host === '127.0.0.1' ||
      host.startsWith('127.') ||
      host.endsWith('.localhost')
    );
  } catch {
    return false;
  }
}

/**
 * Collapses the old three badges into one pill: a saved key wins, then a keyless
 * loopback, then a browser-only draft, and finally the unconfigured state.
 */
export function aiStatusPill(
  settings: Pick<
    AiSettings,
    | 'configured'
    | 'apiKeySet'
    | 'apiKeyHint'
    | 'baseUrl'
    | 'source'
    | 'agentRuntime'
    | 'agentRuntimePreference'
    | 'opencodeAvailable'
  > | null
): AiStatusPill | null {
  if (!settings) return null;
  if (settings.agentRuntime === 'opencode') {
    return { label: 'OpenCode', tone: 'ok' };
  }
  if (settings.configured) {
    if (settings.apiKeySet && settings.apiKeyHint) {
      return { label: `Ready \u00b7 ${settings.apiKeyHint}`, tone: 'ok' };
    }
    if (isLoopbackBaseUrl(settings.baseUrl)) return { label: 'Ready \u00b7 local', tone: 'ok' };
    return { label: 'Ready', tone: 'ok' };
  }
  if (
    settings.agentRuntimePreference === 'opencode' &&
    settings.opencodeAvailable === false
  ) {
    return { label: 'OpenCode missing', tone: 'warn' };
  }
  if (settings.source === 'saved') return { label: 'Browser only', tone: 'info' };
  return { label: 'Needs setup', tone: 'warn' };
}

/**
 * The key input stays empty, so its placeholder is the only proof a key is
 * stored. The hint arrives as `…1234`; only the visible tail is repeated.
 */
export function maskedKeyPlaceholder(
  settings: Pick<AiSettings, 'apiKeySet' | 'apiKeyHint'> | null
): string {
  if (!settings?.apiKeySet) return 'sk-\u2026 (not needed for a local endpoint)';
  const tail = (settings.apiKeyHint ?? '').replace(/^[^0-9A-Za-z]+/, '').trim();
  return tail ? `\u2022\u2022\u2022\u2022\u2022\u2022${tail}` : '\u2022\u2022\u2022\u2022\u2022\u2022';
}
