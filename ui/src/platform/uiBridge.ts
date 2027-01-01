import { ackUiCommand } from '../api';
import { isDesktopShell } from './desktop';
import type { ScopeDescriptor } from '../types/index';

/** Tauri event emitted by `TauriIpcBridge` for one frontend tool call. */
export const UI_COMMAND_EVENT = 'fnscope-ui-command';
/** Tauri event emitted by the webview with one acknowledgement. */
export const UI_ACK_EVENT = 'fnscope-ui-ack';

/** One frontend command delivered over a UI bridge transport. */
export interface UiCommandEvent {
  commandId: string;
  action: string;
  params: Record<string, unknown>;
}

/** One acknowledgement sent back to the waiting tool. */
export interface UiAckPayload {
  ok: boolean;
  snapshot?: unknown;
  image?: { mime: string; data: string };
  data?: unknown;
  error?: string;
}

interface TauriInternals {
  invoke(command: string, args?: unknown): Promise<unknown>;
  transformCallback?: (callback: (message: unknown) => void, once?: boolean) => number;
}

export interface UiBridgeClientOptions {
  /** Override desktop detection for tests and embeddings. */
  desktop?: boolean;
  /** Override the Tauri internals object for tests and embeddings. */
  internals?: TauriInternals | null;
  /** Override the browser HTTP ack transport for tests. */
  acknowledgeHttp?: (
    scope: ScopeDescriptor,
    commandId: string,
    payload: UiAckPayload
  ) => Promise<void>;
}

function tauriInternals(): TauriInternals | null {
  if (typeof window === 'undefined' || !('__TAURI_INTERNALS__' in window)) return null;
  return (window as unknown as { __TAURI_INTERNALS__: TauriInternals }).__TAURI_INTERNALS__;
}

function recordOf(value: unknown): Record<string, unknown> | null {
  return typeof value === 'object' && value !== null && !Array.isArray(value)
    ? (value as Record<string, unknown>)
    : null;
}

function eventPayload(message: unknown): unknown {
  const record = recordOf(message);
  return record && 'payload' in record ? record.payload : message;
}

/** Normalizes one bridge event payload; malformed events are ignored. */
export function normalizeUiCommand(value: unknown): UiCommandEvent | null {
  const record = recordOf(value);
  if (!record) return null;
  const commandId = typeof record.commandId === 'string' ? record.commandId.trim() : '';
  const action = typeof record.action === 'string' ? record.action.trim() : '';
  if (!commandId || !action) return null;
  const params = recordOf(record.params) ?? {};
  return { commandId, action, params };
}

/**
 * Transport-agnostic frontend half of the UI bridge.
 *
 * Browser tabs receive live `UiCommand` frames over SSE and acknowledge through
 * `POST /assistant/ui-ack/{commandId}`. The Tauri desktop app subscribes to the
 * native `fnscope-ui-command` event and emits `fnscope-ui-ack` over Tauri IPC,
 * so both runtimes share the same command handler and acknowledgement payload.
 */
export class UiBridgeClient {
  private readonly desktop: boolean;
  private readonly internals: TauriInternals | null;
  private readonly httpAck: NonNullable<UiBridgeClientOptions['acknowledgeHttp']>;

  constructor(options: UiBridgeClientOptions = {}) {
    const forceSse =
      typeof window !== 'undefined' &&
      new URLSearchParams(window.location.search).get('bridge') === 'sse';
    this.desktop = options.desktop ?? (!forceSse && isDesktopShell());
    this.internals =
      options.internals !== undefined ? options.internals : tauriInternals();
    this.httpAck = options.acknowledgeHttp ?? ackUiCommand;
  }

  /** True when this client is using native Tauri IPC events. */
  usesDesktopIpc(): boolean {
    return this.desktop;
  }

  /**
   * Subscribes to native Tauri `UiCommand` events. The browser transport is
   * driven by the SSE listener in AssistantProvider, so this is a no-op there.
   */
  subscribe(handler: (command: UiCommandEvent) => void): () => void {
    const internals = this.internals;
    if (!this.desktop || !internals?.transformCallback) return () => {};
    const handlerId = internals.transformCallback((message: unknown) => {
      const command = normalizeUiCommand(eventPayload(message));
      if (command) handler(command);
    });
    let disposed = false;
    let eventId: unknown = null;
    void internals
      .invoke('plugin:event|listen', {
        event: UI_COMMAND_EVENT,
        target: { kind: 'Any' },
        handler: handlerId,
      })
      .then((id) => {
        eventId = id;
        if (disposed) {
          void internals
            .invoke('plugin:event|unlisten', { event: UI_COMMAND_EVENT, eventId: id })
            .catch(() => {});
        }
      })
      .catch(() => {});
    return () => {
      disposed = true;
      if (eventId !== null) {
        void internals
          .invoke('plugin:event|unlisten', { event: UI_COMMAND_EVENT, eventId })
          .catch(() => {});
      }
    };
  }

  /** Acknowledges one command; a failed ack lets the server time out cleanly. */
  async acknowledge(
    scope: ScopeDescriptor | null,
    commandId: string,
    payload: UiAckPayload
  ): Promise<void> {
    if (this.desktop) {
      if (!this.internals) throw new Error('the desktop bridge is unavailable');
      await this.internals.invoke('plugin:event|emit', {
        event: UI_ACK_EVENT,
        payload: { commandId, ...payload },
      });
      return;
    }
    if (!scope) return;
    await this.httpAck(scope, commandId, payload);
  }
}
