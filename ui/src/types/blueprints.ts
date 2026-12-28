/** Inclusive one-based source line span for an anchored annotation. */
export interface AnnotationLineRange {
  start: number;
  end: number;
}

/** Optional sub-target an annotation pins: step, field or source line range. */
export interface AnnotationAnchor {
  afterStep?: string;
  field?: string;
  lineRange?: AnnotationLineRange;
}

/** One issue from the internal five-check Blueprint inspection model. */
export interface BlueprintIssue {
  id: string;
  rule: string;
  severity: 'error' | 'warning' | 'info';
  title: string;
  detail: string;
  targetKind: string;
  targetId: string;
  targetName?: string;
  anchor?: AnnotationAnchor;
  autoFixable: boolean;
  patch?: BlueprintPatch;
}

/** Result of POST /api/scopes/{id}/blueprint/inspect. */
export interface BlueprintInspection {
  issues: BlueprintIssue[];
  checked: BlueprintChecked;
  unreviewedChanges: number;
  activeAnnotations: number;
}

/** Result of POST /api/scopes/{id}/blueprint/inspect/fix. */
export interface BlueprintInspectFixResult {
  inspection: BlueprintInspection;
  applied: string[];
  skipped: string[];
}

/** Result of POST /api/scopes/{id}/blueprint/inspect/annotations. */
export interface BlueprintInspectAnnotateResult {
  inspection: BlueprintInspection;
  annotations: import('../annotations/annotations').Annotation[];
  skipped: string[];
}

// Watcher shapes live in the watcher domain module; keep the old barrel export.
export type {
  ScopeFinding,
  ScopeFindingsResponse,
  WatcherChatResponse,
  WatcherCountdown,
  WatcherCountdownAction,
  WatcherCountdownResponse,
  WatcherFinding,
  WatcherMode,
  WatcherProfileListResponse,
  WatcherProfileUpdate,
  WatcherProfileView,
  WatcherRunResponse,
  WatcherScopeListResponse,
  WatcherScopeView,
  WatcherSessionResponse,
  WatcherStop,
  WatcherVerdict,
} from '../watchers/types';
