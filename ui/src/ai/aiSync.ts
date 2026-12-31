/**
 * Cross-window AI settings sync.
 *
 * The main window and a detached assistant window each mount their own
 * AssistantProvider. A BroadcastChannel notice tells sibling windows to
 * re-read /api/ai/settings, health and catalog after any save or quick switch.
 */

/** One channel name shared by every fnscope window. */
export const AI_SYNC_CHANNEL = 'fnscope-ai-sync';

/** Messages understood on the AI settings sync channel. */
export interface AiSyncMessage {
  type: 'settings-changed';
  stamp: number;
  /** Identifies the sender so it can ignore its own echo. */
  sender?: string;
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value);
}

/** Accepts only a complete settings-changed notice; anything else is ignored. */
export function normalizeAiSyncMessage(value: unknown): AiSyncMessage | null {
  if (!isRecord(value) || value.type !== 'settings-changed') return null;
  const stamp =
    typeof value.stamp === 'number' && Number.isFinite(value.stamp) && value.stamp >= 0
      ? Math.floor(value.stamp)
      : null;
  if (stamp === null) return null;
  const sender =
    typeof value.sender === 'string' && value.sender.trim() ? value.sender.trim() : undefined;
  return sender
    ? { type: 'settings-changed', stamp, sender }
    : { type: 'settings-changed', stamp };
}

/** A live channel handle; `post` is a no-op where BroadcastChannel is unavailable. */
export interface AiSync {
  post: (message: AiSyncMessage) => void;
  close: () => void;
}

/** Opens the AI sync channel and delivers validated messages. */
export function openAiSync(onMessage: (message: AiSyncMessage) => void): AiSync {
  if (typeof BroadcastChannel === 'undefined') return { post: () => {}, close: () => {} };
  const channel = new BroadcastChannel(AI_SYNC_CHANNEL);
  channel.onmessage = (event: MessageEvent) => {
    const message = normalizeAiSyncMessage(event.data);
    if (message) onMessage(message);
  };
  return {
    post: (message) => {
      try {
        channel.postMessage(message);
      } catch {
        // A closed channel must not break a settings interaction.
      }
    },
    close: () => {
      channel.onmessage = null;
      channel.close();
    },
  };
}

/** Stable per-window sender id; callers ignore echoes carrying their own id. */
export function createAiSyncSender(): string {
  return `ai-${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 10)}`;
}

/** Tells every other window that persisted settings changed. */
export function broadcastAiSettingsChanged(sender?: string): void {
  if (typeof BroadcastChannel === 'undefined') return;
  let channel: BroadcastChannel | null = null;
  try {
    channel = new BroadcastChannel(AI_SYNC_CHANNEL);
    channel.postMessage({
      type: 'settings-changed',
      stamp: Date.now(),
      ...(sender ? { sender } : {}),
    } satisfies AiSyncMessage);
  } catch {
    // A closed or unavailable channel must not break the panel interaction.
  }
  if (channel) {
    const closing = channel;
    setTimeout(() => {
      try {
        closing.close();
      } catch {
        // Already closed.
      }
    }, 0);
  }
}

/** Subscribes a provider to settings broadcasts and returns its unsubscribe. */
export function subscribeAiSettingsChanged(onChanged: (message: AiSyncMessage) => void): () => void {
  return openAiSync(onChanged).close;
}
