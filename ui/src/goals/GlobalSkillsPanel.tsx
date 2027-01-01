import React, { useEffect, useState } from 'react';
import { Globe2, TriangleAlert } from 'lucide-react';
import Badge from '../components/Badge';
import Button from '../components/Button';
import type { ScopeDescriptor } from '../types/index';
import {
  approveSkillPromotion,
  fetchEffectiveSkills,
  fetchSkillPromotions,
  proposeGlobalPromotion,
  rejectSkillPromotion,
  skillSourceLabel,
  type EffectiveSkillView,
  type SkillConflictView,
  type SkillPromotionView,
} from './globalSkills';

interface GlobalSkillsPanelProps {
  scope: ScopeDescriptor;
  busy: boolean;
}

function tone(source: string): 'ok' | 'accent' | 'neutral' {
  if (source === 'global') return 'accent';
  if (source === 'project') return 'ok';
  return 'neutral';
}

/** Effective global+project skill precedence and the promotion approval gate. */
export default function GlobalSkillsPanel({ scope, busy }: GlobalSkillsPanelProps) {
  const [skills, setSkills] = useState<EffectiveSkillView[]>([]);
  const [conflicts, setConflicts] = useState<SkillConflictView[]>([]);
  const [promotions, setPromotions] = useState<SkillPromotionView[]>([]);
  const [error, setError] = useState<string | null>(null);
  const [pendingId, setPendingId] = useState<string | null>(null);
  const [revision, setRevision] = useState(0);

  useEffect(() => {
    let alive = true;
    const controller = new AbortController();
    Promise.all([
      fetchEffectiveSkills(scope, controller.signal),
      fetchSkillPromotions(controller.signal),
    ])
      .then(([effective, proposals]) => {
        if (!alive) return;
        setSkills(effective.skills);
        setConflicts(effective.conflicts);
        setPromotions(proposals);
        setError(null);
      })
      .catch((cause: unknown) => {
        if (alive) setError(cause instanceof Error ? cause.message : String(cause));
      });
    return () => {
      alive = false;
      controller.abort();
    };
  }, [scope, revision]);

  async function propose(skill: EffectiveSkillView) {
    setPendingId(skill.id);
    setError(null);
    try {
      await proposeGlobalPromotion(scope, skill.id);
      setRevision((value) => value + 1);
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : String(cause));
    } finally {
      setPendingId(null);
    }
  }

  async function resolve(promotion: SkillPromotionView, approve: boolean) {
    setPendingId(promotion.id);
    setError(null);
    try {
      if (approve) await approveSkillPromotion(promotion.id);
      else await rejectSkillPromotion(promotion.id);
      setRevision((value) => value + 1);
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : String(cause));
    } finally {
      setPendingId(null);
    }
  }

  const projectSkills = skills.filter(
    (skill) => skill.source === 'project' && !skill.builtin
  );

  return (
    <section
      className="rounded-xl border border-line bg-bg/60 p-4"
      data-global-skills-panel
      aria-label="Global skills and precedence"
    >
      <div className="flex flex-wrap items-start justify-between gap-2">
        <div className="flex items-start gap-2">
          <Globe2 className="mt-0.5 h-4 w-4 text-accent" aria-hidden="true" />
          <div>
            <h4 className="text-[13px] font-semibold text-ink">Global skills &amp; precedence</h4>
            <p className="mt-0.5 text-[12px] leading-5 text-muted">
              Project skills shadow same-slug global skills; promoting requires explicit approval.
            </p>
          </div>
        </div>
        <Badge tone="neutral">{skills.length} effective</Badge>
      </div>

      {error ? <p className="mt-2 text-[12px] text-err">{error}</p> : null}

      {projectSkills.length > 0 ? (
        <div className="mt-3 flex flex-wrap gap-2">
          {projectSkills.map((skill) => (
            <Button
              key={skill.id}
              variant="secondary"
              size="sm"
              disabled={busy || pendingId === skill.id}
              onClick={() => void propose(skill)}
              title={`Propose ${skill.name} for the user-global skill store`}
            >
              Promote {skill.name}
            </Button>
          ))}
        </div>
      ) : null}

      {promotions.length > 0 ? (
        <div className="mt-3 space-y-2" data-skill-promotions>
          <p className="text-[12px] font-medium text-ink">Pending promotions</p>
          {promotions.map((promotion) => (
            <div
              key={promotion.id}
              className="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-line px-3 py-2"
            >
              <div className="min-w-0">
                <p className="truncate text-[12.5px] font-medium text-ink">{promotion.name}</p>
                <p className="text-[11.5px] text-muted">
                  {promotion.description || 'No description'}
                </p>
              </div>
              <div className="flex gap-2">
                <Button
                  variant="primary"
                  size="sm"
                  disabled={busy || pendingId === promotion.id}
                  onClick={() => void resolve(promotion, true)}
                >
                  Approve
                </Button>
                <Button
                  variant="secondary"
                  size="sm"
                  disabled={busy || pendingId === promotion.id}
                  onClick={() => void resolve(promotion, false)}
                >
                  Reject
                </Button>
              </div>
            </div>
          ))}
        </div>
      ) : null}

      {conflicts.length > 0 ? (
        <div className="mt-3 space-y-1.5" data-skill-conflicts>
          {conflicts.map((conflict) => (
            <p
              key={`${conflict.slug}-${conflict.winnerId}-${conflict.shadowedId}`}
              className="flex items-center gap-1.5 text-[12px] text-warn"
            >
              <TriangleAlert className="h-3.5 w-3.5" aria-hidden="true" />
              <span>
                <code className="font-mono text-[11px]">{conflict.slug}</code>: project skill
                shadows global skill
              </span>
            </p>
          ))}
        </div>
      ) : null}

      <ul className="mt-3 space-y-1.5" data-effective-skills>
        {skills.map((skill) => (
          <li
            key={`${skill.source}-${skill.id}`}
            className="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-line/70 px-3 py-1.5"
          >
            <span className="min-w-0 truncate text-[12.5px] text-ink">
              {skill.name}
              {skill.shadows.length > 0 ? (
                <span className="ml-1 text-[11px] text-muted">
                  (shadows {skill.shadows.join(', ')})
                </span>
              ) : null}
            </span>
            <Badge tone={tone(skill.source)}>{skillSourceLabel(skill.source)}</Badge>
          </li>
        ))}
      </ul>
    </section>
  );
}
