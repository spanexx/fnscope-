/** Capability probe returned by the fnscope voice proxy. */
export interface VoiceStatus {
  available: boolean;
  provider: string;
  tts: boolean;
  stt: boolean;
}

/** Optional voice provider; every method must fail softly. */
export interface VoicePlugin {
  /** Stable id shown in a tooltip. */
  id: 'speechspark' | 'browser';
  /** Confirms this plugin can still reach its provider. */
  isAvailable(): Promise<boolean>;
  /** Starts dictation; results arrive through the callbacks. */
  startListening(onText: (text: string) => void, onError: (error: string) => void): Promise<void>;
  /** Stops dictation and finalizes the current window. */
  stopListening(): void;
  /** Speaks one short summary. */
  speak(text: string): Promise<void>;
}

/** The only in-app provider is Speech Spark; no provider means no mic. */
export type VoiceProvider = 'speechspark';
