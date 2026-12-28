import React from 'react';
import { FileCode, Route } from 'lucide-react';
import Badge from '../components/Badge';
import CodeBlock from '../components/CodeBlock';
import { indexFunctions, languageForPath } from '../graph/graph';
import { resolveSelection } from '../state/selection';
import { signature } from './helpers';
import InspectSwitcher from './InspectSwitcher';
import RunStatus from './RunStatus';
import { SplitDraftPane, SplitSchemaPane, SplitScopePane } from './SplitSelection';
import { CompactStepList } from './StepList';
import type { CanvasViewProps } from './props';

/** Split canvas: function source + story, schema/draft detail, or a scope explorer. */
export default function SplitView(props: CanvasViewProps) {
  const resolved = resolveSelection(
    { fn: props.fn, schemas: props.schemas, drafts: props.drafts },
    props.selection
  );
  if (resolved.kind === 'schema' && resolved.schema) {
    return <SplitSchemaPane {...props} schema={resolved.schema} />;
  }
  if (resolved.kind === 'draft' && resolved.draft) {
    return <SplitDraftPane {...props} draft={resolved.draft} />;
  }
  if (resolved.kind === 'scope') return <SplitScopePane {...props} />;

  const { graph, fn, onSelect, run } = props;
  if (!fn) return null;
  const index = indexFunctions(graph);
  const language = languageForPath(fn.filePath);

  return (
    <div className="ws-canvas-frame">
      <div className="flex flex-wrap items-end justify-between gap-2">
        <div>
          <div className="flex items-center gap-2">
            <span className="text-[12px] font-semibold uppercase tracking-[0.14em] text-muted">
              Split &middot; source + story
            </span>
            <Badge tone="neutral">{language}</Badge>
            <InspectSwitcher {...props} />
            <RunStatus run={run} fn={fn} />
          </div>
          <div className="mt-1 break-words font-mono text-[18px] text-ink">{signature(fn)}</div>
        </div>
        <span className="font-mono text-[11.5px] text-muted">
          {fn.filePath}:{fn.line}
        </span>
      </div>

      <div className="mt-3 grid gap-3 lg:grid-cols-2">
        <section className="overflow-hidden rounded-xl border border-line bg-surface">
          <div className="flex items-center gap-2 border-b border-line px-3 py-2">
            <FileCode className="h-3.5 w-3.5 text-info" aria-hidden="true" />
            <span className="text-[13px] text-ink">Source</span>
            <span className="ml-auto font-mono text-[11px] text-faint">{fn.filePath}</span>
          </div>
          {fn.sourceCode ? (
            <div className="max-h-[70vh] overflow-auto">
              <CodeBlock code={fn.sourceCode} language={language} />
            </div>
          ) : (
            <div className="p-8 text-center">
              <p className="text-[13px] text-muted">The manifest has no sourceCode for this function.</p>
              <p className="mt-1 font-mono text-[11.5px] text-faint">
                {fn.filePath}:{fn.line}
              </p>
            </div>
          )}
        </section>

        <section className="rounded-xl border border-line bg-panel">
          <div className="flex items-center gap-2 border-b border-line px-3 py-2">
            <Route className="h-3.5 w-3.5 text-accent" aria-hidden="true" />
            <span className="text-[13px] text-ink">Execution story</span>
            <span className="ml-auto font-mono text-[11px] text-faint">{fn.steps.length} steps</span>
          </div>
          <div className="p-3">
            <CompactStepList fn={fn} index={index} onSelect={onSelect} run={run} />
          </div>
        </section>
      </div>
    </div>
  );
}
