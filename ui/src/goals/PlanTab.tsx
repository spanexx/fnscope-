import React, { useEffect, useState } from 'react';
import { Layers, Sparkles } from 'lucide-react';
import Badge from '../components/Badge';
import Button from '../components/Button';
import type { ScopeDescriptor } from '../types/index';
import {
  planCoverage,
  planProgress,
  patchStatusLabel,
  skillName,
  type GoalArea,
  type GoalRecord,
  type PlanRecord,
  type SkillRecord,
} from './goals';
import GlobalSkillsPanel from './GlobalSkillsPanel';
import StrategyPanel from './StrategyPanel';
import { fetchStrategies, selectActiveSkill } from './strategyApi';
import {
  activeStrategyRoutes,
  newFeatureRouteSkill,
  type StrategyListResult,
} from './strategies';

interface PlanTabProps {
  scope: ScopeDescriptor;
  activeGoal: GoalRecord | null;
  goalAreas: GoalArea[];
  activeStrategyId: string;
  activeSkillId?: string;
  activeSkillLabel: string;
  planList: PlanRecord[];
  skills: SkillRecord[];
  busy: boolean;
  onAskAssistant?: () => void;
  askAssistant: () => void;
  openSchema: (schemaId: string) => void;
  openDraft: (draftId: string) => void;
  onStrategyChanged?: (strategyId: string) => void;
  onActiveSkillChanged?: (skillId: string) => void;
  onOpenFile: (path: string) => void;
}

function patchTone(status: string): 'ok' | 'warn' | 'neutral' {
  if (status === 'done') return 'ok';
  if (status === 'in_progress') return 'warn';
  return 'neutral';
}

/** Plan by patch workspace with execution strategy, progress and goal quotes. */
export default function PlanTab({
  scope,
  activeGoal,
  goalAreas,
  activeStrategyId,
  activeSkillId,
  activeSkillLabel,
  planList,
  skills,
  busy,
  onAskAssistant,
  askAssistant,
  openSchema,
  openDraft,
  onStrategyChanged,
  onActiveSkillChanged,
  onOpenFile,
}: PlanTabProps) {
  const [strategyList, setStrategyList] = useState<StrategyListResult | null>(null);
  const [strategyError, setStrategyError] = useState<string | null>(null);
  const [savingStrategy, setSavingStrategy] = useState(false);

  useEffect(() => {
    let alive = true;
    const controller = new AbortController();
    fetchStrategies(scope, controller.signal)
      .then((result) => {
        if (alive) {
          setStrategyList(result);
          setStrategyError(null);
        }
      })
      .catch((error: unknown) => {
        if (alive) setStrategyError(error instanceof Error ? error.message : String(error));
      });
    return () => {
      alive = false;
      controller.abort();
    };
  }, [scope]);

  async function reloadStrategies() {
    try {
      const result = await fetchStrategies(scope);
      setStrategyList(result);
      setStrategyError(null);
    } catch (error) {
      setStrategyError(error instanceof Error ? error.message : String(error));
    }
  }

  async function askForPlan() {
    const target = strategyList
      ? newFeatureRouteSkill(strategyList)
      : { slug: 'feature-pipeline', skillId: 'feature-pipeline' };
    setSavingStrategy(true);
    setStrategyError(null);
    try {
      if (activeSkillId !== target.skillId && activeSkillId !== target.slug) {
        await selectActiveSkill(scope, target.skillId);
        onActiveSkillChanged?.(target.skillId);
      }
      askAssistant();
    } catch (error) {
      setStrategyError(error instanceof Error ? error.message : String(error));
    } finally {
      setSavingStrategy(false);
    }
  }

  const routes = strategyList ? activeStrategyRoutes(strategyList) : null;

  return (
    <div
      role="tabpanel"
      id="fnscope-goal-panel-plan"
      aria-labelledby="fnscope-goal-tab-plan"
      className="space-y-5"
    >
      <div className="flex flex-wrap items-start justify-between gap-3">
        <div>
          <h3 className="text-[15px] font-semibold text-ink">
            Plans for {activeGoal ? activeGoal.title : 'this project'}
          </h3>
          <p className="mt-1 max-w-[640px] text-[12.5px] leading-5 text-muted">
            Active skill: <span className="text-ink">{activeSkillLabel}</span>. Each patch quotes
            the goal areas it serves and links to real schemas and drafts.
          </p>
          {routes ? (
            <p className="mt-1 max-w-[720px] text-[12px] leading-5 text-muted" data-plan-routes>
              Routes: <code className="font-mono text-[11px]">new_feature</code> →{' '}
              <span className="font-medium text-ink">{routes.new_feature.skill || 'unset'}</span>
              {routes.new_feature.required_docs.length
                ? ` (required docs: ${routes.new_feature.required_docs.join(', ')})`
                : ' (no required docs)'}
              ; <code className="font-mono text-[11px]">bug_or_gap</code> →{' '}
              <span className="font-medium text-ink">{routes.bug_or_gap.skill || 'unset'}</span>
              {routes.bug_or_gap.sync_docs ? ' (sync docs)' : ''}
            </p>
          ) : null}
        </div>
        {onAskAssistant ? (
          <Button
            variant="primary"
            size="md"
            disabled={busy || !activeGoal || savingStrategy}
            onClick={() => void askForPlan()}
            title="Select the new_feature route skill, then open the assistant to plan"
          >
            <Sparkles className="h-4 w-4" aria-hidden="true" />
            Ask assistant to plan
          </Button>
        ) : null}
      </div>

      {strategyError ? <p className="text-[12px] text-err">{strategyError}</p> : null}
      <StrategyPanel
        scope={scope}
        strategies={strategyList?.strategies ?? []}
        activeStrategyId={activeStrategyId}
        manifest={
          strategyList?.manifest ?? {
            source: 'default',
            present: false,
            valid: true,
            resolvedSkills: [],
            missingSkills: [],
          }
        }
        archivedSkills={strategyList?.archivedSkills ?? []}
        busy={busy || savingStrategy}
        onReload={reloadStrategies}
        onStrategyChanged={onStrategyChanged}
        onOpenFile={onOpenFile}
      />
      <GlobalSkillsPanel scope={scope} busy={busy || savingStrategy} />

      {planList.length === 0 ? (
        <section className="rounded-xl border border-dashed border-line-strong bg-bg px-6 py-8 text-center">
          <span className="mx-auto grid h-11 w-11 place-items-center rounded-full border border-accent/25 bg-accent/10 text-accent">
            <Layers className="h-5 w-5" aria-hidden="true" />
          </span>
          <h4 className="mt-3 text-[15px] font-semibold text-ink">
            No plan saved for this project yet
          </h4>
          <p className="mx-auto mt-1.5 max-w-[560px] text-[13px] leading-5 text-muted">
            Ask the assistant to plan from the goal. It reads the active skill, quotes goal areas
            and saves ordered patches with the schemas and drafts each patch touches.
          </p>
          {onAskAssistant ? (
            <div className="mt-4 flex justify-center">
              <Button
                variant="primary"
                size="md"
                disabled={busy || !activeGoal || savingStrategy}
                onClick={() => void askForPlan()}
              >
                <Sparkles className="h-4 w-4" aria-hidden="true" />
                Ask assistant to plan
              </Button>
            </div>
          ) : null}
        </section>
      ) : (
        <div className="space-y-4">
          {planList.map((plan) => {
            const progress = planProgress(plan);
            const patchPercent = progress.total
              ? Math.floor((progress.done * 100) / progress.total)
              : 0;
            const coverage = planCoverage(plan, goalAreas, activeGoal?.revision ?? 0);
            return (
              <section key={plan.id} className="rounded-xl border border-line bg-bg p-5">
                <div className="flex flex-wrap items-start justify-between gap-3">
                  <div className="min-w-0">
                    <div className="flex flex-wrap items-center gap-1.5">
                      <h4 className="text-[15px] font-semibold text-ink">{plan.title}</h4>
                      <Badge tone="neutral">
                        {progress.done}/{progress.total} patches done ({patchPercent}%)
                      </Badge>
                      <Badge tone={coverage.stale ? 'warn' : 'ok'}>
                        {coverage.covered}/{coverage.total} goal areas ({coverage.percent}%)
                      </Badge>
                      <Badge tone="info">skill {skillName(skills, plan.skillId)}</Badge>
                      <Badge tone={coverage.stale ? 'warn' : 'neutral'}>
                        goal revision {plan.goalRevision}
                        {coverage.stale ? ' (stale)' : ''}
                      </Badge>
                    </div>
                    {plan.summary ? (
                      <p className="mt-1.5 text-[13px] leading-5 text-muted">{plan.summary}</p>
                    ) : null}
                  </div>
                  <span className="font-mono text-[10.5px] text-faint">{plan.id}</span>
                </div>
                <ol className="mt-4 space-y-3">
                  {plan.patches.map((patch, index) => (
                    <li
                      key={patch.id || `${plan.id}-${index}`}
                      className="rounded-lg border border-line bg-surface px-4 py-3"
                    >
                      <div className="flex flex-wrap items-center gap-2">
                        <span className="grid h-6 w-6 shrink-0 place-items-center rounded-full border border-line-strong bg-bg font-mono text-[11px] text-muted">
                          {index + 1}
                        </span>
                        <Badge tone={patchTone(patch.status)}>
                          {patchStatusLabel(patch.status)}
                        </Badge>
                        <span className="text-[13.5px] font-medium text-ink">{patch.title}</span>
                      </div>
                      {patch.summary ? (
                        <p className="mt-2 whitespace-pre-wrap pl-8 text-[13px] leading-5 text-muted">
                          {patch.summary}
                        </p>
                      ) : null}
                      {patch.goalRefs.length ? (
                        <div className="mt-2 space-y-1 pl-8">
                          {patch.goalRefs.map((reference, refIndex) => (
                            <blockquote
                              key={`${reference.quote}-${refIndex}`}
                              className="border-l-2 border-accent/40 pl-2 text-[12px] italic text-muted"
                              title={reference.areaId || 'goal quote'}
                            >
                              “{reference.quote}”
                            </blockquote>
                          ))}
                        </div>
                      ) : (
                        <p className="mt-1.5 pl-8 text-[11.5px] text-warn">
                          no goal quote yet
                        </p>
                      )}
                      {patch.dependsOn.length ? (
                        <p className="mt-1.5 pl-8 font-mono text-[10.5px] text-faint">
                          depends on {patch.dependsOn.join(', ')}
                        </p>
                      ) : null}
                      {patch.schemaIds.length || patch.draftIds.length ? (
                        <div className="mt-2.5 flex flex-wrap items-center gap-2 pl-8">
                          {patch.schemaIds.map((schemaId) => (
                            <button
                              key={schemaId}
                              type="button"
                              onClick={() => openSchema(schemaId)}
                              title={`Open schema ${schemaId}`}
                              className="inline-flex items-center gap-1 rounded-md border border-info/30 bg-info/10 px-2 py-1 font-mono text-[11px] text-info hover:bg-info/20 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
                            >
                              schema {schemaId}
                            </button>
                          ))}
                          {patch.draftIds.map((draftId) => (
                            <button
                              key={draftId}
                              type="button"
                              onClick={() => openDraft(draftId)}
                              title={`Open draft ${draftId}`}
                              className="inline-flex items-center gap-1 rounded-md border border-accent/30 bg-accent/10 px-2 py-1 font-mono text-[11px] text-accent hover:bg-accent/20 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
                            >
                              draft {draftId}
                            </button>
                          ))}
                        </div>
                      ) : null}
                    </li>
                  ))}
                </ol>
              </section>
            );
          })}
        </div>
      )}
    </div>
  );
}
