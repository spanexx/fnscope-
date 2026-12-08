import type { Crumb } from '../components/BreadcrumbBar';
import type { InvocationVisual } from '../lib/invocation';
import type { NodeDirection } from '../lib/nodeView';
import type { FnGraph, FnRecord, ViewId } from '../lib/types';

/**
 * Canvas contract shared by all five views. Selection, call path and drawer
 * state stay with the orchestrator; views only read the manifest and report intent.
 */
export interface CanvasViewProps {
  /** Served manifest, used only to resolve real caller/callee records. */
  graph: FnGraph;
  /** Selected record; null renders the shared no-selection empty state. */
  fn: FnRecord | null;
  /** Which of the five canvases to render. */
  view: ViewId;
  /** Follow an incoming caller (prepend to the call path). */
  onCaller: (fnId: string) => void;
  /** Follow an outgoing callee (append to the call path). */
  onCallee: (fnId: string) => void;
  /** Plain selection, used by compact step inspection. */
  onSelect: (fnId: string) => void;
  /** Open a function directly in Story mode (Node view). */
  onOpenStory: (fnId: string) => void;
  /** Open the invoke sandbox for the selected function. */
  onInvoke: () => void;
  /** Optional call path; views read it but never mutate it. */
  trail?: Crumb[];
  /** Visual state of the current live run; null when no run is being shown. */
  run?: InvocationVisual | null;
  /** Persisted Node canvas direction. */
  nodeDirection: NodeDirection;
  /** Change the persisted Node canvas direction. */
  onNodeDirectionChange: (direction: NodeDirection) => void;
}
