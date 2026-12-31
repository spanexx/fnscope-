import React from 'react';
import { ChevronRight } from 'lucide-react';
import type { ScopeEventStep } from './agentEvents';

function record(value: unknown): Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value)
    ? (value as Record<string, unknown>)
    : {};
}

function text(value: unknown): string {
  return typeof value === 'string' ? value : '';
}

/** Code Mode run card: exposes the actual script, nested calls and return value. */
export default function CodeRunCard({
  step,
  parsed,
}: {
  step: ScopeEventStep;
  parsed: Record<string, unknown>;
}) {
  const calls = Array.isArray(parsed.calls) ? parsed.calls : [];
  const callsTotal =
    typeof parsed.callsTotal === 'number' ? parsed.callsTotal : calls.length;
  const elapsed =
    typeof parsed.elapsedMs === 'number'
      ? parsed.elapsedMs
      : typeof step.durationMs === 'number'
        ? step.durationMs
        : 0;
  const error = record(parsed.error);
  const errorMessage = text(error.message);
  const stdout = text(parsed.stdout);
  const result = parsed.result;
  const resultText =
    result !== undefined && result !== null ? JSON.stringify(result, null, 2) : '';
  const failed = step.state === 'failed' || Boolean(errorMessage);
  const summary = failed
    ? errorMessage || 'failed'
    : `${callsTotal} call${callsTotal === 1 ? '' : 's'} · ${Math.round(elapsed)}ms`;
  return (
    <li
      data-orchestrator-card="code.run"
      data-code-run-card
      data-event-state={step.state}
      className="my-1 rounded-lg border border-line/80 bg-panel/60 px-2 py-1.5"
    >
      <details data-code-run-details className="group">
        <summary className="flex cursor-pointer list-none select-none items-start gap-1.5 [&::-webkit-details-marker]:hidden">
          <ChevronRight
            className="mt-0.5 h-3 w-3 shrink-0 text-faint transition-transform group-open:rotate-90"
            aria-hidden="true"
          />
          <span className="mt-0.5 shrink-0 font-mono text-[10px] text-accent">JS</span>
          <span className="min-w-0 flex-1">
            <span className="block text-[12px] font-medium text-ink">Code run</span>
            <span
              data-code-run-summary
              className={`block font-mono text-[10px] ${failed ? 'text-err' : 'text-faint'}`}
            >
              {summary}
              {step.detail && !failed ? ` · ${step.detail}` : ''}
            </span>
          </span>
        </summary>
        <div className="mt-1.5 space-y-1.5">
          <section>
            <div className="mb-0.5 font-mono text-[9.5px] uppercase tracking-[0.08em] text-faint">
              Input · script
            </div>
            <pre
              data-code-run-input
              className="max-h-44 overflow-auto overscroll-contain whitespace-pre-wrap break-words border-l border-line/70 pl-2 font-mono text-[10.5px] leading-4 text-muted"
            >
              {step.input || '(script not captured)'}
            </pre>
          </section>
          {calls.length ? (
            <section>
              <div className="mb-0.5 font-mono text-[9.5px] uppercase tracking-[0.08em] text-faint">
                Calls · {calls.length}
              </div>
              <ul data-code-run-calls className="space-y-0.5 pl-2 font-mono text-[10.5px] leading-4">
                {calls.slice(0, 12).map((entry, index) => {
                  const call = record(entry);
                  const ok = call.ok !== false;
                  return (
                    <li key={index} className="flex min-w-0 items-baseline gap-1.5">
                      <span className={ok ? 'text-ok' : 'text-err'}>{ok ? 'ok' : 'err'}</span>
                      <span className="shrink-0 text-ink">{text(call.tool) || 'tool'}</span>
                      <span className="min-w-0 flex-1 truncate text-muted">
                        {text(call.summary)}
                      </span>
                    </li>
                  );
                })}
              </ul>
            </section>
          ) : null}
          <section>
            <div className="mb-0.5 font-mono text-[9.5px] uppercase tracking-[0.08em] text-faint">
              Output · result
            </div>
            <pre
              data-code-run-result
              className={`max-h-44 overflow-auto overscroll-contain whitespace-pre-wrap break-words border-l pl-2 font-mono text-[10.5px] leading-4 ${
                failed ? 'border-err/70 text-err' : 'border-line/70 text-muted'
              }`}
            >
              {resultText || (failed ? errorMessage : '(no return value)')}
            </pre>
          </section>
          {stdout ? (
            <section>
              <div className="mb-0.5 font-mono text-[9.5px] uppercase tracking-[0.08em] text-faint">
                Logs
              </div>
              <pre className="max-h-32 overflow-auto overscroll-contain whitespace-pre-wrap break-words border-l border-line/70 pl-2 font-mono text-[10.5px] leading-4 text-muted">
                {stdout}
              </pre>
            </section>
          ) : null}
          {step.output ? (
            <details className="text-[10px] text-faint">
              <summary className="cursor-pointer select-none">Raw JSON</summary>
              <pre className="mt-1 max-h-40 overflow-auto overscroll-contain whitespace-pre-wrap break-words font-mono text-[10px] leading-4">
                {step.output}
              </pre>
            </details>
          ) : null}
        </div>
      </details>
    </li>
  );
}
