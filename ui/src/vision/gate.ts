/**
 * Pure vision gate shared by the panel and the Node tests. No DOM access, so
 * the decision is testable without a browser.
 */
export const VISION_QUESTION =
  /look|layout|clip|overlap|spacing|screenshot|capture|viewport|why is this|inspect the canvas|visual|misaligned|cut off/i;

export interface VisionGateInput {
  /** Server-reported model capability; unknown/old servers read as false. */
  vision: boolean;
  /** The user pressed the camera toggle for this turn. */
  requested: boolean;
  /** The typed question, without the context header. */
  question: string;
}

/** True only when the model can see and the turn actually needs the viewport. */
export function shouldAttachViewport(input: VisionGateInput): boolean {
  if (!input.vision) return false;
  return input.requested || VISION_QUESTION.test(input.question);
}

export type ViewportTarget = 'canvas' | 'drawer' | 'auto';
