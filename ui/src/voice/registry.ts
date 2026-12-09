import { SpeechSparkPlugin } from './speechspark';
import type { VoicePlugin, VoiceProvider, VoiceStatus } from './types';

/** Probes the local proxy; any failure reads as "no provider", never an error. */
export async function probeVoiceStatus(signal?: AbortSignal): Promise<VoiceStatus | null> {
  try {
    const response = await fetch('/api/voice/status', {
      headers: { Accept: 'application/json' },
      signal,
    });
    if (!response.ok) return null;
    const status = (await response.json()) as Partial<VoiceStatus>;
    return {
      available: status.available === true,
      provider: typeof status.provider === 'string' ? status.provider : 'speechspark',
      tts: status.tts === true,
      stt: status.stt === true,
    };
  } catch {
    return null;
  }
}

/**
 * Speech Spark is the only in-app provider. The roadmap asks the mic to hide
 * when it is absent; external OS dictation and text chat remain available.
 */
export function chooseVoiceProvider(status: VoiceStatus | null): VoiceProvider | null {
  if (status?.available && status.tts && status.stt) return 'speechspark';
  return null;
}

/** Builds the resolved plugin, or null so the caller hides every voice control. */
export function createVoicePlugin(status: VoiceStatus | null): VoicePlugin | null {
  return chooseVoiceProvider(status) === 'speechspark' ? new SpeechSparkPlugin() : null;
}
