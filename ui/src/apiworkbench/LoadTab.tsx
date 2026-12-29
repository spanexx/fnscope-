import React, { useEffect, useState } from 'react';
import { Activity, Gauge, Play, ShieldAlert } from 'lucide-react';
import type {
  ApiEndpoint,
  ApiRequestSpec,
  AuthProfile,
  LoadPayload,
  LoadReport,
} from './types';
import { HTTP_METHODS } from './types';
import { EmptyHint, MethodBadge, accentButtonClass, buttonClass, formatMs, formatNumber, inputClass } from './ui';

interface Props {
  endpoints: ApiEndpoint[];
  authProfiles: AuthProfile[];
  variables: Record<string, string>;
  baseUrl: string;
  onRunLoad: (payload: LoadPayload) => Promise<LoadReport>;
}

const VERDICT_TONES: Record<string, string> = {
  healthy: 'border-ok/45 bg-ok/15 text-ok',
  degraded: 'border-warn/45 bg-warn/15 text-warn',
  unhealthy: 'border-err/45 bg-err/15 text-err',
  unstable: 'border-err/60 bg-err/20 text-err',
};

/** Load simulation: one request per simulated user, capped in-flight workers, server impact report. */
export default function LoadTab({ endpoints, authProfiles, variables, baseUrl, onRunLoad }: Props) {
  const [endpointId, setEndpointId] = useState(endpoints[0]?.id ?? '');
  const [request, setRequest] = useState<ApiRequestSpec>({
    method: endpoints[0]?.method ?? 'GET',
    path: endpoints[0]?.path ?? '/',
    headers: endpoints[0]?.headers ?? [],
    body: endpoints[0]?.body ?? '',
    authProfileId: endpoints[0]?.authProfileId ?? null,
  });
  const [users, setUsers] = useState('1000');
  const [concurrency, setConcurrency] = useState('32');
  const [durationMs, setDurationMs] = useState('0');
  const [rampMs, setRampMs] = useState('0');
  const [running, setRunning] = useState(false);
  const [report, setReport] = useState<LoadReport | null>(null);
  const [error, setError] = useState<string | null>(null);

  const applyEndpoint = (endpoint: ApiEndpoint) => {
    setEndpointId(endpoint.id);
    setRequest({
      method: endpoint.method,
      path: endpoint.path,
      headers: endpoint.headers ?? [],
      body: endpoint.body ?? '',
      authProfileId: endpoint.authProfileId ?? null,
    });
  };

  useEffect(() => {
    if (!endpointId && endpoints.length > 0) applyEndpoint(endpoints[0]);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [endpoints]);

  const selectedAuth = authProfiles.find((profile) => profile.id === request.authProfileId);

  const run = async () => {
    setRunning(true);
    setError(null);
    setReport(null);
    try {
      const payload: LoadPayload = {
        baseUrl,
        variables,
        request,
        virtualUsers: Math.max(1, Math.floor(Number(users) || 1)),
        concurrency: Math.max(1, Math.floor(Number(concurrency) || 1)),
        durationMs: Math.max(0, Math.floor(Number(durationMs) || 0)),
        rampMs: Math.max(0, Math.floor(Number(rampMs) || 0)),
      };
      const result = await onRunLoad(payload);
      setReport(result);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setRunning(false);
    }
  };

  const maxBucket = report ? Math.max(1, ...report.buckets.map((bucket) => bucket.requests)) : 1;

  return (
    <div className="grid min-h-0 flex-1 grid-cols-[360px_minmax(0,1fr)]" data-load-tab>
      <aside className="flex min-h-0 flex-col gap-3 overflow-y-auto border-r border-line bg-bg p-4">
        <div className="flex items-center gap-2">
          <Gauge className="h-4 w-4 text-accent" aria-hidden="true" />
          <h2 className="text-[13px] font-semibold text-ink">Load simulation</h2>
        </div>
        <p className="text-[11.5px] leading-5 text-muted">
          Every simulated user sends one HTTP request. In-flight workers cap real concurrency; run up to
          5,000,000 users with an optional duration cap to watch how the target server holds up.
        </p>
        <label className="flex flex-col gap-1 text-[11px] text-muted">
          Target endpoint
          <select
            className={inputClass}
            value={endpointId}
            onChange={(event) => {
              const endpoint = endpoints.find((item) => item.id === event.target.value);
              if (endpoint) applyEndpoint(endpoint);
              else setEndpointId('');
            }}
            data-load-endpoint
          >
            {endpoints.length === 0 ? <option value="">Manual request</option> : null}
            {endpoints.map((endpoint) => (
              <option key={endpoint.id} value={endpoint.id}>
                {endpoint.method} {endpoint.path}
              </option>
            ))}
          </select>
        </label>
        <div className="grid grid-cols-[92px_minmax(0,1fr)] gap-2">
          <select
            className={`${inputClass} font-mono text-[11px] font-bold`}
            value={request.method}
            onChange={(event) => setRequest({ ...request, method: event.target.value })}
            aria-label="Load method"
          >
            {HTTP_METHODS.map((method) => (
              <option key={method} value={method}>
                {method}
              </option>
            ))}
          </select>
          <input
            className={`${inputClass} font-mono`}
            value={request.path}
            onChange={(event) => setRequest({ ...request, path: event.target.value })}
            aria-label="Load path"
            data-load-path
          />
        </div>
        <label className="flex flex-col gap-1 text-[11px] text-muted">
          Body
          <textarea
            className="h-[72px] w-full resize-y rounded-md border border-line bg-panel p-2 font-mono text-[11px] leading-5 text-ink outline-none focus:border-accent/60"
            value={request.body}
            onChange={(event) => setRequest({ ...request, body: event.target.value })}
            placeholder='{ "roomId": "{{vuId}}" }'
            spellCheck={false}
          />
        </label>
        <div className="grid grid-cols-2 gap-2">
          <label className="flex flex-col gap-1 text-[11px] text-muted">
            Virtual users
            <input
              className={`${inputClass} font-mono`}
              type="number"
              min={1}
              max={5000000}
              value={users}
              onChange={(event) => setUsers(event.target.value)}
              data-load-users
            />
          </label>
          <label className="flex flex-col gap-1 text-[11px] text-muted">
            In-flight workers
            <input
              className={`${inputClass} font-mono`}
              type="number"
              min={1}
              max={256}
              value={concurrency}
              onChange={(event) => setConcurrency(event.target.value)}
              data-load-concurrency
            />
          </label>
          <label className="flex flex-col gap-1 text-[11px] text-muted">
            Duration cap (ms, 0 = all)
            <input
              className={`${inputClass} font-mono`}
              type="number"
              min={0}
              max={300000}
              value={durationMs}
              onChange={(event) => setDurationMs(event.target.value)}
              data-load-duration
            />
          </label>
          <label className="flex flex-col gap-1 text-[11px] text-muted">
            Ramp-up (ms)
            <input
              className={`${inputClass} font-mono`}
              type="number"
              min={0}
              max={60000}
              value={rampMs}
              onChange={(event) => setRampMs(event.target.value)}
            />
          </label>
        </div>
        <div className="flex items-center justify-between rounded-md border border-line bg-panel px-2.5 py-2 text-[11px] text-muted">
          <span>
            Target {baseUrl || '(no baseUrl)'}
            {selectedAuth ? ` · ${selectedAuth.name}` : ' · no auth'}
          </span>
        </div>
        {error ? (
          <p className="rounded-md border border-err/40 bg-err/10 px-2.5 py-2 text-[11.5px] text-err" data-load-error>
            {error}
          </p>
        ) : null}
        <button
          type="button"
          className={`${accentButtonClass} justify-center`}
          onClick={() => void run()}
          disabled={running || !request.path.trim()}
          data-run-load
        >
          <Play className="h-3.5 w-3.5" aria-hidden="true" />
          {running ? `Simulating ${formatNumber(Number(users) || 0)} users…` : 'Run load simulation'}
        </button>
        <div className="rounded-md border border-line bg-bg p-2.5 text-[10.5px] leading-4 text-faint">
          Honest labelling: virtual users are requests, in-flight workers are concurrent connections on this
          machine. Use the verdict to decide whether the API needs pooling, caching, rate limits or more
          workers before scaling real traffic.
        </div>
      </aside>

      <section className="flex min-h-0 flex-col overflow-y-auto bg-surface p-4" data-load-report>
        {!report && !running ? (
          <EmptyHint>
            Configure a target endpoint and run a simulation to see throughput, latency percentiles and a
            server-impact verdict.
          </EmptyHint>
        ) : null}
        {running ? (
          <div className="flex flex-1 flex-col items-center justify-center gap-2 text-muted">
            <Activity className="h-6 w-6 animate-pulse text-accent" aria-hidden="true" />
            <p className="text-[12.5px]">Firing {formatNumber(Number(users) || 0)} simulated users with {concurrency} in-flight workers…</p>
          </div>
        ) : null}
        {report ? (
          <div className="flex flex-col gap-4">
            <div className="flex flex-wrap items-center gap-2">
              <span
                className={`inline-flex items-center gap-1.5 rounded-full border px-3 py-1 text-[12px] font-semibold uppercase tracking-wide ${
                  VERDICT_TONES[report.verdict] ?? 'border-line bg-raised text-muted'
                }`}
                data-load-verdict
              >
                {report.verdict === 'healthy' ? <Activity className="h-3.5 w-3.5" /> : <ShieldAlert className="h-3.5 w-3.5" />}
                {report.verdict}
              </span>
              <span className="font-mono text-[11px] text-muted">
                {formatNumber(report.simulatedUsers)} / {formatNumber(report.requestedUsers)} simulated users · {report.concurrency} workers ·{' '}
                {formatMs(report.durationMs)}
              </span>
            </div>
            <p className="text-[12.5px] leading-5 text-ink" data-load-summary>
              {report.summary}
            </p>
            <div className="grid grid-cols-2 gap-2 sm:grid-cols-3 xl:grid-cols-6">
              {[
                { label: 'users completed', value: formatNumber(report.simulatedUsers) },
                { label: 'req / sec', value: report.rps.toFixed(0) },
                { label: 'p50', value: formatMs(report.p50Ms) },
                { label: 'p95', value: formatMs(report.p95Ms) },
                { label: 'p99', value: formatMs(report.p99Ms) },
                { label: 'failed', value: formatNumber(report.failed) },
              ].map((tile) => (
                <div key={tile.label} className="rounded-lg border border-line bg-bg px-2.5 py-3">
                  <p className="font-mono text-[17px] font-semibold leading-none text-ink">{tile.value}</p>
                  <p className="mt-1 text-[10px] uppercase tracking-[0.06em] text-faint">{tile.label}</p>
                </div>
              ))}
            </div>
            <div className="flex flex-wrap items-center gap-1.5">
              {Object.entries(report.statusCounts).map(([status, count]) => (
                <span key={status} className="inline-flex items-center gap-1 rounded-full border border-line bg-panel px-2 py-0.5 font-mono text-[10.5px] text-muted">
                  <MethodBadge method={status} />
                  {formatNumber(count)}
                </span>
              ))}
              {report.transportErrors > 0 ? (
                <span className="rounded-full border border-err/40 bg-err/10 px-2 py-0.5 font-mono text-[10.5px] text-err">
                  {formatNumber(report.transportErrors)} transport errors
                </span>
              ) : null}
            </div>
            <div className="rounded-lg border border-line bg-bg p-3">
              <div className="mb-2 flex items-center justify-between text-[11px] text-muted">
                <span>Requests over time</span>
                <span className="font-mono text-[10px] text-faint">peak {formatNumber(maxBucket)} per bucket</span>
              </div>
              <div className="flex h-28 items-end gap-1" data-load-chart>
                {report.buckets.map((bucket, index) => (
                  <div
                    key={index}
                    className="flex h-full flex-1 flex-col justify-end gap-px"
                    title={`${bucket.requests} requests · ${bucket.failures} failed · avg ${formatMs(bucket.avgMs)}`}
                  >
                    <div
                      className="w-full rounded-t bg-accent/75"
                      style={{ height: `${Math.max(2, (bucket.requests / maxBucket) * 100)}%` }}
                    >
                      {bucket.failures > 0 ? (
                        <div
                          className="w-full rounded-t bg-err"
                          style={{ height: `${Math.min(100, (bucket.failures / Math.max(1, bucket.requests)) * 100)}%` }}
                        />
                      ) : null}
                    </div>
                  </div>
                ))}
              </div>
            </div>
            <div className="rounded-lg border border-accent/30 bg-accent/[0.06] p-3 text-[12px] leading-5 text-ink" data-load-advice>
              <p className="mb-1 font-semibold text-accent">What the product needs next</p>
              <p>{report.advice}</p>
            </div>
          </div>
        ) : null}
      </section>
    </div>
  );
}
