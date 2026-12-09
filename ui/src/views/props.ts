import type { Crumb } from '../components/BreadcrumbBar';
import type { InvocationVisual } from '../lib/invocation';
import type { NodeDirection } from '../lib/nodeView';
import type { FnGraph, FnRecord, SchemaRecord, SchemaRelation, ViewId } from '../lib/types';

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
  /** Language-neutral schemas for the active scope. */
  schemas: SchemaRecord[];
  /** False on a legacy server with no schema route; hides every authoring action. */
  schemaEnabled: boolean;
  /** Saved freeform positions for this scope, keyed by schema id. */
  schemaPositions: Record<string, { x: number; y: number }>;
  /** Saved footprints for this scope, keyed by schema id. */
  schemaSizes: Record<string, { width: number; height: number }>;
  /** Selected schema ids; more than one is allowed for a future multi-drag. */
  schemaSelectedIds: string[];
  /** Select a schema on the canvas without opening the inspector. */
  onSelectSchema: (schemaId: string, additive: boolean) => void;
  /** Open the schema inspector for one id (double-click or toolbar). */
  onOpenSchema: (schemaId: string) => void;
  /** Focus a schema for dragging without opening the inspector. */
  onFocusSchema: (schemaId: string) => void;
  /** Persist final freeform positions for the moved blocks. */
  onMoveSchemas: (positions: Record<string, { x: number; y: number }>) => void;
  /** Persist the final footprint of one resized block. */
  onResizeSchemas: (schemaId: string, size: { width: number; height: number }) => void;
  /** Open the inspector with a blank draft. */
  onAddSchema: () => void;
  /** Persist a new relation on the source schema. */
  onAddRelation: (sourceId: string, targetId: string, kind: string, label?: string) => void;
  /** Persist a changed relation by id. */
  onUpdateRelation: (sourceId: string, relation: SchemaRelation) => void;
  /** Point an existing relation at a new target. */
  onRerouteRelation: (sourceId: string, relation: SchemaRelation, targetId: string) => void;
  /** Remove a relation from the source schema. */
  onRemoveRelation: (sourceId: string, relationId: string) => void;
  /** Surface a blocked-drop reason. */
  onWarning: (message: string) => void;
}
