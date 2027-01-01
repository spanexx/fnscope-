import React, { useCallback, useEffect, useRef, useState } from 'react';
import {
  AlertCircle,
  Boxes,
  Folder,
  Layers,
  Loader2,
  MessageSquare,
  X,
} from 'lucide-react';
import IconButton from '../components/IconButton';
import PlanTab from './PlanTab';
import { fetchSkills, fetchGoalDetail, fetchGoals, fetchPlans } from '../api';
import {
  normalizeGoalState,
  type GoalDetailResult,
  type GoalState,
  type PlanRecord,
  type SkillRecord,
} from './goals';
import type { ScopeDescriptor } from '../types/index';
import TypesPanel from '../types/TypesPanel';
import AnnotationsPanel from '../annotations/AnnotationsPanel';
import { workspaceLabel } from '../scope/workspaceIdentity';
import { useFocusTrap } from '../state/useFocusTrap';

export type WorkspaceTab = 'annotations' | 'types' | 'plan';

interface GoalDialogProps {
  open: boolean;
  /** The active project; annotations, types and plans are always scoped to it. */
  scope: ScopeDescriptor | null;
  onClose: () => void;
  onOpenSchema: (schemaId: string) => void;
  onOpenDraft: (draftId: string) => void;
  onOpenFile: (path: string) => void;
  onAskAssistant?: () => void;
  /** Optional tab requested by the opener (status bar or annotation popover). */
  initialTab?: WorkspaceTab;
}

type Tab = WorkspaceTab;

const EMPTY_STATE: GoalState = {
  activeGoalId: null,
  activeSkillId: 'builtin-default',
  activeStrategyId: 'feature-pipeline',
};

function errorMessage(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

/**
 * Project workspace dialog: annotations, types and patch plans. Goal and skill
 * files live on disk now, but their server data still feeds Plan by patch.
 */
export default function GoalDialog({
  open,
  scope,
  onClose,
  onOpenSchema,
  onOpenDraft,
  onOpenFile,
  onAskAssistant,
  initialTab = 'annotations',
}: GoalDialogProps) {
  const dialogRef = useRef<HTMLElement>(null);
  const [tab, setTab] = useState<Tab>('annotations');
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [goalState, setGoalState] = useState<GoalState>(EMPTY_STATE);
  const [skills, setSkills] = useState<SkillRecord[]>([]);
  const [activeSkillId, setActiveSkillId] = useState('builtin-default');
  const [plans, setPlans] = useState<PlanRecord[]>([]);
  const [selectedGoalId, setSelectedGoalId] = useState<string | null>(null);
  const [detail, setDetail] = useState<GoalDetailResult | null>(null);

  const openDialog = open && Boolean(scope) && !scope?.compatibility;

  useFocusTrap(dialogRef, openDialog, onClose, {
    initialFocus: true,
    restoreFocus: true,
  });

  const load = useCallback(
    async (preferGoalId?: string | null) => {
      if (!scope || scope.compatibility) return;
      setLoading(true);
      setError(null);
      try {
        const [goalResult, skillResult, planResult] = await Promise.all([
          fetchGoals(scope),
          fetchSkills(scope),
          fetchPlans(scope),
        ]);
        const loadedState = normalizeGoalState(goalResult.state);
        setGoalState(loadedState);
        setSkills(skillResult.skills);
        setActiveSkillId(skillResult.activeSkillId);
        setPlans(planResult);
        const goalId =
          preferGoalId || loadedState.activeGoalId || goalResult.goals[0]?.id || null;
        setSelectedGoalId(goalId);
        setDetail(goalId ? await fetchGoalDetail(scope, goalId) : null);
      } catch (caught) {
        setError(errorMessage(caught));
      } finally {
        setLoading(false);
        window.dispatchEvent(new CustomEvent('fnscope:context-library-changed'));
      }
    },
    [scope]
  );

  useEffect(() => {
    if (!openDialog || !scope) return;
    setTab(initialTab);
    setError(null);
    void load();
    // The scope id is the project boundary; reload when it changes.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [openDialog, scope?.id]);

  if (!openDialog || !scope) return null;

  const projectLabel = workspaceLabel(scope);
  const activeGoal = detail?.goal ?? null;
  const activeSkillIdNow = activeSkillId || goalState.activeSkillId;
  const activeSkill = skills.find((skill) => skill.id === activeSkillIdNow) ?? null;
  const shownPlans = selectedGoalId
    ? plans.filter((plan) => plan.goalId === selectedGoalId)
    : plans;
  const planList = shownPlans.length ? shownPlans : plans;

  function openSchema(schemaId: string) {
    onClose();
    onOpenSchema(schemaId);
  }

  function openDraft(draftId: string) {
    onClose();
    onOpenDraft(draftId);
  }

  function openFile(path: string) {
    onClose();
    onOpenFile(path);
  }

  function askAssistant() {
    onClose();
    onAskAssistant?.();
  }

  return (
    <div className="fixed inset-0 z-[75] grid place-items-center p-4 sm:p-7">
      <button
        type="button"
        className="absolute inset-0 bg-black/50 backdrop-blur-[1px]"
        aria-label="Close project workspace"
        onClick={onClose}
      />
      <section
        id="fnscope-goal-dialog"
        ref={dialogRef}
        role="dialog"
        aria-modal="true"
        aria-labelledby="fnscope-goal-title"
        className="relative flex h-[min(88dvh,920px)] w-full max-w-[1040px] flex-col overflow-hidden rounded-xl border border-line-strong bg-surface shadow-2xl"
      >
        <header className="flex shrink-0 items-start justify-between gap-4 border-b border-line bg-bg px-6 py-4">
          <div className="flex min-w-0 items-start gap-3">
            <span className="mt-0.5 grid h-9 w-9 shrink-0 place-items-center rounded-lg border border-accent/30 bg-accent/10 text-accent">
              <Layers className="h-5 w-5" aria-hidden="true" />
            </span>
            <div className="min-w-0">
              <div className="flex flex-wrap items-center gap-2">
                <h2 id="fnscope-goal-title" className="text-[17px] font-semibold text-ink">
                  Project workspace
                </h2>
                <span className="inline-flex items-center gap-1.5 rounded-full border border-accent/30 bg-accent/10 px-2.5 py-1 text-[12px] font-medium text-accent">
                  <Folder className="h-3.5 w-3.5" aria-hidden="true" />
                  {projectLabel}
                </span>
              </div>
              <p className="mt-1 max-w-[720px] text-[12.5px] leading-5 text-muted">
                This workspace lives inside{' '}
                <span className="font-medium text-ink">{projectLabel}</span>. Each project keeps its
                own annotations, types and patch plans; the assistant and operator stay global.
              </p>
            </div>
          </div>
          <IconButton label="Close project workspace" size="sm" onClick={onClose}>
            <X className="h-4 w-4" aria-hidden="true" />
          </IconButton>
        </header>

        <div
          role="tablist"
          aria-label="Project workspace sections"
          className="flex shrink-0 flex-wrap items-center gap-2 border-b border-line px-6 py-3"
        >
          {(
            [
              ['annotations', 'Annotations', MessageSquare],
              ['types', 'Types / Models', Boxes],
              ['plan', 'Plan by patch', Layers],
            ] as const
          ).map(([id, label, Icon]) => (
            <button
              key={id}
              type="button"
              role="tab"
              id={`fnscope-goal-tab-${id}`}
              aria-selected={tab === id}
              aria-controls={`fnscope-goal-panel-${id}`}
              onClick={() => setTab(id)}
              className={`inline-flex items-center gap-2 rounded-lg border px-3.5 py-2 text-[13px] font-medium transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 ${
                tab === id
                  ? 'border-accent/40 bg-accent/10 text-accent'
                  : 'border-transparent text-muted hover:border-line hover:bg-raised hover:text-ink'
              }`}
            >
              <Icon className="h-4 w-4" aria-hidden="true" />
              {label}
            </button>
          ))}
          {loading ? (
            <span className="ml-auto flex items-center gap-1.5 text-[12px] text-muted">
              <Loader2 className="h-3.5 w-3.5 animate-spin" aria-hidden="true" />
              Loading this project
            </span>
          ) : null}
        </div>

        <div className="min-h-0 flex-1 overflow-y-auto px-6 py-5">
          {error ? (
            <div
              role="alert"
              className="mb-4 flex items-start gap-2.5 rounded-lg border border-err/35 bg-err/10 px-3.5 py-2.5 text-[13px] leading-5 text-ink"
            >
              <AlertCircle className="mt-0.5 h-4 w-4 shrink-0 text-err" aria-hidden="true" />
              <span className="whitespace-pre-wrap">{error}</span>
            </div>
          ) : null}
          {tab === 'annotations' ? (
            <AnnotationsPanel
              scope={scope}
              onOpenSchema={onOpenSchema}
              onOpenDraft={onOpenDraft}
            />
          ) : null}
          {tab === 'types' ? <TypesPanel scope={scope} onOpenSchema={onOpenSchema} /> : null}
          {tab === 'plan' ? (
            <PlanTab
              scope={scope}
              activeGoal={activeGoal}
              goalAreas={detail?.areas ?? []}
              activeStrategyId={goalState.activeStrategyId}
              activeSkillId={activeSkillIdNow}
              activeSkillLabel={activeSkill ? activeSkill.name : activeSkillIdNow}
              planList={planList}
              skills={skills}
              busy={loading}
              onAskAssistant={onAskAssistant}
              askAssistant={askAssistant}
              openSchema={openSchema}
              openDraft={openDraft}
              onOpenFile={openFile}
              onStrategyChanged={(strategyId) =>
                setGoalState((prev) => ({ ...prev, activeStrategyId: strategyId }))
              }
              onActiveSkillChanged={(skillId) => {
                setActiveSkillId(skillId);
                setGoalState((prev) => ({ ...prev, activeSkillId: skillId }));
              }}
            />
          ) : null}
        </div>
      </section>
    </div>
  );
}
