import type { InvokeMode } from '../types/index';

/** True for every mode that executes source; simulate is a pure replay. */
export function isLiveMode(mode: InvokeMode | null | undefined): boolean {
  return mode === 'node' || mode === 'python' || mode === 'go' || mode === 'rust';
}

/** Short label for the live runner, or a neutral label when none is known. */
export function liveRunnerLabel(mode: InvokeMode | null | undefined): string {
  switch (mode) {
    case 'node':
      return 'Live Node';
    case 'python':
      return 'Live Python';
    case 'go':
      return 'Live Go';
    case 'rust':
      return 'Live Rust';
    default:
      return 'Live runner';
  }
}

/** Label for a completed response, keeping simulate and live runs distinct. */
export function responseLabel(mode: InvokeMode | null | undefined): string {
  if (mode === 'simulate') return 'Simulated response';
  if (isLiveMode(mode)) return `${liveRunnerLabel(mode)} response`;
  return 'Server response';
}
