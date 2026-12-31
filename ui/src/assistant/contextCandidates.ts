/**
 * Pure construction of the composer's `@` picker candidates and the focus
 * shortlist. Extracted from the provider so the picker list stays testable.
 */
import { isActiveAnnotation, type Annotation, type AnnotationCounts } from '../annotations/annotations';
import type { GoalRecord, SkillRecord } from '../goals/goals';
import type { TypeDefinition } from '../types/typeDefs';
import { typeKey } from '../types/typeLinks';
import type {
  ContextCandidate,
  DraftFnRecord,
  FnGraph,
  SchemaRecord,
  ScopeDescriptor,
  ViewId,
} from '../types/index';
import { viewContextLabel } from './contextRefs';

export interface ContextCandidateInput {
  scope: ScopeDescriptor | null;
  view: ViewId | null;
  schemas: readonly SchemaRecord[];
  drafts: readonly DraftFnRecord[];
  graph: FnGraph | null;
  contextGoals: readonly GoalRecord[];
  contextActiveGoalId: string | null;
  contextSkills: readonly SkillRecord[];
  contextTypes: readonly TypeDefinition[];
  contextAnnotations: readonly Annotation[];
  contextAnnotationCounts: AnnotationCounts;
}

/** Every candidate the `@` picker can offer for the current project state. */
export function buildContextCandidates(input: ContextCandidateInput): ContextCandidate[] {
  const out: ContextCandidate[] = [];
  const {
    scope,
    view,
    schemas,
    drafts,
    graph,
    contextGoals,
    contextActiveGoalId,
    contextSkills,
    contextTypes,
    contextAnnotations,
    contextAnnotationCounts,
  } = input;
  if (scope) {
    out.push({
      kind: 'project',
      id: scope.id,
      label: `Project \u00b7 ${scope.label || scope.id}`,
      detail: 'Whole project overview',
      group: 'In this view',
    });
  }
  if (view) {
    out.push({
      kind: 'view',
      id: view,
      label: viewContextLabel(view),
      detail: 'Current canvas view',
      group: 'In this view',
    });
  }
  for (const schema of schemas) {
    out.push({
      kind: 'schema',
      id: schema.id,
      label: schema.name,
      detail: `Schema \u00b7 ${schema.fields.length} field${schema.fields.length === 1 ? '' : 's'}`,
      group: 'Schemas',
    });
  }
  for (const definition of contextTypes) {
    const linkedSchema = schemas.find(
      (schema) => typeKey(schema.name) === typeKey(definition.name)
    );
    out.push({
      kind: 'type',
      id: definition.id,
      label: definition.name,
      detail: `Type / Model \u00b7 ${definition.kind}${linkedSchema ? ` \u00b7 links Schema ${linkedSchema.name}` : ''}`,
      group: 'Types / Models',
    });
  }
  for (const draft of drafts) {
    out.push({
      kind: 'draft',
      id: draft.id,
      label: draft.name,
      detail: `Draft ${draft.kind} \u00b7 ${draft.steps.length} step${draft.steps.length === 1 ? '' : 's'}`,
      group: 'Drafts',
    });
  }
  const fileCounts = new Map<string, number>();
  for (const fn of graph?.functions ?? []) {
    out.push({
      kind: 'function',
      id: fn.id,
      label: `${fn.name}()`,
      detail: `${fn.filePath}:${fn.line}`,
      group: 'Functions',
    });
    if (fn.filePath) fileCounts.set(fn.filePath, (fileCounts.get(fn.filePath) ?? 0) + 1);
  }
  for (const [path, count] of fileCounts) {
    out.push({
      kind: 'file',
      id: path,
      label: path.split('/').pop() || path,
      detail: `${path} \u00b7 ${count} function${count === 1 ? '' : 's'}`,
      group: 'Files',
    });
  }
  const activeAnnotations = contextAnnotations.filter(isActiveAnnotation);
  if (contextAnnotationCounts.active > 0) {
    out.push({
      kind: 'annotation',
      id: 'all',
      label: 'annotation',
      detail: `All open annotations \u00b7 ${contextAnnotationCounts.open} open, ${contextAnnotationCounts.stale} stale${contextAnnotationCounts.inProgress > 0 ? `, ${contextAnnotationCounts.inProgress} in progress` : ''}`,
      group: 'Annotations',
    });
    for (const annotation of activeAnnotations) {
      out.push({
        kind: 'annotation',
        id: annotation.id,
        label: annotation.title,
        detail: `Annotation \u00b7 ${annotation.status} \u00b7 ${annotation.targetKind}:${annotation.targetId}`,
        group: 'Annotations',
      });
    }
  }
  for (const goal of contextGoals) {
    out.push({
      kind: 'goal',
      id: goal.id,
      label: goal.title,
      detail: `Goal \u00b7 revision ${goal.revision}${goal.id === contextActiveGoalId ? ' \u00b7 active' : ''}`,
      group: 'Goal & skills',
    });
  }
  for (const skill of contextSkills) {
    out.push({
      kind: 'skill',
      id: skill.id,
      label: skill.name,
      detail: `Skill \u00b7 ${skill.description || (skill.builtin ? 'built-in' : 'custom')}`,
      group: 'Goal & skills',
    });
  }
  return out;
}

export interface FocusCandidateInput {
  contextCandidates: readonly ContextCandidate[];
  contextTypes: readonly TypeDefinition[];
  contextAnnotations: readonly Annotation[];
  selection: { kind: string; id: string } | null;
  schemas: readonly SchemaRecord[];
  drafts: readonly DraftFnRecord[];
  graph: FnGraph | null;
  view: ViewId | null;
  scope: ScopeDescriptor | null;
}

/** Candidates related to the current selection/view, shortlisted for the picker. */
export function buildFocusCandidates(input: FocusCandidateInput): ContextCandidate[] {
  const {
    contextCandidates,
    contextTypes,
    contextAnnotations,
    selection,
    schemas,
    drafts,
    graph,
    view,
    scope,
  } = input;
  const byKey = new Map(contextCandidates.map((entry) => [`${entry.kind}:${entry.id}`, entry]));
  const picked: ContextCandidate[] = [];
  const seen = new Set<string>();
  const add = (kind: ContextCandidate['kind'], id: string | undefined) => {
    if (!id) return;
    const key = `${kind}:${id}`;
    if (seen.has(key)) return;
    const candidate = byKey.get(key);
    if (!candidate) return;
    seen.add(key);
    picked.push({ ...candidate, group: 'In this view' });
  };
  const edgeTarget = (edge: DraftFnRecord['edges'][number]) => {
    const kind = edge.targetKind ?? 'schema';
    const id =
      edge.targetId ??
      (kind === 'draft' ? edge.targetDraftId : edge.targetSchemaId) ??
      '';
    return { kind, id };
  };
  if (selection?.kind === 'schema') {
    const schema = schemas.find((entry) => entry.id === selection.id);
    add('schema', selection.id);
    if (schema) {
      const linkedType = contextTypes.find(
        (entry) => typeKey(entry.name) === typeKey(schema.name)
      );
      if (linkedType) add('type', linkedType.id);
      for (const relation of schema.relations ?? []) add('schema', relation.targetSchemaId);
      for (const other of schemas) {
        if ((other.relations ?? []).some((relation) => relation.targetSchemaId === schema.id)) {
          add('schema', other.id);
        }
      }
      for (const draft of drafts) {
        if (
          draft.edges.some((edge) => {
            const target = edgeTarget(edge);
            return target.kind === 'schema' && target.id === schema.id;
          })
        ) {
          add('draft', draft.id);
        }
      }
    }
  } else if (selection?.kind === 'draft') {
    const draft = drafts.find((entry) => entry.id === selection.id);
    add('draft', selection.id);
    if (draft) {
      for (const edge of draft.edges) {
        const target = edgeTarget(edge);
        if (target.kind === 'schema' || target.kind === 'draft') add(target.kind, target.id);
      }
    }
  } else if (selection?.kind === 'fn') {
    const focused = graph?.functions.find((entry) => entry.id === selection.id);
    add('function', selection.id);
    if (focused) {
      add('file', focused.filePath);
      for (const caller of focused.calledBy ?? []) add('function', caller.fnId ?? undefined);
      for (const step of focused.steps ?? []) {
        if (step.callsFnId) add('function', step.callsFnId);
      }
    }
  } else if (view === 'node') {
    for (const schema of schemas) add('schema', schema.id);
    for (const definition of contextTypes) add('type', definition.id);
    for (const draft of drafts) add('draft', draft.id);
  } else if (view === 'map') {
    for (const entry of graph?.functions ?? []) add('function', entry.id);
  }
  const focusKind = selection?.kind === 'fn' ? 'function' : (selection?.kind ?? null);
  if (focusKind && selection) {
    for (const annotation of contextAnnotations) {
      if (annotation.targetKind === focusKind && annotation.targetId === selection.id) {
        add('annotation', annotation.id);
      }
    }
  }
  // The current view and project frame the focus; explicit selection stays first.
  if (view) add('view', view);
  if (scope) add('project', scope.id);
  return picked;
}
