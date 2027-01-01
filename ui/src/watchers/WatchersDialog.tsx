import { useCallback, useRef } from 'react';
import { Eye, Loader2, Play, Plus, RotateCcw, X } from 'lucide-react';
import Badge from '../components/Badge';
import Button from '../components/Button';
import IconButton from '../components/IconButton';
import { StatusBanners } from '../ai/settingsUi';
import { workspaceLabel } from '../scope/workspaceIdentity';
import type { ScopeDescriptor } from '../types/index';
import { useFocusTrap } from '../state/useFocusTrap';
import WatcherProfileEditor from './WatcherProfileEditor';
import WatcherSessionTab from './WatcherSessionTab';
import WatcherSidebar from './WatcherSidebar';
import { watcherDisplayFindings, watcherModeLabel } from './rules';
import { useWatcherWorkspace } from './useWatcherWorkspace';

interface WatchersDialogProps {
  open: boolean;
  /** Active project; watcher state and findings are scoped to it. */
  scope: ScopeDescriptor | null;
  /** Optional profile to select when opening from a specific sticker or link. */
  initialWatcherId?: string | null;
  onClose: () => void;
  /** Reveals the assistant panel after staging a prompt or taking over. */
  onOpenAssistant?: () => void;
}

/**
 * Watcher workspace: profile list, live countdown controls, finding summary,
 * read-only transcript and direct human chat in the watcher's own session.
 */
export default function WatchersDialog({
  open,
  scope,
  initialWatcherId = null,
  onClose,
  onOpenAssistant,
}: WatchersDialogProps) {
  const dialogRef = useRef<HTMLElement>(null);
  const workspace = useWatcherWorkspace({
    open,
    scope,
    initialWatcherId,
    onOpenAssistant,
  });
  const {
    aiSettings,
    profiles,
    scopeRows,
    findings,
    selectedId,
    creating,
    tab,
    setTab,
    loading,
    busy,
    setBusy,
    error,
    setError,
    notice,
    setNotice,
    session,
    sessionError,
    sessionLoading,
    runs,
    chatDraft,
    setChatDraft,
    selectedRow,
    selectedProfile,
    openSessionId,
    compatibility,
    clearBanners,
    selectProfile,
    startNew,
    handleProfileSaved,
    handleProfileDeleted,
    runCheck,
    toggleScopeWatcher,
    resetSession,
    controlCountdown,
    submitChat,
    stagePrompt,
    openSessionInAssistant,
    pingWatcherTyping,
    retrySession,
  } = workspace;
  const openDialog = open && Boolean(scope) && !compatibility;

  const requestClose = useCallback(() => {
    if (busy === null) onClose();
  }, [busy, onClose]);

  useFocusTrap(dialogRef, openDialog, requestClose, {
    initialFocus: true,
    restoreFocus: true,
  });

  if (!openDialog || !scope) return null;

  const run = selectedId ? runs[selectedId] : undefined;
  const storedFindings = selectedId
    ? findings.filter((finding) => finding.watcherId === selectedId)
    : [];
  const watcherFindings = watcherDisplayFindings(run, storedFindings);
  const transcript = session?.messages ?? [];
  const enabled = Boolean(selectedRow?.enabled);
  const activeCountdown = selectedRow?.countdown;
  const activeStop = selectedRow?.stop;
  const sessionTabActive = !creating && tab === 'session';
  const profileTabActive = creating || tab === 'profile';

  return (
    <div className="fixed inset-0 z-[75] grid place-items-center p-3 sm:p-6">
      <button
        type="button"
        className="absolute inset-0 bg-black/55 backdrop-blur-[1px]"
        aria-label="Dismiss Watchers"
        onClick={requestClose}
      />
      <section
        ref={dialogRef}
        role="dialog"
        aria-modal="true"
        aria-label="Watchers"
        data-watcher-dialog
        data-watcher-selected={selectedId ?? ''}
        className="relative flex h-[min(88dvh,860px)] w-full max-w-[1120px] flex-col overflow-hidden rounded-xl border border-line-strong bg-surface shadow-2xl"
      >
        <header className="flex shrink-0 items-center justify-between gap-4 border-b border-line bg-bg px-4 py-3 sm:px-5">
          <div className="flex min-w-0 items-center gap-3">
            <span className="grid h-8 w-8 shrink-0 place-items-center rounded-lg border border-accent/30 bg-accent/10 text-accent">
              <Eye className="h-4 w-4" aria-hidden="true" />
            </span>
            <div className="flex min-w-0 items-baseline gap-2">
              <h3 className="shrink-0 text-[15px] font-semibold text-ink">Watchers</h3>
              <p className="min-w-0 truncate text-[12px] text-muted">{workspaceLabel(scope)}</p>
            </div>
          </div>
          <IconButton label="Close Watchers" size="sm" onClick={requestClose} disabled={busy !== null}>
            <X className="h-4 w-4" aria-hidden="true" />
          </IconButton>
        </header>

        <div className="flex min-h-0 flex-1 flex-col md:flex-row">
          <WatcherSidebar
            profiles={profiles}
            scopeRows={scopeRows}
            selectedId={selectedId}
            creating={creating}
            loading={loading}
            busy={busy}
            onSelect={selectProfile}
            onNew={startNew}
          />
          {selectedProfile || creating ? (
            <div className="flex min-h-0 min-w-0 flex-1 flex-col" data-watcher-detail>
              <div className="shrink-0 border-b border-line px-4 py-3">
                <div className="flex flex-wrap items-center justify-between gap-3">
                  <div className="min-w-0">
                    <div className="flex min-w-0 flex-wrap items-center gap-2">
                      <h4 className="truncate text-[14px] font-semibold text-ink">
                        {creating ? 'New watcher' : selectedProfile?.name}
                      </h4>
                      {creating ? (
                        <Badge tone="accent">Draft</Badge>
                      ) : selectedProfile ? (
                        <>
                          <Badge tone={enabled ? 'ok' : 'neutral'}>
                            {enabled ? 'Enabled' : 'Off for project'}
                          </Badge>
                          <Badge tone="neutral">{watcherModeLabel(selectedProfile.mode)}</Badge>
                        </>
                      ) : null}
                    </div>
                    {creating ? (
                      <p className="mt-1 text-[11.5px] text-muted">
                        Save the profile before running or chatting with it.
                      </p>
                    ) : null}
                  </div>

                  {!creating && selectedProfile ? (
                    <div className="flex shrink-0 flex-wrap items-center gap-1.5">
                      <button
                        type="button"
                        role="switch"
                        aria-checked={enabled}
                        aria-label={`Enable ${selectedProfile.name} for this project`}
                        title={
                          selectedRow
                            ? 'Enabled for this project'
                            : 'Waiting for project watcher state'
                        }
                        disabled={busy !== null || !scope || compatibility || !selectedRow}
                        onClick={() => selectedRow && void toggleScopeWatcher(selectedRow)}
                        className={`relative mr-1 h-5 w-9 shrink-0 rounded-full border transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 disabled:cursor-not-allowed disabled:opacity-40 ${
                          enabled ? 'border-accent bg-accent' : 'border-line bg-raised'
                        }`}
                      >
                        <span
                          aria-hidden="true"
                          className={`absolute top-1/2 h-3.5 w-3.5 -translate-y-1/2 rounded-full transition-all ${
                            enabled ? 'left-[18px] bg-accent-ink' : 'left-0.5 bg-faint'
                          }`}
                        />
                      </button>
                      <Button
                        type="button"
                        variant="secondary"
                        size="sm"
                        disabled={busy !== null}
                        title="Run a manual read-only check now"
                        onClick={() => void runCheck(selectedProfile)}
                      >
                        {busy === `run:${selectedProfile.id}` ? (
                          <Loader2 className="h-3.5 w-3.5 animate-spin" aria-hidden="true" />
                        ) : (
                          <Play className="h-3.5 w-3.5" aria-hidden="true" />
                        )}
                        Run check
                      </Button>
                      <Button
                        type="button"
                        variant="secondary"
                        size="sm"
                        disabled={busy !== null || !selectedRow?.lastSessionId}
                        title={
                          selectedRow?.lastSessionId
                            ? 'Reset the mapped session; the next run starts fresh'
                            : 'No session to reset yet'
                        }
                        aria-label={`Reset session for ${selectedProfile.name}`}
                        onClick={() => void resetSession(selectedProfile)}
                      >
                        {busy === `reset:${selectedProfile.id}` ? (
                          <Loader2 className="h-3.5 w-3.5 animate-spin" aria-hidden="true" />
                        ) : (
                          <RotateCcw className="h-3.5 w-3.5" aria-hidden="true" />
                        )}
                        Reset session
                      </Button>
                      <Button
                        type="button"
                        variant="secondary"
                        size="sm"
                        disabled={!openSessionId}
                        title={
                          openSessionId
                            ? 'Open this watcher session in the assistant'
                            : 'Run or chat once to map an agent session'
                        }
                        onClick={openSessionInAssistant}
                      >
                        <Eye className="h-3.5 w-3.5" aria-hidden="true" />
                        Open in assistant
                      </Button>
                    </div>
                  ) : null}
                </div>

                {!creating && selectedProfile ? (
                  <div
                    role="tablist"
                    aria-label="Watcher views"
                    className="mt-3 flex items-center gap-1"
                  >
                    <button
                      type="button"
                      role="tab"
                      aria-selected={tab === 'session'}
                      data-watcher-tab="session"
                      onClick={() => setTab('session')}
                      className={`rounded-md px-2.5 py-1 text-[12px] font-medium transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 ${
                        tab === 'session'
                          ? 'bg-accent/15 text-ink'
                          : 'text-muted hover:bg-raised hover:text-ink'
                      }`}
                    >
                      Session
                    </button>
                    <button
                      type="button"
                      role="tab"
                      aria-selected={tab === 'profile'}
                      data-watcher-tab="profile"
                      onClick={() => setTab('profile')}
                      className={`rounded-md px-2.5 py-1 text-[12px] font-medium transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 ${
                        tab === 'profile'
                          ? 'bg-accent/15 text-ink'
                          : 'text-muted hover:bg-raised hover:text-ink'
                      }`}
                    >
                      Profile
                    </button>
                  </div>
                ) : null}
              </div>

              <div className="shrink-0 px-4 pt-3">
                <StatusBanners error={error} notice={notice} />
              </div>

              {!creating && selectedProfile ? (
                <WatcherSessionTab
                  hidden={tab !== 'session'}
                  active={sessionTabActive}
                  selectedProfile={selectedProfile}
                  selectedId={selectedId}
                  activeCountdown={activeCountdown}
                  activeStop={activeStop}
                  run={run}
                  watcherFindings={watcherFindings}
                  session={session}
                  sessionError={sessionError}
                  sessionLoading={sessionLoading}
                  transcript={transcript}
                  busy={busy}
                  chatDraft={chatDraft}
                  onChatDraftChange={setChatDraft}
                  onSubmitChat={submitChat}
                  onPingTyping={pingWatcherTyping}
                  onRetrySession={retrySession}
                  onControlCountdown={controlCountdown}
                  onStagePrompt={stagePrompt}
                />
              ) : null}
              <div
                hidden={!creating && tab !== 'profile'}
                role="tabpanel"
                aria-label="Watcher profile"
                data-watcher-profile-tab
                className={`${profileTabActive ? 'flex' : 'hidden'} min-h-0 min-w-0 flex-1 flex-col`}
              >
                <WatcherProfileEditor
                  key={selectedProfile?.id ?? 'new'}
                  assistantModel={aiSettings?.model ?? ''}
                  assistantThinking={aiSettings?.thinking ?? ''}
                  profile={creating ? null : selectedProfile}
                  busy={busy}
                  onBusyChange={setBusy}
                  onProfileSaved={handleProfileSaved}
                  onProfileDeleted={handleProfileDeleted}
                  onError={setError}
                  onNotice={setNotice}
                  onClearBanners={clearBanners}
                />
              </div>
            </div>
          ) : (
            <div
              className="flex min-h-0 min-w-0 flex-1 flex-col items-center justify-center gap-3 p-6 text-center"
              data-watcher-empty
            >
              <span className="grid h-10 w-10 place-items-center rounded-full border border-line bg-bg text-faint">
                <Eye className="h-4 w-4" aria-hidden="true" />
              </span>
              <div>
                <h4 className="text-[14px] font-semibold text-ink">No watcher selected</h4>
                <p className="mt-1 max-w-sm text-[12px] leading-5 text-muted">
                  Select a saved profile or create a read-only watcher for this project.
                </p>
              </div>
              <Button
                type="button"
                variant="primary"
                size="sm"
                disabled={loading || busy !== null}
                onClick={startNew}
              >
                <Plus className="h-3.5 w-3.5" aria-hidden="true" />
                New watcher
              </Button>
            </div>
          )}
        </div>
      </section>
    </div>
  );
}
