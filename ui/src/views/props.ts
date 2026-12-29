import type { Crumb } from '../components/BreadcrumbBar';
import type { BlueprintFinding, BlueprintSeverity } from '../blueprints/blueprintCheck';
import type { ChangeMark } from '../source-control';
import type { InvocationVisual } from '../invoke/invocation';
import type { NodeDirection } from './nodeViewModel';
import type { ScopeBoundaryView, ScopeLevel } from '../scope/scopeBoundary';
import type { CanvasSelection } from '../state/selection';
import type {
  DraftFnRecord,
  FnGraph,
  FnRecord,
  FnSchemaEdge,
  ProjectBlueprint,
  SchemaRecord,
  SchemaRelation,
  ScopeDescriptor,
  ViewId,
} from '../types/index';

/**
 * Canvas contract shared by all five views. Selection, call path and drawer
 * state stay with the orchestrator; views only read the manifest and report intent.
 */
export interface CanvasViewProps {
  /** Served manifest, used only to resolve real caller/callee records. */
  graph: FnGraph;
  /** Active scope, used by cross-scope breadcrumb lookups. */
  scope?: ScopeDescriptor | null;
  /** Server-routed highlight from `app.highlight`. */
  highlight?: {
    nodeIds: string[];
    edgeIds: string[];
    file?: string;
    line?: number;
    reason?: string;
  } | null;
  /** Active five-level scope boundary; narrow levels drive the canvas pins. */
  boundary?: ScopeBoundaryView | null;
  /** Move the workspace to another boundary level after a pin jump. */
  onBoundaryFocus?: (level: ScopeLevel, id: string) => void;
  /** Selected record; null means no function is the primary target. */
  fn: FnRecord | null;
  /** Primary inspection target shared by every non-Node view. */
  selection: CanvasSelection;
  /** Intended stack saved at creation; drives the scope-mode overview. */
  blueprint?: ProjectBlueprint;
  /** Which of the five canvases to render. */
  view: ViewId;
  /** Switch canvases without changing the selection (quick actions). */
  onViewChange?: (view: ViewId) => void;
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
  /** Unreviewed function changes keyed by function id; drives canvas badges. */
  changes?: Map<string, ChangeMark>;
  /** Newly inserted step ids of the selected function. */
  changedStepIds?: Set<string>;
  /** Mark one function's change reviewed. */
  onReviewChange?: (functionId: string) => void;
  /** Mark every project change reviewed. */
  onClearChanges?: () => void;
  /** Open the Source Control drawer focused on one changed file. */
  onOpenSourceControl?: (filePath: string) => void;
  /** Persisted Node canvas direction. */
  nodeDirection: NodeDirection;
  /** Change the persisted Node canvas direction. */
  onNodeDirectionChange: (direction: NodeDirection) => void;
  /** Language-neutral schemas for the active scope. */
  schemas: SchemaRecord[];
  /** Worst blueprint finding severity per schema card id; absent means clean. */
  schemaSeverities?: Record<string, BlueprintSeverity>;
  /** False on a legacy server with no schema route; hides every authoring action. */
  schemaEnabled: boolean;
  /** Saved freeform positions for this scope, keyed by schema id. */
  schemaPositions: Record<string, { x: number; y: number }>;
  /** Saved footprints for this scope, keyed by schema id. */
  schemaSizes: Record<string, { width: number; height: number }>;
  /** Selected schema ids; more than one is allowed for a future multi-drag. */
  schemaSelectedIds: string[];
  /** Select a schema on the canvas without opening the inspector. */
  onSelectSchema: (schemaId: string, additive: boolean) => void;  /** Open the schema inspector for one id (double-click or toolbar). */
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
  /** Draft functions on the same Node canvas. */
  drafts: DraftFnRecord[];
  /** Worst blueprint finding severity per draft card id; absent means clean. */
  draftSeverities?: Record<string, BlueprintSeverity>;
  /** Latest full audit, filtered per draft by the Story and 1-Hop panes. */
  blueprintFindings?: BlueprintFinding[];
  /** Saved freeform positions for drafts, keyed by draft id. */
  draftPositions: Record<string, { x: number; y: number }>;
  /** Saved footprints for drafts, keyed by draft id. */
  draftSizes: Record<string, { width: number; height: number }>;
  /** Selected draft ids; separate from schema selection. */
  draftSelectedIds: string[];
  /** Select a draft without opening the inspector. */
  onSelectDraft: (draftId: string, additive: boolean) => void;
  /** Open the draft inspector for one id. */
  onOpenDraft: (draftId: string) => void;
  /** Focus a draft for dragging without opening the inspector. */
  onFocusDraft: (draftId: string) => void;
  /** Persist final positions for the moved draft blocks. */
  onMoveDrafts: (positions: Record<string, { x: number; y: number }>) => void;
  /** Persist the final footprint of one resized draft block. */
  onResizeDrafts: (draftId: string, size: { width: number; height: number }) => void;
  /** Open the inspector with a blank draft. */
  onAddDraft: () => void;
  /** Draft ids the last apply linked to a generated file; drives the GENERATED chip. */
  generatedFnIds: string[];
  /** Present when the server can plan and apply code; hides the header action otherwise. */
  onGenerateCode?: () => void;
  /** Persist a new draft-to-schema or draft-to-draft edge. */
  onAddDraftEdge: (
    draftId: string,
    targetId: string,
    kind: string,
    label?: string,
    targetKind?: 'schema' | 'draft'
  ) => void;
  /** Persist a changed draft edge by id. */
  onUpdateDraftEdge: (draftId: string, edge: FnSchemaEdge) => void;
  /** Remove a draft edge by id. */
  onRemoveDraftEdge: (draftId: string, edgeId: string) => void;
  /** Return every view to scope mode with no primary target. */
  onClearSelection: () => void;
  /** Replace both block selections with the ids a marquee touched. */
  onMarqueeSelect?: (schemaIds: string[], draftIds: string[]) => void;
  /** Optional parsed READ/WRITE touchpoints from a future schema scan. */
  schemaLinks?: Array<{ fnId: string; schemaId: string; kind: string }>;
  /** Surface a blocked-drop reason. */
  onWarning: (message: string) => void;
}
