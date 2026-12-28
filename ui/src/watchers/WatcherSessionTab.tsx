import type { FormEvent } from 'react';
import { AlertCircle, Clock3, Loader2, Pause, Play, RefreshCw, Send, X } from 'lucide-react';
import Badge from '../components/Badge';
import Button from '../components/Button';
import { AI_TEXTAREA } from '../ai/settingsUi';
import type { AssistantArchiveMessage } from '../types/index';
import type {
  WatcherCountdown,
  WatcherCountdownAction,
  WatcherFinding,
  WatcherProfileView,
  WatcherRunResponse,
  WatcherSessionResponse,
  WatcherStop,
} from './types';
import {
  canStageWatcherRun,
  countdownClock,
  stagedWatcherPrompt,
  watcherCountdownPercent,
  watcherStopLabel,
  watcherStopTone,
  watcherVerdictLabel,
  watcherVerdictTone,
} from './rules';
import WatcherFindings from './WatcherFindings';
import WatcherMessage from './WatcherMessage';

/** Countdown/stop notices, findings, transcript and direct chat for one watcher. */
export default function WatcherSessionTab({
  hidden,
  active,
  selectedProfile,
  selectedId,
  activeCountdown,
  activeStop,
  run,
  watcherFindings,
  session,
  sessionError,
  sessionLoading,
  transcript,
  busy,
  chatDraft,
  onChatDraftChange,
  onSubmitChat,
  onPingTyping,
  onRetrySession,
  onControlCountdown,
  onStagePrompt,
}: {
  hidden: boolean;
  active: boolean;
  selectedProfile: WatcherProfileView;
  selectedId: string | null;
  activeCountdown?: WatcherCountdown;
  activeStop?: WatcherStop;
  run?: WatcherRunResponse;
  watcherFindings: WatcherFinding[];
  session: WatcherSessionResponse | null;
  sessionError: string | null;
  sessionLoading: boolean;
  transcript: AssistantArchiveMessage[];
  busy: string | null;
  chatDraft: string;
  onChatDraftChange: (value: string) => void;
  onSubmitChat: (event: FormEvent<HTMLFormElement>) => void;
  onPingTyping: () => void;
  onRetrySession: () => void;
  onControlCountdown: (action: WatcherCountdownAction) => void;
  onStagePrompt: (prompt: string) => void;
}) {
  return (
            <div
              hidden={hidden}
              role="tabpanel"
              aria-label="Watcher session"
              data-watcher-session-tab
              className={`${active ? 'flex' : 'hidden'} min-h-0 min-w-0 flex-1 flex-col`}
            >
              <div className="min-h-0 flex-1 space-y-3 overflow-y-auto p-4">
                {activeCountdown ? (
                  <section
                    data-watcher-countdown={activeCountdown.watcherId}
                    data-countdown-state={activeCountdown.state}
                    className="rounded-lg border border-accent/35 bg-accent/[0.05] p-3"
                  >
                    <div className="flex min-w-0 flex-wrap items-center gap-2">
                      <Clock3 className="h-3.5 w-3.5 shrink-0 text-accent" aria-hidden="true" />
                      <span className="font-mono text-[13px] font-semibold text-accent">
                        {countdownClock(activeCountdown.remainingSeconds)}
                      </span>
                      <Badge tone={activeCountdown.state === 'paused' ? 'warn' : 'accent'}>
                        {activeCountdown.state === 'paused' ? 'Paused' : 'Auto-continue'}
                      </Badge>
                      <span className="min-w-0 flex-1 truncate text-[11.5px] text-muted" title={activeCountdown.prompt}>
                        {activeCountdown.prompt}
                      </span>
                    </div>
                    <div className="mt-2 h-1.5 overflow-hidden rounded-full bg-line/60">
                      <div
                        className="h-full rounded-full bg-accent transition-[width] duration-500"
                        style={{ width: `${watcherCountdownPercent(activeCountdown)}%` }}
                      />
                    </div>
                    <div className="mt-2 flex flex-wrap items-center gap-1.5">
                      <Button
                        type="button"
                        variant="secondary"
                        size="sm"
                        data-countdown-action={
                          activeCountdown.state === 'paused' ? 'resume' : 'pause'
                        }
                        disabled={busy !== null}
                        onClick={() =>
                          void onControlCountdown(
                            activeCountdown.state === 'paused' ? 'resume' : 'pause'
                          )
                        }
                      >
                        {activeCountdown.state === 'paused' ? (
                          <Play className="h-3.5 w-3.5" aria-hidden="true" />
                        ) : (
                          <Pause className="h-3.5 w-3.5" aria-hidden="true" />
                        )}
                        {activeCountdown.state === 'paused' ? 'Resume' : 'Pause'}
                      </Button>
                      <Button
                        type="button"
                        variant="secondary"
                        size="sm"
                        data-countdown-action="cancel"
                        disabled={busy !== null}
                        onClick={() => void onControlCountdown('cancel')}
                      >
                        <X className="h-3.5 w-3.5" aria-hidden="true" />
                        Cancel
                      </Button>
                      <Button
                        type="button"
                        variant="secondary"
                        size="sm"
                        data-countdown-action="take_over"
                        disabled={busy !== null}
                        title="Stop the countdown and put the prompt in the composer"
                        onClick={() => void onControlCountdown('take_over')}
                      >
                        Take over
                      </Button>
                    </div>
                  </section>
                ) : null}

                {activeStop ? (
                  <div
                    data-watcher-stop={activeStop.reason}
                    role="status"
                    className="flex min-w-0 items-start gap-2 rounded-lg border border-warn/35 bg-warn/10 px-3 py-2 text-[12px] leading-5"
                  >
                    <Badge tone={watcherStopTone(activeStop.reason)}>
                      {watcherStopLabel(activeStop.reason)}
                    </Badge>
                    <span className="min-w-0 break-words text-muted">{activeStop.message}</span>
                  </div>
                ) : null}

                {run ? (
                  <section
                    data-watcher-last-run
                    className="rounded-lg border border-line bg-bg/40 p-3"
                  >
                    <div className="flex min-w-0 flex-wrap items-center gap-2">
                      <Badge tone={watcherVerdictTone(run.verdict)}>
                        {watcherVerdictLabel(run.verdict)}
                      </Badge>
                      <span className="font-mono text-[10px] uppercase tracking-[0.08em] text-faint">
                        Last manual run
                      </span>
                      {canStageWatcherRun(run) ? (
                        <Button
                          type="button"
                          variant="secondary"
                          size="sm"
                          className="ml-auto"
                          disabled={busy !== null}
                          title="Fill the composer with the staged prompt; nothing is sent"
                          onClick={() => onStagePrompt(stagedWatcherPrompt(run))}
                        >
                          Stage in composer
                        </Button>
                      ) : null}
                    </div>
                    {run.rationale.trim() ? (
                      <p className="mt-1.5 break-words text-[12px] leading-5 text-muted">
                        {run.rationale}
                      </p>
                    ) : null}
                  </section>
                ) : null}

                <section data-watcher-findings>
                  <div className="mb-1.5 flex items-center gap-2">
                    <h5 className="text-[12px] font-semibold uppercase tracking-[0.08em] text-muted">
                      Open findings
                    </h5>
                    <span className="font-mono text-[10px] text-faint">
                      {watcherFindings.length}
                    </span>
                  </div>
                  <WatcherFindings items={watcherFindings} />
                </section>

                <section data-watcher-transcript>
                  <div className="mb-1.5 flex min-w-0 items-center gap-2">
                    <h5 className="text-[12px] font-semibold uppercase tracking-[0.08em] text-muted">
                      Transcript
                    </h5>
                    {session?.session ? (
                      <span
                        className="min-w-0 truncate font-mono text-[10px] text-faint"
                        title={`Session ${session.session.id}`}
                      >
                        {session.session.id}
                      </span>
                    ) : null}
                    {sessionError ? (
                      <button
                        type="button"
                        onClick={onRetrySession}
                        className="ml-auto inline-flex shrink-0 items-center gap-1 rounded px-1.5 py-0.5 text-[10.5px] font-medium text-warn hover:bg-warn/10 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
                      >
                        <RefreshCw className="h-3 w-3" aria-hidden="true" />
                        Retry
                      </button>
                    ) : null}
                  </div>
                  {sessionError ? (
                    <div
                      role="alert"
                      className="mb-2 flex items-start gap-2 rounded-md border border-warn/35 bg-warn/10 px-3 py-2 text-[11.5px] leading-4 text-warn"
                    >
                      <AlertCircle className="mt-0.5 h-3.5 w-3.5 shrink-0" aria-hidden="true" />
                      <span className="min-w-0 break-words">{sessionError}</span>
                    </div>
                  ) : null}
                  {sessionLoading && !session ? (
                    <p className="flex items-center gap-2 rounded-md border border-line/70 bg-bg/40 px-3 py-3 text-[12px] text-muted">
                      <Loader2
                        className="h-3.5 w-3.5 animate-spin text-accent"
                        aria-hidden="true"
                      />
                      Reading transcript…
                    </p>
                  ) : transcript.length ? (
                    <ol className="space-y-2">
                      {transcript.map((message) => (
                          <WatcherMessage
                            key={message.id || `${message.seq}`}
                            message={message}
                            watcherName={selectedProfile.name}
                            selectedId={selectedId}
                            selectedProfileMode={selectedProfile.mode}
                            busy={busy}
                            onStage={onStagePrompt}
                          />
                        ))}
                    </ol>
                  ) : (
                    <p className="rounded-md border border-line/70 bg-bg/40 px-3 py-3 text-[12px] leading-5 text-muted">
                      No archived turns yet. Run a check or send a message below.
                    </p>
                  )}
                </section>
              </div>

              <form
                onSubmit={(event) => void onSubmitChat(event)}
                className="shrink-0 border-t border-line bg-bg/60 p-3 sm:px-4"
                data-watcher-chat
              >
                <label
                  htmlFor="watcher-chat-message"
                  className="block text-[12px] font-medium text-ink"
                >
                  Direct chat
                </label>
                <div className="mt-1 flex items-end gap-2">
                  <textarea
                    id="watcher-chat-message"
                    className={`${AI_TEXTAREA} min-h-[56px] flex-1`}
                    rows={2}
                    value={chatDraft}
                    disabled={busy !== null}
                    onChange={(event) => {
                      onChatDraftChange(event.target.value);
                      onPingTyping();
                    }}
                    placeholder="Ask this watcher about its last check…"
                  />
                  <Button
                    type="submit"
                    variant="primary"
                    size="sm"
                    disabled={busy !== null || !chatDraft.trim()}
                  >
                    {busy === `chat:${selectedProfile.id}` ? (
                      <Loader2 className="h-3.5 w-3.5 animate-spin" aria-hidden="true" />
                    ) : (
                      <Send className="h-3.5 w-3.5" aria-hidden="true" />
                    )}
                    Send
                  </Button>
                </div>
                <p className="mt-1 text-[11px] text-muted">
                  Human message in this watcher&apos;s own session; read-only and unstamped.
                </p>
              </form>
            </div>
  );
}
