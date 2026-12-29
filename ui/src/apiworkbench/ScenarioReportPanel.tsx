import React, { useState } from 'react';
import { CheckCircle2, CircleAlert, Copy, PlayCircle } from 'lucide-react';
import type { ApiScenario, ScenarioReport, ScenarioStep } from './types';
import VariablesPanel from './VariablesPanel';
import { EmptyHint, MethodBadge, formatMs, formatNumber } from './ui';

interface Props {
  report: ScenarioReport | null;
  scenario: ApiScenario | null;
  baseUrl: string;
  running: boolean;
  selectedStepId: string;
  variables: Record<string, string>;
  onVariablesChange: (next: Record<string, string>) => void;
  onSelectStep: (id: string) => void;
}

const TABS = ['Report', 'Variables', 'Curl'] as const;
type Tab = (typeof TABS)[number];

function buildStepCurl(step: ScenarioStep, baseUrl: string): string {
  const url = step.path.startsWith('http')
    ? step.path
    : `${baseUrl.replace(/\/$/, '')}/${step.path.replace(/^\//, '')}`;
  const parts = [`curl -X ${step.method.toUpperCase()} '${url}'`];
  for (const header of step.headers) {
    if (header.enabled && header.key.trim()) parts.push(`-H '${header.key}: ${header.value}'`);
  }
  if (step.body.trim()) parts.push(`-d '${step.body.replace(/'/g, "'\\''")}'`);
  return parts.join(' \\\n  ');
}

function stepStatusTone(state: string, status: number | null): string {
  if (state === 'failed') return 'text-err';
  if (state === 'skipped') return 'text-faint';
  if (status !== null && status >= 400) return 'text-err';
  return 'text-ok';
}

/** Right-hand report: pass/fail verdict, summary tiles, per-step outcomes and variables. */
export default function ScenarioReportPanel({
  report,
  scenario,
  baseUrl,
  running,
  selectedStepId,
  variables,
  onVariablesChange,
  onSelectStep,
}: Props) {
  const [tab, setTab] = useState<Tab>('Report');
  const [copied, setCopied] = useState(false);
  const totalAssertions = report ? report.assertionsPassed + report.assertionsFailed : 0;
  const captureCount = report
    ? report.steps.reduce((sum, step) => sum + Object.keys(step.captures).length, 0)
    : 0;
  const selectedStep =
    scenario?.steps.find((step) => step.id === selectedStepId) ?? scenario?.steps[0] ?? null;
  const failedStep = report?.steps.find((step) => step.state === 'failed') ?? null;
  const curl = selectedStep ? buildStepCurl(selectedStep, baseUrl || '{{baseUrl}}') : '';

  return (
    <aside className="flex min-h-0 flex-col border-l border-line bg-surface" data-scenario-report>
      <div className="flex shrink-0 flex-wrap items-center gap-2 px-3 pt-3">
        {running ? (
          <span className="inline-flex items-center rounded-full border border-accent/40 bg-accent/15 px-2.5 py-1 text-[11.5px] font-semibold text-accent">
            Running…
          </span>
        ) : report ? (
          <>
            <span
              className={`inline-flex items-center rounded-full border px-2.5 py-1 text-[11.5px] font-semibold ${
                report.ok ? 'border-ok/40 bg-ok/15 text-ok' : 'border-err/40 bg-err/15 text-err'
              }`}
              data-report-verdict
            >
              {report.ok ? 'PASS' : 'FAIL'} {report.passedSteps}/{report.totalSteps}
            </span>
            <span className="inline-flex items-center rounded-full border border-line bg-panel px-2 py-0.5 font-mono text-[10.5px] text-muted">
              {formatMs(report.durationMs)}
            </span>
          </>
        ) : (
          <span className="text-[12px] text-faint">No run yet</span>
        )}
      </div>
      <div className="mt-2 flex shrink-0 items-center gap-4 border-b border-line px-3">
        {TABS.map((item) => (
          <button
            key={item}
            type="button"
            onClick={() => setTab(item)}
            className={`-mb-px border-b-2 py-2 text-[12px] transition-colors ${
              tab === item ? 'border-accent font-semibold text-ink' : 'border-transparent text-muted hover:text-ink'
            }`}
          >
            {item}
          </button>
        ))}
      </div>
      <div className="min-h-0 flex-1 overflow-y-auto p-3">
        {tab === 'Report' ? (
          report ? (
            <div className="flex flex-col gap-3">
              <div className="grid grid-cols-3 gap-2">
                {[
                  { value: formatNumber(report.totalSteps), label: 'requests' },
                  { value: `${report.assertionsPassed}/${totalAssertions}`, label: 'assertions' },
                  { value: formatNumber(captureCount), label: 'captures' },
                ].map((tile) => (
                  <div key={tile.label} className="rounded-lg border border-line bg-bg px-2 py-3 text-center">
                    <p className="font-serif text-[20px] font-semibold leading-none text-ink">{tile.value}</p>
                    <p className="mt-1 text-[10.5px] text-faint">{tile.label}</p>
                  </div>
                ))}
              </div>
              <div className="flex flex-col gap-1.5" data-report-steps>
                {report.steps.map((step) => (
                  <button
                    key={step.id}
                    type="button"
                    onClick={() => onSelectStep(step.id)}
                    className={`flex items-center gap-2 rounded-md border px-2.5 py-2 text-left transition-colors ${
                      step.id === selectedStepId ? 'border-accent/40 bg-accent/[0.06]' : 'border-line bg-bg hover:bg-raised'
                    }`}
                  >
                    <MethodBadge method={step.method} tone={step.state === 'failed' ? 'failed' : step.state === 'skipped' ? 'skipped' : 'normal'} />
                    <span className="min-w-0 flex-1 truncate font-mono text-[11.5px] text-ink">{step.path}</span>
                    <span className={`shrink-0 font-mono text-[10.5px] ${stepStatusTone(step.state, step.status)}`}>
                      {step.state === 'skipped'
                        ? '— skipped'
                        : step.state === 'failed'
                          ? `${step.status ?? 'ERR'} · ${formatMs(step.durationMs)}`
                          : `${formatMs(step.durationMs)} ✓`}
                    </span>
                  </button>
                ))}
              </div>
              {!report.ok && failedStep ? (
                <div className="rounded-lg border border-err/40 bg-err/10 p-3 text-[11.5px] leading-5 text-err" data-report-failure>
                  <p className="flex items-center gap-1.5 font-semibold">
                    <CircleAlert className="h-3.5 w-3.5" aria-hidden="true" />
                    Failed at step {report.steps.findIndex((step) => step.id === failedStep.id) + 1}: {failedStep.error}
                  </p>
                  {failedStep.response?.body ? (
                    <p className="mt-1 break-words font-mono text-[10.5px] text-err/90">
                      {failedStep.response.body.slice(0, 300)}
                    </p>
                  ) : null}
                  <button
                    type="button"
                    className="mt-2 inline-flex items-center gap-1 rounded border border-err/40 px-2 py-0.5 text-[10.5px] font-medium hover:bg-err/10"
                    onClick={() => onSelectStep(failedStep.id)}
                  >
                    <PlayCircle className="h-3 w-3" aria-hidden="true" /> Open failing step
                  </button>
                </div>
              ) : null}
            </div>
          ) : (
            <EmptyHint>
              {running ? 'Running every step against the target…' : 'Run all or run one step to populate this report.'}
            </EmptyHint>
          )
        ) : null}
        {tab === 'Variables' ? (
          <div className="flex flex-col gap-3">
            {report && Object.keys(report.variables).filter((key) => key !== 'baseUrl').length > 0 ? (
              <table className="w-full border-collapse text-[11.5px]">
                <tbody>
                  {Object.entries(report.variables)
                    .filter(([key]) => key !== 'baseUrl')
                    .map(([key, value]) => (
                      <tr key={key} className="border-b border-line/60 align-top">
                        <td className="w-[45%] py-1.5 pr-3 font-mono text-muted">{key}</td>
                        <td className="break-all py-1.5 font-mono text-ink">{value}</td>
                      </tr>
                    ))}
                </tbody>
              </table>
            ) : (
              <EmptyHint>Captured variables appear here after a run.</EmptyHint>
            )}
            <div className="border-t border-line pt-3">
              <VariablesPanel baseUrl={baseUrl} variables={variables} onChange={onVariablesChange} />
            </div>
          </div>
        ) : null}
        {tab === 'Curl' ? (
          selectedStep ? (
            <div className="relative">
              <button
                type="button"
                className="absolute right-2 top-2 inline-flex items-center gap-1 rounded border border-line bg-panel px-1.5 py-0.5 text-[10px] text-muted hover:text-ink"
                onClick={() => {
                  void navigator.clipboard?.writeText(curl);
                  setCopied(true);
                  window.setTimeout(() => setCopied(false), 1200);
                }}
              >
                {copied ? <CheckCircle2 className="h-3 w-3" /> : <Copy className="h-3 w-3" />}
                {copied ? 'Copied' : 'Copy'}
              </button>
              <pre className="overflow-x-auto rounded-md border border-line bg-bg p-3 font-mono text-[11px] leading-5 text-ink">{curl}</pre>
              <p className="mt-2 text-[11px] text-faint">
                Variables in the path and body are sent verbatim; fnscope resolves them at run time.
              </p>
            </div>
          ) : (
            <EmptyHint>Select a step to see its request.</EmptyHint>
          )
        ) : null}
      </div>
    </aside>
  );
}
