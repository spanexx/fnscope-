import React from 'react';
import { CornerUpLeft, FileCode, Hash, ListOrdered, Play, Copy, Sparkles } from 'lucide-react';
import Badge from '../components/Badge';
import Button from '../components/Button';
import { useToast } from '../components/Toast';
import { useAssistantActions } from '../assistant';
import { isEntryPointCandidate, languageForPath } from '../lib/graph';
import type { InvocationVisual } from '../lib/invocation';
import type { FnRecord } from '../lib/types';
import { moduleLabel, signature } from './helpers';
import RunStatus from './RunStatus';

interface HeaderCardProps {
  fn: FnRecord;
  onInvoke: () => void;
  run?: InvocationVisual | null;
}

/** Story header: every badge, signature and count comes from the selected record. */
export default function HeaderCard({ fn, onInvoke, run }: HeaderCardProps) {
  const { push } = useToast();
  const assistant = useAssistantActions();
  const language = languageForPath(fn.filePath);
  const pure = fn.purity === 'pure';
  const entry = isEntryPointCandidate(fn);
  const callerCount = (fn.calledBy || []).length;
  const runPhase = run && run.fnId === fn.id ? run.phase : null;
  const runClass =
    runPhase === 'running' || runPhase === 'revealing'
      ? 'run-active'
      : runPhase === 'done'
        ? 'run-done'
        : runPhase === 'failed'
          ? 'run-failed'
          : '';

  async function copySignature() {
    try {
      await navigator.clipboard.writeText(signature(fn));
      push('Signature copied to clipboard', 'success');
    } catch {
      push('Clipboard is unavailable in this browser', 'error');
    }
  }

  return (
    <section
      className={`overflow-hidden rounded-xl border border-line bg-panel ${runClass}`}
      data-run-phase={runPhase ?? undefined}
    >
      <div className="p-3 lg:p-4">
        <div className="flex flex-wrap items-center gap-1.5">
          <Badge tone="neutral" title={fn.module}>
            {moduleLabel(fn.module)}
          </Badge>
          <Badge tone="neutral">{language}</Badge>
          <Badge tone={pure ? 'ok' : 'warn'}>{pure ? 'pure' : 'side-effect'}</Badge>
          {entry ? <Badge tone="accent">entry point</Badge> : null}
          <RunStatus run={run} fn={fn} className="ml-auto" />
        </div>
        <h1 className="mt-2 break-words font-mono text-[19px] leading-7 text-ink lg:text-[22px]">
          {signature(fn)}
        </h1>
        <p className="mt-1.5 max-w-[78ch] text-[14.5px] leading-6 text-muted">
          {fn.description || 'No description in the manifest.'}
        </p>
        <div className="mt-2 flex flex-wrap items-center gap-x-4 gap-y-1 font-mono text-[12px] text-muted">
          <span className="inline-flex items-center gap-1">
            <FileCode className="h-3 w-3" aria-hidden="true" />
            {fn.filePath}:{fn.line}
          </span>
          <span className="inline-flex items-center gap-1">
            <Hash className="h-3 w-3" aria-hidden="true" />
            {fn.id}
          </span>
          <span className="inline-flex items-center gap-1">
            <ListOrdered className="h-3 w-3" aria-hidden="true" />
            {fn.steps.length} steps
          </span>
          <span className="inline-flex items-center gap-1">
            <CornerUpLeft className="h-3 w-3" aria-hidden="true" />
            {callerCount} callers
          </span>
        </div>
        <div className="mt-3 flex flex-wrap gap-2">
          <Button variant="primary" onClick={onInvoke}>
            <Play className="h-3 w-3" aria-hidden="true" />
            Invoke
          </Button>
          <Button variant="secondary" onClick={copySignature}>
            <Copy className="h-3 w-3" aria-hidden="true" />
            Copy signature
          </Button>
          {assistant ? (
            <button
              type="button"
              aria-label="Ask AI about this function"
              title="Ask AI about this function"
              onClick={() =>
                assistant.mention(
                  `function-${fn.id}`,
                  `Function ${fn.name}`,
                  'the selected function'
                )
              }
              className="grid h-8 w-8 place-items-center rounded-md border border-line bg-panel text-muted transition-colors hover:border-accent/40 hover:bg-accent/10 hover:text-accent focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
            >
              <Sparkles className="h-3.5 w-3.5" aria-hidden="true" />
            </button>
          ) : null}
        </div>
      </div>
    </section>
  );
}
