import React from 'react';
import { indexFunctions } from '../graph/graph';
import { resolveSelection } from '../state/selection';
import { changeBadgeLabel, changeBadgeTone, changeSourceLabel } from '../blueprints/changeFeed';
import type { ChangeMark } from '../blueprints/changeFeed';
import { CHANGE_TONE_CLASS } from '../components/ChangeDiffPopover';
import HeaderCard from './HeaderCard';
import InspectSwitcher from './InspectSwitcher';
import { InputsSection, OutputsSection, TriggeredBySection } from './Panels';
import { StepList } from './StepList';
import { SchemaStory, ScopeStory } from './StorySelection';
import DraftStory from './drafts/DraftStory';
import type { TypeLinkTarget } from '../types/typeLinks';
import type { CanvasViewProps } from './props';

/** Live change marks threaded from App; optional so Story keeps working standalone. */
interface ChangeFeedProps {
  changes?: Map<string, ChangeMark>;
}

/** Story canvas: function narrative, schema lifecycle, draft story, or scope overview. */
export default function StoryView(props: CanvasViewProps & ChangeFeedProps) {
  const { graph, fn, onCaller, onCallee, onInvoke, run } = props;
  const resolved = resolveSelection(
    { fn, schemas: props.schemas, drafts: props.drafts },
    props.selection
  );
  if (resolved.kind === 'schema' && resolved.schema) {
    return <SchemaStory {...props} schema={resolved.schema} />;
  }
  if (resolved.kind === 'draft' && resolved.draft) {
    return <DraftStory {...props} draft={resolved.draft} />;
  }
  if (resolved.kind === 'scope') return <ScopeStory {...props} />;
  if (!fn) return null;
  const change = props.changes?.get(fn.id);
  const index = indexFunctions(graph);
  const openType = (target: TypeLinkTarget) => {
    if (target.kind === 'schema') props.onOpenSchema(target.id);
    else props.onOpenDraft(target.id);
  };

  return (
    <div className="ws-canvas-frame">
      <div className="mb-2 flex flex-wrap items-center gap-2">
        <InspectSwitcher {...props} />
      </div>
      <div className="ws-story">
        <div className="ws-story-main">
          {change ? <ChangeStrip mark={change} /> : null}
          <HeaderCard fn={fn} scope={props.scope} onInvoke={onInvoke} run={run} />
          <section className="overflow-hidden rounded-xl border border-line bg-panel">
            <StepList
              fn={fn}
              index={index}
              onCallee={onCallee}
              run={run}
              changedStepIds={change ? new Set(change.changedStepIds ?? []) : undefined}
            />
          </section>
          <section className="overflow-hidden rounded-xl border border-line bg-panel">
            <OutputsSection
              fn={fn}
              schemas={props.schemas}
              drafts={props.drafts}
              onOpenType={openType}
            />
          </section>
        </div>

        <aside className="ws-story-rail" aria-label="Function context">
          <section className="overflow-hidden rounded-xl border border-line bg-panel">
            <TriggeredBySection fn={fn} index={index} onCaller={onCaller} />
          </section>
          <section className="overflow-hidden rounded-xl border border-line bg-panel">
            <InputsSection
              fn={fn}
              schemas={props.schemas}
              drafts={props.drafts}
              onOpenType={openType}
            />
          </section>
        </aside>
      </div>
    </div>
  );
}

/**
 * Compact live-sync strip above the story header. HeaderCard is shared with other
 * views, so the change badge lives here instead of inside it.
 */
function ChangeStrip({ mark }: { mark: ChangeMark }) {
  return (
    <div
      data-change-strip
      data-change-kind={mark.kind}
      className={`flex flex-wrap items-center gap-2 rounded-xl border px-3 py-2 font-mono text-[11.5px] ${
        CHANGE_TONE_CLASS[changeBadgeTone(mark)]
      }`}
    >
      <span className="font-semibold">{changeBadgeLabel(mark)}</span>
      <span className="uppercase tracking-[0.1em] opacity-80">{mark.kind}</span>
      <span className="opacity-80">{changeSourceLabel(mark.source)}</span>
      <span className="ml-auto opacity-80">r{mark.revision}</span>
    </div>
  );
}
