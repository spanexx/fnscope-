import React, { useState } from 'react';
import { CheckCircle2, Copy, Crosshair } from 'lucide-react';
import type { ApiScenario, HttpOutcome, ScenarioReport, ScenarioStep } from './types';
import ResponseView from './ResponseView';
import VariablesPanel from './VariablesPanel';
import { EmptyHint, IconAction, MethodBadge, formatMs, formatNumber } from './ui';

interface Props {
  report: ScenarioReport | null;
  scenario: ApiScenario | null;
  baseUrl: string;
  running: boolean;
  selectedStepId: string;
  stepOutcome: HttpOutcome | null;
  variables: Record<string, string>;
  onVariablesChange: (next: Record<string, string>) => void;
  onSelectStep: (id: string) => void;
  resizeHandle?: React.ReactNode;
}

const TABS = ['Report', 'Response', 'Variables', 'Curl'] as const;
type Tab = (typeof TABS)[number];

function buildStepCurl(step: ScenarioStep, baseUrl: string): string {
  const url = step.path.startsWith('http') ? step.path : `${baseUrl.replace(/\/$/, '')}/${step.path.replace(/^\//, '')}`;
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

/** Right-hand report: pass/fail verdict, step response tab, variables and curl. */
export default function ScenarioReportPanel({
  report, scenario, baseUrl, running, selectedStepId, stepOutcome, variables, onVariablesChange, onSelectStep, resizeHandle,
}: Props) {
  const [tab, setTab] = useState<Tab>('Report');
  const [copied, setCopied] = useState(false);
  const [copiedCli, setCopiedCli] = useState(false);
  const totalAssertions = report ? report.assertionsPassed + report.assertionsFailed : 0;
  const captureCount = report ? report.steps.reduce((sum, step) => sum + Object.keys(step.captures).length, 0) : 0;
  const selectedStep = scenario?.steps.find((step) => step.id === selectedStepId) ?? scenario?.steps[0] ?? null;
  const failedStep = report?.steps.find((step) => step.state === 'failed') ?? null;
  const selectedReportStep = report?.steps.find((step) => step.id === selectedStepId) ?? null;
  const responseForStep = stepOutcome ?? selectedReportStep?.response ?? null;
  const curl = selectedStep ? buildStepCurl(selectedStep, baseUrl || '{{baseUrl}}') : '';
  const cliCommand = scenario ? `fnscope scenario run ${scenario.name.toLowerCase().replace(/[^a-z0-9]+/g, '-').replace(/^-+|-+$/g, '') || 'scenario'}` : '';

  return (
    <aside className="api-pane relative flex min-h-0 flex-col border-l border-line/60" data-scenario-report>
      {resizeHandle}
      <div className="flex shrink-0 flex-wrap items-center gap-2 px-3 pt-3">
        {running ? (
          <span className="api-pill inline-flex items-center gap-2 px-3 py-1 text-[11.5px] font-semibold text-accent">
            <span className="h-2 w-2 animate-pulse rounded-full bg-accent" aria-hidden="true" />
            Running…
          </span>
        ) : report ? (
          <>
            <span className={`api-pop inline-flex items-center rounded-full border px-3 py-1 text-[11.5px] font-semibold ${report.ok ? 'border-ok/40 bg-ok/15 text-ok' : 'border-err/40 bg-err/15 text-err'}`} data-report-verdict>
              {report.ok ? 'PASS' : 'FAIL'} {report.passedSteps}/{report.totalSteps}
            </span>
            <span className="api-pill inline-flex items-center px-2.5 py-1 font-mono text-[10.5px] text-muted">{formatMs(report.durationMs)}</span>
          </>
        ) : (
          <span className="text-[12px] text-faint">No run yet</span>
        )}
      </div>
      <div className="mt-1 flex shrink-0 items-center gap-4 border-b border-line px-3">
        {TABS.map((item) => (
          <button
            key={item}
            type="button"
            onClick={() => setTab(item)}
            data-report-tab={item.toLowerCase()}
            className="api-tab api-tab-text"
            data-active={tab === item ? 'true' : 'false'}
          >
            {item}
            {item === 'Response' && responseForStep ? <span className="ml-1.5 inline-block h-1.5 w-1.5 rounded-full bg-accent align-middle" /> : null}
          </button>
        ))}
      </div>
      <div className="min-h-0 flex-1 overflow-y-auto p-3">
        {tab === 'Report' ? (
          report ? (
            <div className="api-enter flex flex-col gap-2.5">
              <div className="grid grid-cols-3 gap-2">
                {[
                  { value: formatNumber(report.totalSteps), label: 'requests' },
                  { value: `${report.assertionsPassed}/${totalAssertions}`, label: 'assertions' },
                  { value: formatNumber(captureCount), label: 'captures' },
                ].map((tile, index) => (
                  <div key={tile.label} className={`api-pop px-2 py-2.5 text-center ${report.ok ? 'api-stat' : 'api-stat api-stat-bad'}`} style={{ animationDelay: `${index * 60}ms` }}>
                    <p className={`text-[20px] font-semibold leading-none tracking-[-0.02em] ${report.ok ? 'text-ink' : 'text-err'}`}>{tile.value}</p>
                    <p className={`mt-1.5 text-[10.5px] ${report.ok ? 'text-muted' : 'text-err/75'}`}>{tile.label}</p>
                  </div>
                ))}
              </div>
              <div className="flex flex-col gap-1.5" data-report-steps>
                {report.steps.map((step, index) => (
                  <button
                    key={step.id}
                    type="button"
                    onClick={() => onSelectStep(step.id)}
                    className={`api-enter flex items-center gap-2 rounded-[8px] border px-2.5 py-1.5 text-left transition-colors ${
                      step.state === 'failed'
                        ? 'border-err/30 bg-err/[0.045]'
                        : step.id === selectedStepId
                          ? 'border-line-strong bg-panel'
                          : 'border-line bg-panel hover:border-line-strong'
                    } ${step.state === 'skipped' ? 'opacity-60' : ''}`}
                    style={{ animationDelay: `${90 + index * 50}ms` }}
                  >
                    <MethodBadge method={step.method} tone={step.state === 'failed' ? 'failed' : step.state === 'skipped' ? 'skipped' : 'normal'} />
                    <span className="min-w-0 flex-1 truncate font-mono text-[11.5px] text-ink">{step.path}</span>
                    <span className={`shrink-0 font-mono text-[10.5px] ${stepStatusTone(step.state, step.status)}`}>
                      {step.state === 'skipped' ? '— skipped' : step.state === 'failed' ? `${formatMs(step.durationMs)} ✕` : `${formatMs(step.durationMs)} ✓`}
                    </span>
                  </button>
                ))}
              </div>
              {!report.ok && failedStep ? (
                <div className="api-result-in rounded-[10px] border border-err/25 bg-err/[0.055] p-3.5 text-[12px] leading-5 text-err" data-report-failure>
                  <p className="font-medium">
                    Assertion failed at step {report.steps.findIndex((step) => step.id === failedStep.id) + 1}: {failedStep.error}
                  </p>
                  {failedStep.response?.body ? <p className="mt-1 break-words font-mono text-[11px] text-err/85">{failedStep.response.body.slice(0, 300)}</p> : null}
                  <button
                    type="button"
                    aria-label="Open failing step"
                    title="Open failing step"
                    className="mt-2 inline-flex items-center gap-1.5 text-[12px] font-medium text-accent hover:underline"
                    onClick={() => onSelectStep(failedStep.id)}
                  >
                    <Crosshair className="h-3.5 w-3.5" aria-hidden="true" />
                    Open failing step →
                  </button>
                </div>
              ) : null}
              {report ? (
                <div className="mt-1 flex flex-col gap-1.5" data-report-cli>
                  <p className="api-label">CI command</p>
                  <div className="relative">
                    <div className="api-cli flex items-center justify-between gap-2 px-3 py-2 font-mono text-[11px] text-ink">
                      <span className="truncate">{cliCommand}</span>
                      <IconAction
                        label={copiedCli ? 'Copied CI command' : 'Copy CI command'}
                        size="sm"
                        variant="ghost"
                        onClick={() => {
                          void navigator.clipboard?.writeText(cliCommand);
                          setCopiedCli(true);
                          window.setTimeout(() => setCopiedCli(false), 1200);
                        }}
                      >
                        {copiedCli ? <CheckCircle2 className="h-3.5 w-3.5 text-ok" aria-hidden="true" /> : <Copy className="h-3.5 w-3.5" aria-hidden="true" />}
                      </IconAction>
                    </div>
                  </div>
                </div>
              ) : null}
            </div>
          ) : (
            <EmptyHint>{running ? 'Running every step against the target…' : 'Run all or run one step to populate this report.'}</EmptyHint>
          )
        ) : null}
        {tab === 'Response' ? (
          selectedStep ? (
            responseForStep ? (
              <ResponseView outcome={responseForStep} requestSpec={selectedStep} compact />
            ) : (
              <EmptyHint>Run this step (or Run all) to see its response here.</EmptyHint>
            )
          ) : <EmptyHint>Select a step to see its response.</EmptyHint>
        ) : null}
        {tab === 'Variables' ? (
          <div className="flex flex-col gap-3">
            {report && Object.keys(report.variables).filter((key) => key !== 'baseUrl').length > 0 ? (
              <table className="w-full border-collapse text-[11.5px]">
                <tbody>
                  {Object.entries(report.variables).filter(([key]) => key !== 'baseUrl').map(([key, value]) => (
                    <tr key={key} className="border-b border-line/40 align-top">
                      <td className="w-[45%] py-2 pr-3 font-mono text-muted">{key}</td>
                      <td className="break-all py-2 font-mono text-ink">{value}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            ) : <EmptyHint>Captured variables appear here after a run.</EmptyHint>}
            <div className="border-t border-line/50 pt-3">
              <VariablesPanel baseUrl={baseUrl} variables={variables} onChange={onVariablesChange} />
            </div>
          </div>
        ) : null}
        {tab === 'Curl' ? (
          selectedStep ? (
            <div className="relative">
              <div className="absolute right-2 top-2">
                <IconAction
                  label={copied ? 'Copied curl' : 'Copy curl'}
                  size="sm"
                  variant="ghost"
                  onClick={() => {
                    void navigator.clipboard?.writeText(curl);
                    setCopied(true);
                    window.setTimeout(() => setCopied(false), 1200);
                  }}
                >
                  {copied ? <CheckCircle2 className="h-3.5 w-3.5 text-ok" aria-hidden="true" /> : <Copy className="h-3.5 w-3.5" aria-hidden="true" />}
                </IconAction>
              </div>
              <pre className="api-code overflow-x-auto p-3 font-mono text-[11px] leading-5 text-ink">{curl}</pre>
            </div>
          ) : <EmptyHint>Select a step to see its request.</EmptyHint>
        ) : null}
      </div>
    </aside>
  );
}
