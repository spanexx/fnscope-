import type { VoicePlugin } from './types';
import { encodeWav } from './wav';

type AudioContextCtor = new () => AudioContext;

function audioContext(): AudioContext {
  const ctor =
    window.AudioContext ||
    (window as unknown as { webkitAudioContext?: AudioContextCtor }).webkitAudioContext;
  if (!ctor) throw new Error('This engine has no Web Audio support.');
  return new ctor();
}

function errorMessage(value: unknown): string {
  return value instanceof Error ? value.message : String(value);
}

/**
 * Speech Spark through the same-origin fnscope proxy.
 *
 * TTS returns WAV over `/api/voice/tts`; dictation records one window and posts
 * it to `/api/voice/stt`, which forwards to Speech Spark's transcribe route.
 */
export class SpeechSparkPlugin implements VoicePlugin {
  id = 'speechspark' as const;
  private recorder: MediaRecorder | null = null;
  private stream: MediaStream | null = null;
  private chunks: Blob[] = [];
  private session = `spark-${Date.now().toString(36)}`;
  private sequence = 0;
  private source: AudioBufferSourceNode | null = null;

  async isAvailable(): Promise<boolean> {
    try {
      const response = await fetch('/api/voice/status', { headers: { Accept: 'application/json' } });
      if (!response.ok) return false;
      const status = (await response.json()) as { available?: boolean };
      return status.available === true;
    } catch {
      return false;
    }
  }

  async speak(text: string): Promise<void> {
    const response = await fetch('/api/voice/tts', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ text }),
    });
    if (!response.ok) {
      let detail = `voice provider returned HTTP ${response.status}`;
      try {
        const body = (await response.json()) as { error?: string };
        if (body.error) detail = body.error;
      } catch {
        // Keep the status line when the body is not JSON.
      }
      throw new Error(detail);
    }
    const bytes = await response.arrayBuffer();
    const context = audioContext();
    try {
      const buffer = await context.decodeAudioData(bytes.slice(0));
      const source = context.createBufferSource();
      source.buffer = buffer;
      source.connect(context.destination);
      this.source?.stop();
      this.source = source;
      source.onended = () => {
        this.source = null;
        void context.close();
      };
      source.start();
    } catch (error) {
      void context.close();
      throw new Error(`could not play the voice reply: ${errorMessage(error)}`);
    }
  }

  async startListening(
    onText: (text: string) => void,
    onError: (error: string) => void
  ): Promise<void> {
    if (this.recorder) return;
    if (!navigator.mediaDevices?.getUserMedia || typeof MediaRecorder === 'undefined') {
      onError('Microphone recording is not available in this engine.');
      return;
    }
    try {
      this.stream = await navigator.mediaDevices.getUserMedia({ audio: true });
      this.chunks = [];
      const recorder = new MediaRecorder(this.stream);
      this.recorder = recorder;
      recorder.ondataavailable = (event) => {
        if (event.data.size > 0) this.chunks.push(event.data);
      };
      recorder.onstop = () => {
        const blob = new Blob(this.chunks, { type: recorder.mimeType || 'audio/webm' });
        this.chunks = [];
        this.cleanup();
        void this.transcribe(blob).then(onText).catch((error) => onError(errorMessage(error)));
      };
      recorder.start();
    } catch (error) {
      this.cleanup();
      onError(errorMessage(error));
    }
  }

  stopListening(): void {
    if (!this.recorder) return;
    try {
      this.recorder.stop();
    } catch {
      this.cleanup();
    }
  }

  private cleanup(): void {
    this.stream?.getTracks().forEach((track) => track.stop());
    this.stream = null;
    this.recorder = null;
  }

  private async transcribe(blob: Blob): Promise<string> {
    const context = audioContext();
    let wav: ArrayBuffer;
    try {
      const decoded = await context.decodeAudioData(await blob.arrayBuffer());
      wav = encodeWav(decoded.getChannelData(0), decoded.sampleRate);
    } catch (error) {
      throw new Error(`could not decode the recording: ${errorMessage(error)}`);
    } finally {
      void context.close();
    }
    const sequence = this.sequence;
    this.sequence += 1;
    const url = `/api/voice/stt?sessionId=${encodeURIComponent(this.session)}&sequence=${sequence}`;
    const response = await fetch(url, {
      method: 'POST',
      headers: { 'Content-Type': 'audio/wav' },
      body: wav,
    });
    if (!response.ok) {
      let detail = `voice provider returned HTTP ${response.status}`;
      try {
        const body = (await response.json()) as { error?: string };
        if (body.error) detail = body.error;
      } catch {
        // Keep the status line when the body is not JSON.
      }
      throw new Error(detail);
    }
    const body = (await response.json()) as { text?: string };
    return typeof body.text === 'string' ? body.text : '';
  }
}
