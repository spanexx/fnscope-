import ReactMarkdown from 'react-markdown';
import remarkGfm from 'remark-gfm';
import Badge from '../components/Badge';
import Button from '../components/Button';
import { formatGeneratedAt } from '../graph/graph';
import type { AssistantArchiveMessage } from '../types/index';
import type { WatcherProfileView } from './types';
import {
  canStageWatcherRun,
  parseWatcherVerdictMessage,
  watcherMessageStatusLabel,
  watcherMessageStatusTone,
  watcherOriginId,
  watcherOriginLabel,
  watcherVerdictLabel,
  watcherVerdictTone,
} from './rules';

/** One archived watcher transcript row, including parsed verdict cards and prompt staging. */
export default function WatcherMessage({
  message,
  watcherName,
  selectedId,
  selectedProfileMode,
  busy,
  onStage,
}: {
  message: AssistantArchiveMessage;
  watcherName: string;
  selectedId: string | null;
  selectedProfileMode: WatcherProfileView['mode'] | undefined;
  busy: string | null;
  onStage: (prompt: string) => void;
}) {
    const originLabel = watcherOriginLabel(message.origin, { [selectedId ?? '']: watcherName });
    const human = message.role === 'user' && !message.origin;
    const automaticWatcherAssistant =
      message.role === 'assistant' && watcherOriginId(message.origin) !== null;
    const verdictCard = automaticWatcherAssistant
      ? parseWatcherVerdictMessage(message.content)
      : null;
    const stageable =
      verdictCard !== null &&
      selectedProfileMode !== 'audit_only' &&
      canStageWatcherRun({
        ok: true,
        verdict: verdictCard.verdict,
        rationale: verdictCard.rationale,
        nextPrompt: verdictCard.nextPrompt || undefined,
        findings: verdictCard.findings,
      });
    return (
      <li
        key={message.id || `${message.seq}`}
        data-watcher-message={message.seq}
        data-message-role={message.role}
        data-message-status={message.status}
        className={`rounded-lg border p-3 ${
          human ? 'border-accent/30 bg-accent/[0.04]' : 'border-line/80 bg-bg/40'
        }`}
      >
        <div className="flex min-w-0 flex-wrap items-center gap-1.5">
          <Badge tone={human ? 'accent' : message.origin ? 'info' : 'neutral'}>
            {human ? 'Human' : message.role === 'assistant' ? 'Assistant' : 'Watcher turn'}
          </Badge>
          {originLabel ? (
            <Badge tone="info" title={message.origin}>
              {originLabel}
            </Badge>
          ) : null}
          <Badge tone={watcherMessageStatusTone(message.status)}>
            {watcherMessageStatusLabel(message.status)}
          </Badge>
          <span className="ml-auto flex min-w-0 items-center gap-2 font-mono text-[10px] text-faint">
            {message.createdAt ? (
              <time dateTime={message.createdAt} title={message.createdAt}>
                {formatGeneratedAt(message.createdAt)}
              </time>
            ) : null}
            <span className="shrink-0">{message.ref || `m${message.seq}`}</span>
          </span>
        </div>
        <div className="mt-2 min-w-0 break-words">
          {verdictCard ? (
            <div
              data-watcher-verdict-card={verdictCard.verdict}
              className="min-w-0 rounded-md border border-line/70 bg-bg/50 p-2.5"
            >
              <div className="flex min-w-0 flex-wrap items-center gap-1.5">
                <Badge tone={watcherVerdictTone(verdictCard.verdict)}>
                  {watcherVerdictLabel(verdictCard.verdict)}
                </Badge>
              </div>
              {verdictCard.rationale ? (
                <p className="mt-1.5 break-words text-[12px] leading-5 text-muted">
                  {verdictCard.rationale}
                </p>
              ) : null}
              {verdictCard.nextPrompt ? (
                <div
                  data-watcher-verdict-next-prompt
                  className="mt-2 rounded-md border border-line/60 bg-surface/60 px-2.5 py-2"
                >
                  <div className="flex min-w-0 flex-wrap items-center gap-2">
                    <span className="font-mono text-[10px] uppercase tracking-[0.08em] text-faint">
                      Next prompt
                    </span>
                    {stageable ? (
                      <Button
                        type="button"
                        variant="secondary"
                        size="sm"
                        className="ml-auto"
                        disabled={busy !== null}
                        title="Fill the composer with the staged prompt; nothing is sent"
                        onClick={() => onStage(verdictCard.nextPrompt)}
                      >
                        Stage in composer
                      </Button>
                    ) : null}
                  </div>
                  <p className="mt-1 whitespace-pre-wrap break-words text-[12px] leading-5 text-ink">
                    {verdictCard.nextPrompt}
                  </p>
                </div>
              ) : null}
              {verdictCard.findings.length ? (
                <ul className="mt-2 space-y-1" data-watcher-verdict-findings>
                  {verdictCard.findings.map((finding) => (
                    <li
                      key={finding.key}
                      className="flex min-w-0 items-start gap-2 rounded-md border border-line/70 bg-bg/40 px-2 py-1.5"
                    >
                      <Badge
                        tone={
                          finding.severity === 'error'
                            ? 'err'
                            : finding.severity === 'warn'
                              ? 'warn'
                              : 'accent'
                        }
                      >
                        {finding.severity}
                      </Badge>
                      <span className="min-w-0 break-words text-[12px] leading-5 text-muted">
                        <span className="font-medium text-ink">{finding.title}</span>
                        {finding.detail ? ` · ${finding.detail}` : ''}
                      </span>
                    </li>
                  ))}
                </ul>
              ) : null}
            </div>
          ) : automaticWatcherAssistant ? (
            <div data-watcher-verdict-fallback className="min-w-0 space-y-1.5">
              <Badge tone={watcherVerdictTone('halt')}>{watcherVerdictLabel('halt')}</Badge>
              <div className="assistant-markdown min-w-0">
                <ReactMarkdown remarkPlugins={[remarkGfm]}>{message.content}</ReactMarkdown>
              </div>
            </div>
          ) : message.role === 'assistant' ? (
            <div className="assistant-markdown min-w-0">
              <ReactMarkdown remarkPlugins={[remarkGfm]}>{message.content}</ReactMarkdown>
            </div>
          ) : (
            <p className="whitespace-pre-wrap text-[12.5px] leading-5 text-ink">
              {message.content}
            </p>
          )}
        </div>
      </li>
    );
  }
