import { test } from 'node:test';
import assert from 'node:assert/strict';
import { build } from 'esbuild';
import { existsSync, mkdtempSync, readdirSync, readFileSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const root = fileURLToPath(new URL('..', import.meta.url));
const outDir = mkdtempSync(join(tmpdir(), 'fnscope-lib-test-'));

async function bundle(entry, name) {
  const outfile = join(outDir, `${name}.mjs`);
  await build({
    entryPoints: [join(root, entry)],
    bundle: true,
    format: 'esm',
    platform: 'node',
    outfile,
    logLevel: 'silent',
  });
  return import(pathToFileURL(outfile).href);
}

const { shortPath, formatCount } = await bundle('src/lib/format.ts', 'format');
const {
  parseGoalText,
  parseSkillText,
  normalizeGoalList,
  normalizeGoalDetail,
  normalizeSkillList,
  normalizePlanList,
  planProgress,
  planCoverage,
  normalizeGoalState,
  patchStatusLabel,
  latestPlan,
  skillName,
  plainSummary,
  goalMarkdownBody,
} = await bundle('src/goals/goals.ts', 'goals');
const {
  isGoalFilePath,
  pendingGoalRevisions,
  goalRevisionMarkdown,
} = await bundle('src/goals/goalReview.ts', 'goal-review');
const {
  normalizeStrategies,
  normalizeStrategyManifestStatus,
  normalizeStrategyManifest,
  normalizeStrategyRoutes,
  starterStrategyManifest,
  activeStrategyRoutes,
  newFeatureRouteSkill,
  emptyManifestStatus,
  STRATEGY_REQUIRED_DOCS,
  STRATEGY_FILE_PATH,
  STARTER_STRATEGY_ID,
} = await bundle('src/goals/strategies.ts', 'strategies');
const { saveStrategyManifest } = await bundle('src/goals/strategyApi.ts', 'strategy-api');
const { normalizeEffectiveSkills, normalizeSkillPromotions, skillSourceLabel } = await bundle(
  'src/goals/globalSkills.ts',
  'global-skills'
);
const { resolveTypeLink, typeCandidates, typeKey } = await bundle(
  'src/types/typeLinks.ts',
  'type-links'
);
const { entryPointCandidates, languageForPath } = await bundle('src/graph/graph.ts', 'graph');
const { ENTRY_POINT_LIMIT, entryPointPage, searchFunctions } = await bundle(
  'src/explorer/entryPoints.ts',
  'entryPoints'
);
const { buildModuleTree } = await bundle('src/explorer/grouping.ts', 'grouping');
const {
  ancestorFolderPaths,
  buildExplorerFileTree,
  collectTreeFolderPaths,
  functionCountBadgeLabel,
  resolveInlineFolder,
  treeFunctionCount,
} = await bundle('src/explorer/fileTree.ts', 'file-tree');
const {
  readExplorerTreeState,
  writeExplorerExpansion,
  writeExplorerScroll,
} = await bundle('src/explorer/explorerTreeState.ts', 'explorer-tree-state');
const { appendCrumb, backTrail, crumbFor, currentCrumb, prependCrumb, startTrail, truncateTrail } =
  await bundle('src/explorer/trail.ts', 'trail');
const {
  folderNameFromPath,
  isInternalScopeId,
  workspaceLabel,
  workspacePathHint,
  workspaceSummaryLine,
  workspaceWindowTitle,
} = await bundle('src/scope/workspaceIdentity.ts', 'workspace-identity');
const {
  agentFocusNote,
  assistantContextBadge,
  assistantContextLine,
  assistantContextTitle,
  assistantFocusText,
  assistantNeighbours,
  focusStaleForSelection,
  hasContextDisclosure,
  snapshotNamesFocus,
} = await bundle('src/assistant/context.ts', 'assistant-context');
const { highlightJson, jsonSummary, parseJsonText } = await bundle(
  'src/json/jsonPreview.ts',
  'json-preview'
);
const {
  normalizeQuestionRow,
  questionAnswer,
  pickQuestionOption,
  answersForRequest,
  questionProgressLabel,
  clampQuestionTab,
} = await bundle('src/assistant/questionModel.ts', 'question-model');
const { stepLimitNotice, stepLimitHeadline } = await bundle(
  'src/assistant/stepLimitModel.ts',
  'step-limit-model'
);
const { providerRetryNotice, formatRetryDelay } = await bundle(
  'src/assistant/providerRetry.ts',
  'provider-retry'
);
const { isBrowserChromeShortcut, isEditableTarget, blockBrowserChromeShortcut } = await bundle(
  'src/state/webviewGuards.ts',
  'webview-guards'
);
const {
  blankArrayItem,
  deleteAt,
  getAt,
  parseScalarText,
  pathText,
  renameKeyAt,
  setAt,
  treeRowsFor,
} = await bundle('src/json/jsonTree.ts', 'json-tree');
const { buildBoundaryView, buildNodeView, canvasGestureFor, globalStepId } = await bundle(
  'src/views/nodeViewModel.ts',
  'node-view'
);
const {
  draftFindings,
  incomingDrafts,
  inputsWithDefaults,
  isEntryDraft,
  resolveDraftEdgeTargets,
} = await bundle('src/drafts/draftStory.ts', 'draft-story');
const {
  blueprintColumnFor,
  blueprintEdgeClass,
  blueprintEdgeTone,
  downstreamIds,
  edgeLabelRevealed,
  isolationIds,
  layoutBlueprintSwimlanes,
  SWIMLANE_COLUMN_STEP,
  SWIMLANE_ROW_GAP,
} = await bundle('src/blueprints/blueprintLayout.ts', 'blueprint-layout');
const {
  nextWorkspaceStamp,
  normalizeWorkspaceMessage,
  normalizeWorkspaceSnapshot,
  shouldAcceptWorkspaceStamp,
} = await bundle('src/state/panelSync.ts', 'panel-sync');
const { LIVE_OPERATOR_OPEN_EVENT, quoteRevealTarget } = await bundle(
  'src/state/quoteReveal.ts',
  'quote-reveal'
);
const { functionLineRange, revealForFunction } = await bundle(
  'src/files/editorReveal.ts',
  'editor-reveal'
);
const {
  checkFilePathInput,
  fileName,
  joinExplorerPath,
  normalizeManagedPath,
  parentDirectory,
  renamedOpenFile,
  shouldCloseOpenFile,
  suggestNewFilePath,
  validateNewDirectoryPath,
  validateNewFilePath,
  validateRenameTarget,
} = await bundle('src/files/fileManagement.ts', 'file-management');
const { detectLanguageSuggestion } = await bundle(
  'src/files/languageSuggestion.ts',
  'language-suggestion'
);
const { holdFilePaths, isFilePathHeld } = await bundle(
  'src/files/fileMutationGuard.ts',
  'file-mutation-guard'
);
const {
  QUOTED_RANGE_LIMIT,
  mergeQuotedRange,
  normalizeQuotedRange,
  quoteRangeFromSelection,
  quotedRangeLabel,
  quotedRangesPrompt,
  removeQuotedRange,
  toQuotedRanges,
} = await bundle('src/assistant/quotedRanges.ts', 'quoted-ranges');
const { API_WORKSPACE_LABEL, panelIdFromWindowLabel, panelWindowLabel, panelWindowTitle, parseApiWorkspaceWindow, reconcilePanelModes } = await bundle(
  'src/state/panelRecovery.ts',
  'panel-recovery'
);
const {
  NATIVE_MENU_COMMAND_IDS,
  nativeMenuAction,
  runNativeMenuCommand,
} = await bundle('src/platform/nativeCommands.ts', 'native-commands');
const { apiRailScrollEdges } = await bundle(
  'src/apiworkbench/railScroll.ts',
  'api-rail-scroll'
);
const { SHORTCUT_CATALOG, shortcutLabel, shortcutTitle } = await bundle(
  'src/state/shortcuts.ts',
  'shortcuts'
);
const {
  API_WORKSPACE_SHORTCUT,
  DETACHED_WINDOW_SHORTCUTS,
  LIVE_OPERATOR_SHORTCUT,
  SOURCE_CONTROL_SHORTCUT,
  THEME_SHORTCUT,
  WORKSPACE_SHORTCUT,
  globalShortcutForEvent,
  hasOpenModalDialog,
  isShortcutBlocked,
  matchesShortcut,
  shouldIgnoreGlobalShortcut,
} = await bundle('src/state/shortcuts.ts', 'shortcuts-global');
const {
  DETACHED_WINDOWS,
  currentDetachedWindowId,
  detachedWindowForLabel,
  detachedWindowLabel,
  detachedWindowLabelFromEvent,
  detachedWindowTitle,
  normalizeDetachedWindowLabels,
  switcherWindows,
} = await bundle('src/state/detachedWindows.ts', 'detached-windows');
const {
  boundaryTrail,
  moduleOfFile,
  resolveScopeBoundary,
  zoomInBoundary,
  zoomOutBoundary,
} = await bundle('src/scope/scopeBoundary.ts', 'scope-boundary');
const {
  clampZoom,
  fitCanvas,
  isLeafFunction,
  MAX_ZOOM,
  nodeKindLabel,
  placePopover,
  zoomAtPoint,
} = await bundle('src/views/nodeViewModel.ts', 'node-view-helpers');
const { runStepState, runStatusText } = await bundle('src/invoke/invocation.ts', 'invocation');
const {
  ASSISTANT_DEFAULT,
  ASSISTANT_MAX,
  ASSISTANT_MIN,
  clampAssistantWidth,
  clampAssistantComposerHeight,
  clampPanelBounds,
  clampSidebarWidth,
  clampTerminalHeight,
  defaultPanelStates,
  normalizeDraftPositions,
  normalizeDraftSizes,
  normalizePanelStates,
  normalizeUiState,
  PANEL_MIN_HEIGHT,
  PANEL_MIN_WIDTH,
} = await bundle('src/state/uiState.ts', 'ui-state');
const { isWorkspaceCommand, pathCompletionContext, promptFor, quoteCompletion, shortCwd, suggestCommands, tokenizeCommand } = await bundle(
  'src/terminal/terminalInput.ts',
  'terminal'
);
const { formatTerminalOutput, stripAnsi } = await bundle(
  'src/terminal/registry.ts',
  'terminal-registry'
);
const { createTakeoverGate, reportTakeover, subscribeTakeover } = await bundle(
  'src/terminal/takeover.ts',
  'terminal-takeover'
);
const {
  clampReadLines,
  readTerminalTail,
  runTerminalCommand,
  sendTerminalBytes,
  terminalTimeoutStatus,
} = await bundle('src/terminal/agent.ts', 'terminal-agent');
const { matchingUserShell, nextTabIndex, panelDomId, planFirstTerminalOpen, tabDomId, shouldFocusActivation, mergeTerminalSessions } = await bundle(
  'src/terminal/tabs.ts',
  'terminal-tabs'
);
const { findLiveShellSession } = await bundle('src/assistant/liveShell.ts', 'assistant-live-shell');
const {
  cancelAssistantTurn,
  cancelAssistantTurnOnUnload,
  createTerminalSession,
  decodeTerminalBytes,
  fetchTerminalScopeCwd,
  normalizeTerminalOutput,
  normalizeTerminalSession,
  parseTerminalGap,
  subscribeTerminalSession,
  writeTerminalInput,
} = await bundle('src/api.ts', 'terminal-api');
const { buildContextHeader, serializeContextHeader } = await bundle(
  'src/assistant/contextHeader.ts',
  'context-header'
);
const {
  UiBridgeClient,
  UI_ACK_EVENT,
  UI_COMMAND_EVENT,
  normalizeUiCommand,
} = await bundle('src/platform/uiBridge.ts', 'ui-bridge');
const { shouldAttachViewport, VISION_QUESTION } = await bundle('src/vision/gate.ts', 'vision-gate');
const { imageFromDataUrl } = await bundle('src/vision/capture.ts', 'vision-capture');
const { chooseVoiceProvider, encodeWav } = await bundle('src/voice/index.ts', 'voice');
const {
  contextNote,
  hydrateActionChips,
  normalizeHistoricalAction,
  spokenSummary,
  terminalChipData,
  terminalShowState,
} = await bundle('src/assistant/actions.ts', 'assistant-actions');
const {
  HUD_DRAG_THRESHOLD,
  HUD_MARGIN,
  HUD_PANEL_DESIRED_WIDTH,
  HUD_PANEL_GAP,
  HUD_PANEL_MAX_RESIZE,
  HUD_PANEL_MIN_ABOVE,
  HUD_PANEL_MIN_RESIZE,
  HUD_PANEL_MIN_WIDTH,
  HUD_PANEL_WIDE_WIDTH,
  HUD_SIZE,
  clampHudPanelWidth,
  clampHudPosition,
  defaultHudPosition,
  hudPanelLayout,
  hudPresentationText,
  hudReplyPreview,
  hudThreadTurns,
  hudVisible,
  isHudDrag,
  latestReply,
  latestReplySeq,
  pendingChips,
} = await bundle('src/assistant/hud.ts', 'assistant-hud');
const {
  EMPTY_WORKBENCH_SELECTION,
  MAX_WORKBENCH_CONTEXT_CHARS,
  buildWorkbenchContext,
  clearWorkbenchContext,
  getWorkbenchSelection,
  setWorkbenchSelection,
  subscribeWorkbenchSelection,
} = await bundle('src/apiworkbench/contextBridge.ts', 'api-workbench-context');
const { resolveApiWorkspaceScope } = await bundle(
  'src/apiworkbench/workspaceScope.ts',
  'api-workbench-scope'
);
const {
  COMPLETION_HOLD_MS,
  deriveLiveStatus,
  liveStatusVisible,
} = await bundle('src/assistant/liveStatus.ts', 'assistant-live-status');
const {
  COMPACTION_MODES,
  DEFAULT_COMPACTION_MODE,
  DEFAULT_TOKEN_CEILING,
  TOKEN_CEILINGS,
  PROMPT_BUDGET_LABEL,
  engineDisplayName,
  engineManagesOwnContext,
  hydrateConversation,
  hydrateWatcherTurns,
  mergeArchiveForExport,
  mergeArchivedTurns,
  pruneEmptyInterruptedTurns,
  normalizeThinking,
  thinkingOptions,
  insertMessageRef,
  normalizeCompactionMode,
  normalizeTokenCeiling,
  restoreActionChips,
  sessionSettingsFromAi,
  sessionSettingsPayload,
  shortenSessionId,
  stripActiveContext,
} = await bundle('src/assistant/session.ts', 'assistant-session');
const {
  formatReplyDuration,
  formatReplyTokens,
  replyMetaItems,
  replyMetaTitle,
} = await bundle('src/assistant/replyMeta.ts', 'assistant-reply-meta');
const {
  showsReplyBubble,
  executionScopeEventMeta,
  executionScopeMeta,
  executionScopePhase,
  executionScopes,
  hasScopeWork,
  isScopeOpen,
  latestTasks,
  toggleCollapsedScope,
} = await bundle('src/assistant/scopes.ts', 'assistant-scopes');
const {
  assistantResponseError,
  isNonFinalReason,
} = await bundle('src/assistant/assistantOutcome.ts', 'assistant-outcome');
const {
  hasUnresolvedFailures,
  mergeEventLists,
  pendingPermissions,
  scopeEventStep,
  scopeEventSteps,
  scopeTasks,
  scopeToolSummary,
  scopeFocus,
  scopeGroups,
  toolCategory,
} = await bundle('src/assistant/agentEvents.ts', 'assistant-agent-events');
const {
  COMPACTION_BUFFERS,
  CONTEXT_WINDOW_FALLBACK,
  DEFAULT_AUTO_COMPACTION,
  DEFAULT_COMPACTION_BUFFER,
  DEFAULT_COMPACTION_KEEP_TOKENS,
  compactDelivery,
  compactRequestPayload,
  compactionDividerLabel,
  compactionStepState,
  compactionSummaryHeadings,
  compactionTokensSummary,
  contextWindowInfo,
  contextWindowLabel,
  formatCompactionSummary,
  isCompactCommandText,
  isCompactionEventKind,
  normalizeAutoCompaction,
  normalizeCompactionBuffer,
  normalizeCompactionKeepTokens,
  normalizeContextWindow,
  parseCompactionEvent,
  pendingQueueDisplay,
  queuedCompaction,
} = await bundle('src/assistant/compactionFormat.ts', 'compaction-format');
const {
  ANSWERED_QUESTIONS_EVENT,
  answeredQuestionAnswerText,
  answeredQuestionEntries,
  answeredQuestionEntryFromEvent,
} = await bundle('src/assistant/answeredQuestionHistory.ts', 'answered-questions');
const {
  SUBAGENT_RAIL_MAX_HEIGHT_PX,
  SUBAGENT_RAIL_MAX_ROWS,
  activeSubagentRows,
  subagentRailSummary,
} = await bundle('src/assistant/subagentRail.ts', 'subagent-rail');
const {
  appendLiveEvent,
  insertOptimisticUserTurn,
  mergePendingInputs,
  mergeTurnEvents,
  mergeTurnsByIdentity,
  orderTurns,
  seedLiveEvents,
} = await bundle('src/assistant/turnMerge.ts', 'assistant-turn-merge');
const {
  ASSISTANT_SYNC_CHANNEL,
  normalizeAssistantSnapshot,
  normalizeAssistantSyncMessage,
} = await bundle('src/assistant/windowSync.ts', 'assistant-window-sync');
const { agentAccessKey, normalizeAgentAccess } = await bundle(
  'src/assistant/access.ts',
  'assistant-access'
);
const composerDraft = await bundle('src/assistant/composerDraft.ts', 'composer-draft');
const { groupSuspendedTurns } = await bundle(
  'src/assistant/suspendedTurns.ts',
  'suspended-turns'
);
const { composerContextLabel, latestArchivedSeq, replySnippet } = await bundle(
  'src/assistant/composer.ts',
  'assistant-composer'
);
const {
  sessionBreadcrumb,
  sessionIsReadOnly,
  sessionIsTerminal,
  sessionKindLabel,
  sessionSiblings,
  sessionStatusLabel,
  sessionWatcherId,
} = await bundle('src/assistant/sessionViewer.ts', 'assistant-session-viewer');
const {
  IDLE_POLL_MS,
  LIVE_POLL_MS,
  isActiveSessionStatus,
  pollIntervalMs,
} = await bundle('src/state/polling.ts', 'state-polling');
const {
  MUTATING_WATCHER_TOOLS,
  READ_ONLY_WATCHER_TOOLS,
  WATCHER_MODES,
  canStageWatcherRun,
  countAllowedWatcherTools,
  countdownClock,
  findingSummary,
  groupFindingsByWatcher,
  parseWatcherVerdictMessage,
  sanitizeWatcherTools,
  stagedWatcherPrompt,
  toggleWatcherNamespace,
  toggleWatcherTool,
  watcherCountdownPercent,
  watcherDisplayFindings,
  watcherModeDimsSchedule,
  watcherModeLabel,
  watcherMessageStatusLabel,
  watcherMessageStatusTone,
  watcherNamespaceAllowed,
  watcherOriginId,
  watcherOriginLabel,
  watcherRunNotice,
  watcherStickerSummary,
  watcherStickerTargetId,
  watcherStopLabel,
  watcherStopTone,
  watcherToolGroups,
  watcherVerdictLabel,
  watcherVerdictTone,
} = await bundle('src/watchers/rules.ts', 'watcher-rules');
const { initialWatcherSelection, watcherErrorMessage } = await bundle(
  'src/watchers/workspace.ts',
  'watcher-workspace'
);
const {
  clampStickerClearance,
  clampStickerTop,
  normalizeStickerPosition,
  stickerPlacementLayout,
} = await bundle('src/assistant/stickerPlacement.ts', 'sticker-placement');
const { isMarkdownPath } = await bundle(
  'src/components/fileEditorModel.ts',
  'file-editor-model'
);
const {
  normalizeTurnId,
  normalizeTurnStatus,
  responseTurnId,
  streamTurnId,
} = await bundle('src/assistant/turns.ts', 'assistant-turns');
const {
  CONTEXT_REF_LIMIT,
  QUESTION_CHAR_COUNTER_THRESHOLD,
  QUESTION_CHAR_LIMIT,
  contextKindLabel,
  contextRefKey,
  filterContextCandidates,
  insertMentionText,
  mentionTriggerAt,
  mergeContextRefs,
  questionCounterLabel,
  removeContextRef,
  skillCommandName,
  skillCommandSlug,
  slashTriggerAt,
  stripSlashCommand,
  viewContextLabel,
} = await bundle('src/assistant/contextRefs.ts', 'context-refs');
const {
  matchingSchemaForType,
  normalizeTypeDefinition,
  normalizeTypeList,
  parseTypeFields,
  typeFieldsText,
  typeSummary,
} = await bundle('src/types/typeDefs.ts', 'type-defs');
const {
  annotationContextRef,
  annotationCountsLine,
  annotationReviewPrompt,
  annotationStatusLabel,
  annotationAuthorLabel,
  allAnnotationsReviewPrompt,
  isActiveAnnotation,
  isAgentAnnotation,
  normalizeAnnotation,
  normalizeAnnotationList,
} = await bundle('src/annotations/annotations.ts', 'annotations');
const {
  changeStatusLabel,
  clipHunk,
  isCompactPreview,
  normalizeChangeBlueprint,
  normalizeChangeList,
  patchPreviewLine,
} = await bundle('src/source-control/changeBlueprints.ts', 'change-blueprints');
const {
  changeBadgeLabel,
  changeBadgeTone,
  changeMarkFromRow,
  changeMarksFromEvent,
  changeSourceLabel,
  clearJustUpdated,
  fileChangeRollup,
  marksFromChanges,
  mergeChangeMarks,
  parseGraphChanged,
} = await bundle('src/source-control/changeFeed.ts', 'change-feed');
const {
  artifactRows,
  filterSourceControl,
  groupChangedFiles,
  historyRows,
  historySelection,
  initialSelection,
  sourceControlForFile,
  sourceControlModel,
} = await bundle('src/source-control/sourceControlModel.ts', 'source-control-model');
const { buildSplitRows, diffStats, parseUnifiedDiff } = await bundle(
  'src/source-control/diffModel.ts',
  'diff-model'
);
const {
  buildSessionExport,
  collectThinking,
  collectToolCalls,
  exportSessionFilename,
  renderSessionMarkdown,
} = await bundle('src/assistant/exportSession.ts', 'assistant-session-export');
const { distanceFromBottom, isNearBottom, scrollLockState } = await bundle(
  'src/assistant/scroll.ts',
  'assistant-scroll'
);
const { buildScreenSnapshot, screenSnapshotLine } = await bundle(
  'src/assistant/screenSnapshot.ts',
  'assistant-screen-snapshot'
);
const { normalizeViewId } = await bundle('src/lib/viewId.ts', 'view-id');
const {
  aiHeaderSubtitle,
  aiStatusPill,
  isLoopbackBaseUrl,
  maskedKeyPlaceholder,
  runtimeHelp,
} = await bundle('src/ai/status.ts', 'ai-status');
const {
  PROVIDER_PRESETS,
  applyFetchedModels,
  applyProviderBaseUrl,
  applyProviderPreset,
  emptyProviderDraft,
  findActiveProfile,
  matchedProviderPreset,
  mergeProfileModels,
  presetChipLabel,
  profileKeyLabel,
  profileModelView,
  providerDraftDirty,
  providerDraftFromProfile,
  providerDraftPayload,
  providerHostLabel,
} = await bundle('src/ai/profiles.ts', 'ai-profiles');
const {
  TOOL_MODES,
  TOOL_MODE_HELP,
  TOOL_MODE_LABEL,
  normalizeToolMode,
  toolModeBadge,
  toolModeBinaryStatus,
  toolModeEnvOverrideNote,
  toolModeSwitchWarning,
} = await bundle('src/assistant/toolMode.ts', 'tool-mode');
const {
  REASONING_NOT_ADVERTISED,
  activeVariantLabel,
  cleanModelLabel,
  composerModelGroups,
  composerModelRow,
  composerModelTitle,
  composerPopoverLayout,
  composerTriggerText,
  dedupeModelOptions,
  filterModels,
  groupModels,
  isExternalEngine,
  modelComboboxRow,
  modelComboboxRows,
  modelOptionLabel,
  modelProviderLabel,
  modelSourceOf,
  readRecentModels,
  reasoningIsDefaultOnly,
  recordRecentModel,
  runtimeModelOptions,
  selectionForModel,
  sourceModelsFor,
  stepComposerIndex,
  variantLabel,
  writeRecentModels,
} = await bundle('src/ai/models.ts', 'ai-models');
const { composerPickerModels, profileModelOptions } = await bundle(
  'src/ai/profileModels.ts',
  'ai-profile-models'
);
const { MODEL_TAB_HEADER, modelTabDirty, modelTabDraftFromSettings, runtimeOptionsFor } =
  await bundle('src/ai/settingsState.ts', 'ai-settings-state');
const { AI_SYNC_CHANNEL, normalizeAiSyncMessage } = await bundle('src/ai/aiSync.ts', 'ai-sync');
const {
  aiSettingsUpdateFrom,
  assistantEngineView,
  normalizeThinkingValue,
  optimisticCatalogForModel,
  optimisticSettingsForModel,
  optimisticSettingsForProfile,
  optimisticSettingsForRuntime,
  optimisticSettingsForToolMode,
} = await bundle('src/ai/settingsOptimistic.ts', 'ai-settings-optimistic');
const {
  SWITCH_NOTICE_LIMIT,
  SWITCH_NOTICE_TTL_MS,
  buildSwitchNotices,
  mergeSwitchNotices,
  removeSwitchNotices,
  switchNoticeLabel,
} = await bundle('src/assistant/switchNotices.ts', 'assistant-switch-notice');
const { agentModeKey, loadAgentMode, normalizeAgentMode, saveAgentMode } = await bundle(
  'src/assistant/agentMode.ts',
  'assistant-agent-mode'
);
const {
  emptyWatcherDraft,
  watcherDraftDirty,
  watcherDraftFromProfile,
  watcherDraftPayload,
  watcherEngineChoices,
  wholeNumber,
} = await bundle('src/watchers/draft.ts', 'watcher-draft');
const { breadcrumbBadge, hasBreadcrumbDetail } = await bundle(
  'src/views/breadcrumbBadge.ts',
  'breadcrumb-badge'
);
const {
  PROJECT_PRESETS,
  applyPreset,
  buildCreatePayload,
  isSafeProjectName,
  normalizeBlueprintDraft,
  validateBlueprintDraft,
} = await bundle('src/blueprints/blueprint.ts', 'blueprint');
const {
  buildSchemaPayload,
  checkConnection,
  clampSchemaSize,
  constraintPillLabel,
  draftFromSchema,
  emptySchemaDraft,
  formatSchemaReferrers,
  isCompactSchemaSize,
  layoutSchemaBlocks,
  normalizeSchemaRecord,
  parseConstraintValue,
  parsePresetValue,
  schemaFieldPreview,
  schemaListsEqual,
  withConstraint,
} = await bundle('src/schemas/schema.ts', 'schema');
const {
  kindLabel: schemaLinkKindLabel,
  kindRank: schemaLinkKindRank,
  linksForFn,
  linksForSchema,
  normalizeSchemaLinks,
  summarizeKinds,
} = await bundle('src/schemas/schemaLinks.ts', 'schema-links');
const {
  normalizeSchemaPositions,
  normalizeSchemaSizes,
} = await bundle('src/state/uiState.ts', 'ui-state');
const {
  buildDraftPayload,
  checkDraftEdge,
  clampDraftSize,
  draftEdgeLabel,
  draftsEqual,
  emptyDraft,
  isCompactDraftSize,
  layoutDraftBlocks,
  moduleGroups,
  newDraftEdge,
  newDraftInput,
  newDraftStep,
  normalizeDraftRecord,
} = await bundle('src/drafts/index.ts', 'drafts');
const { ApiError, applyBlueprintPatch, cancelAssistantPending, controlScopeWatcherCountdown, enqueueAssistantMessage, fetchAgentSessionEvents, fetchAiSettings, fetchAssistantSession, fetchDrafts, fetchFileContent, fetchSchemaLinks, fetchSchemas, fetchScopeFiles, fetchScopeFindings, fetchScopeWatchers, fetchToolManifest, fetchWatcherProfiles, fetchWatcherSession, normalizeAiSettings, normalizeScopeList, normalizeSessionPendingInput, normalizeSessionPendingList, postAssistantActivity, runScopeWatcher, saveAiSettings, saveFileContent, sendWatcherChat, steerAssistantPending } = await bundle(
  'src/api.ts',
  'api'
);
const {
  generatedFnIds: codegenFnIds,
  isBlocked: codegenBlocked,
  normalizeGeneratePlan,
  planSummary: codegenSummary,
} = await bundle('src/blueprints/codegen.ts', 'codegen');
const { normalizeRepoSearchResult } = await bundle(
  'src/files/repoSearchApi.ts',
  'repo-search-api'
);

const {
  findingCardId,
  mergeSeverities,
  normalizeBlueprintCheck,
  severityRank,
  sortFindings,
} = await bundle('src/blueprints/blueprintCheck.ts', 'blueprint-check');

/** Minimal real-shaped FnRecord; tests override only the fields under test. */
function fnRecord(overrides) {
  return {
    id: 'id',
    name: 'name',
    module: 'src/a.ts',
    filePath: 'src/a.ts',
    line: 1,
    astHash: `sha256:${'a'.repeat(64)}`,
    version: '1',
    runtime: 'node',
    purity: 'pure',
    timeoutMs: 1000,
    permissions: [],
    description: '',
    tags: [],
    calledBy: [],
    parameters: [],
    steps: [],
    returns: { type: 'void', fields: [] },
    errors: [],
    sourceCode: '',
    ...overrides,
  };
}

function graphOf(functions) {
  return {
    tool: 'fnscope',
    schemaVersion: '1.0.0',
    generatedAt: '2026-11-26T00:00:00Z',
    rootDir: '.',
    functions,
  };
}

function draftOf(overrides) {
  return normalizeDraftRecord({
    id: 'dfn',
    kind: 'controller',
    name: 'Draft',
    inputs: [],
    steps: [],
    errors: [],
    edges: [],
    ...overrides,
  });
}

test('shortPath keeps the last path segments', () => {
  assert.equal(shortPath('crates/fnscope-server/src/lib.rs'), 'src/lib.rs');
  assert.equal(shortPath('src/main.tsx'), 'src/main.tsx');
  assert.equal(shortPath('main.tsx'), 'main.tsx');
  assert.equal(shortPath('crates\\a\\b\\c.rs', 1), 'c.rs');
});

test('formatCount groups numbers', () => {
  assert.equal(formatCount(981), '981');
  assert.equal(formatCount(1068), '1,068');
  assert.equal(formatCount(0), '0');
});

test('entry points exclude resolved callers and rank by step count', () => {
  const externalCaller = { fnId: null, name: 'outside', module: 'ext', callSite: 'ext:1' };
  const graph = graphOf([
    fnRecord({ id: 'called', name: 'called', calledBy: [{ fnId: 'big', name: 'big', module: 'src/a.ts', callSite: 'src/a.ts:3' }] }),
    fnRecord({ id: 'small', name: 'small', calledBy: [externalCaller], steps: [{ id: 's1' }] }),
    fnRecord({ id: 'big', name: 'big', calledBy: [externalCaller], steps: [{ id: 's1' }, { id: 's2' }] }),
  ]);

  assert.deepEqual(
    entryPointCandidates(graph).map((fn) => fn.id),
    ['big', 'small']
  );

  const firstPage = entryPointPage(graph, false, 1);
  assert.deepEqual(firstPage.items.map((fn) => fn.id), ['big']);
  assert.equal(firstPage.total, 2);
  assert.equal(firstPage.hidden, 1);

  const all = entryPointPage(graph, true, 1);
  assert.equal(all.items.length, 2);
  assert.equal(all.hidden, 1);
  assert.equal(ENTRY_POINT_LIMIT, 24);
});

test('search matches name, id, module and file path case-insensitively', () => {
  const graph = graphOf([
    fnRecord({ id: 'beta', name: 'checkout', module: 'src/billing.ts', filePath: 'src/billing.ts' }),
    fnRecord({ id: 'alpha', name: 'checkoutTotal', module: 'src/orders.ts', filePath: 'src/orders.ts' }),
    fnRecord({ id: 'gamma', name: 'unrelated', module: 'src/BILLING/legacy.ts', filePath: 'src/BILLING/legacy.ts' }),
  ]);

  const byName = searchFunctions(graph, 'CHECKOUT');
  assert.deepEqual(byName.matches.map((fn) => fn.id), ['beta', 'alpha']);
  assert.equal(byName.total, 2);

  const byPath = searchFunctions(graph, 'billing');
  assert.deepEqual(byPath.matches.map((fn) => fn.id), ['beta', 'gamma']);

  const capped = searchFunctions(graph, 'src', 2);
  assert.equal(capped.matches.length, 2);
  assert.equal(capped.total, 3);

  assert.deepEqual(searchFunctions(graph, '   '), { matches: [], total: 0 });
});

test('module tree merges server file inventory including zero-function files', () => {
  const fns = [
    fnRecord({ id: 'a', name: 'a', filePath: 'src/a.ts', line: 4 }),
    fnRecord({ id: 'b', name: 'b', filePath: 'src/a.ts', line: 1 }),
  ];
  const tree = buildModuleTree(fns, 1, [
    { path: 'src/a.ts', size: 10, mtimeMs: 1, language: 'TypeScript' },
    { path: 'src/z.py', size: 3, mtimeMs: 1, language: 'Python' },
    { path: 'README.md', size: 5, mtimeMs: 1, language: 'Markdown' },
  ]);
  const rootGroup = tree.find((group) => group.key === '(root)');
  assert.deepEqual(rootGroup.files.map((file) => file.path), ['README.md']);
  assert.equal(rootGroup.files[0].functionCount, 0);
  assert.deepEqual(rootGroup.files[0].functions, []);
  const srcGroup = tree.find((group) => group.key === 'src');
  assert.deepEqual(srcGroup.files.map((file) => file.path), ['src/a.ts', 'src/z.py']);
  assert.deepEqual(
    srcGroup.files.find((file) => file.path === 'src/a.ts').functions.map((fn) => fn.id),
    ['b', 'a']
  );
  const empty = srcGroup.files.find((file) => file.path === 'src/z.py');
  assert.equal(empty.functionCount, 0);
  assert.deepEqual(empty.functions, []);
  assert.equal(srcGroup.functionCount, 2);
  assert.equal(buildModuleTree([], 1, [{ path: 'package.json', size: 1, mtimeMs: 1, language: 'JSON' }])[0].files[0].functionCount, 0);
});

test('explorer file tree nests folders recursively and keeps expansion/scroll state', () => {
  const fns = [
    fnRecord({ id: 'app', name: 'App', filePath: 'frontend/src/app.ts', line: 3 }),
    fnRecord({ id: 'spec', name: 'spec', filePath: 'frontend/e2e/home.spec.ts', line: 1 }),
  ];
  const files = [
    { path: 'frontend/src/app.ts', size: 1, mtimeMs: 1, language: 'TypeScript' },
    { path: 'frontend/e2e/home.spec.ts', size: 1, mtimeMs: 1, language: 'TypeScript' },
    { path: 'frontend/package.json', size: 1, mtimeMs: 1, language: 'JSON' },
    { path: 'README.md', size: 1, mtimeMs: 1, language: 'Markdown' },
  ];
  const tree = buildExplorerFileTree(fns, files, ['frontend/src/assets', 'empty']);
  const names = tree.children.map((node) => node.name);
  assert.deepEqual(names, ['empty', 'frontend', 'README.md']);
  assert.equal(names.includes('frontend/e2e'), false);
  const frontend = tree.children.find((node) => node.name === 'frontend');
  assert.equal(frontend.kind, 'folder');
  assert.deepEqual(
    frontend.children.map((node) => node.name),
    ['e2e', 'src', 'package.json']
  );
  const src = frontend.children.find((node) => node.name === 'src');
  assert.deepEqual(src.children.map((node) => node.name), ['assets', 'app.ts']);
  assert.equal(treeFunctionCount(frontend), 2);
  assert.equal(functionCountBadgeLabel(0), null);
  assert.equal(functionCountBadgeLabel(-3), null);
  assert.equal(functionCountBadgeLabel(1), '1');
  assert.equal(functionCountBadgeLabel(1068), '1,068');
  const read = (relative) => readFileSync(join(root, relative), 'utf8');
  const treeSource = read('src/explorer/ModuleTree.tsx');
  assert.match(treeSource, /const folderBadge = functionCountBadgeLabel\(folderCount\)/);
  assert.match(treeSource, /const fileBadge = functionCountBadgeLabel\(fileCount\)/);
  assert.match(treeSource, /\{folderBadge \? \(/);
  assert.match(treeSource, /\{fileBadge \? \(/);
  assert.match(treeSource, /title=\{`\$\{folderCount\} function\$\{folderCount === 1 \? '' : 's'\}`\}/);
  assert.match(treeSource, /title=\{`\$\{fileCount\} function\$\{fileCount === 1 \? '' : 's'\}`\}/);
  assert.match(treeSource, /data-folder-function-count=\{folderCount\}/);
  assert.match(treeSource, /data-file-function-count=\{fileCount\}/);
  assert.equal(treeSource.includes('formatCount(treeFunctionCount(node))'), false);
  assert.equal(treeSource.includes('formatCount(node.functions.length)'), false);
  const folders = collectTreeFolderPaths(tree);
  assert.ok(folders.includes('frontend'));
  assert.ok(folders.includes('frontend/src/assets'));
  assert.deepEqual(ancestorFolderPaths('frontend/src/app.ts'), ['frontend', 'frontend/src']);
  assert.deepEqual(ancestorFolderPaths('frontend/src', true), ['frontend', 'frontend/src']);
  assert.equal(resolveInlineFolder(tree, 'frontend/src/assets'), 'frontend/src/assets');
  assert.equal(resolveInlineFolder(tree, 'frontend/src/missing'), 'frontend/src');
  assert.equal(resolveInlineFolder(tree, 'unknown'), '');

  assert.deepEqual(readExplorerTreeState('scope-a'), {
    folders: [],
    files: [],
    scrollTop: 0,
    initialized: false,
  });
  writeExplorerExpansion('scope-a', ['frontend'], ['frontend/src/app.ts']);
  writeExplorerScroll('scope-a', 145.4);
  assert.deepEqual(readExplorerTreeState('scope-a'), {
    folders: ['frontend'],
    files: ['frontend/src/app.ts'],
    scrollTop: 145,
    initialized: true,
  });
  writeExplorerExpansion('scope-a', ['frontend', 'frontend/src'], []);
  assert.equal(readExplorerTreeState('scope-a').scrollTop, 145);
  assert.deepEqual(readExplorerTreeState('scope-a').folders, ['frontend', 'frontend/src']);
  assert.deepEqual(readExplorerTreeState('scope-b').folders, []);
});

test('filesystem-first explorer shows files and creation with zero functions in every status', async () => {
  assert.equal(folderNameFromPath('work/demo/'), 'demo');
  assert.equal(folderNameFromPath('C:\\work\\demo'), 'demo'); // culture-allow: absolute path: test input for Windows folder names
  assert.equal(isInternalScopeId('project-abcdef0123456789'), true);
  assert.equal(isInternalScopeId('demo'), false);
  const internal = {
    id: 'project-abcdef0123456789',
    label: 'project-abcdef0123456789',
    rootDir: 'work/demo',
    compatibility: false,
  };
  assert.equal(workspaceLabel(internal), 'demo');
  assert.equal(workspacePathHint(internal), 'work/demo');
  assert.equal(workspaceWindowTitle(internal), 'demo \u2014 fnscope');
  assert.equal(workspaceWindowTitle(null), 'fnscope');
  assert.equal(workspaceLabel({ ...internal, label: 'orders', rootDir: '.' }), 'orders');
  assert.equal(workspaceSummaryLine(null, 0), '0 files');
  assert.equal(workspaceSummaryLine(0, 1), '0 functions \u00b7 1 file');

  const entry = `
    import React from 'react';
    import { renderToStaticMarkup } from 'react-dom/server';
    import Explorer from './src/explorer/Explorer';
    import CanvasStatus from './src/components/CanvasStatus';
    const scope = {
      id: 'project-abcdef0123456789',
      label: 'project-abcdef0123456789',
      rootDir: 'work/demo',
      compatibility: false,
    };
    const baseExplorer = {
      scope, search: '', onSearchChange: () => {}, searchRef: React.createRef(),
      selectedId: null, onSelect: () => {}, status: 'empty', error: null, onRetry: () => {},
      onCreateFile: async () => true, onCreateFolder: async () => true,
    };
    export function renderExplorer(props) {
      return renderToStaticMarkup(React.createElement(Explorer, { ...baseExplorer, ...props }));
    }
    export function renderCanvas(props) {
      return renderToStaticMarkup(React.createElement(CanvasStatus, {
        status: 'empty', scope, error: null, onRetry: () => {}, onNewProject: () => {},
        onOpenFolder: () => {}, openingFolder: false, desktop: true,
        onNewFile: () => {}, onNewFolder: () => {}, onAddSchema: () => {}, onAddDraft: () => {},
        ...props,
      }));
    }
  `;
  const outfile = join(outDir, 'filesystem-workspace-render.mjs');
  await build({
    stdin: { contents: entry, resolveDir: root, loader: 'tsx' },
    bundle: true,
    format: 'esm',
    platform: 'node',
    outfile,
    logLevel: 'silent',
    banner: {
      js: "import { createRequire as __createRequire } from 'node:module'; const require = __createRequire(import.meta.url);",
    },
  });
  const { renderExplorer, renderCanvas } = await import(pathToFileURL(outfile).href);
  const empty = renderExplorer({ graph: null, files: [], directories: [] });
  assert.match(empty, /data-explorer-workspace-label[^>]*title="work\/demo"[^>]*>demo</);
  assert.match(empty, /This folder is empty/);
  assert.equal(empty.includes('data-explorer-toolbar-new-file'), false);
  assert.equal(empty.includes('data-explorer-toolbar-new-folder'), false);
  assert.match(empty, /New file/);
  assert.match(empty, /New folder/);
  assert.doesNotMatch(empty, /No files yet|Waiting for the manifest|project-abcdef0123456789/);
  const headerSource = readFileSync(join(root, 'src/explorer/ExplorerHeader.tsx'), 'utf8');
  assert.equal(headerSource.includes('data-explorer-toolbar-new-file'), false);
  assert.equal(headerSource.includes('data-explorer-toolbar-new-folder'), false);

  const readme = { path: 'README.md', size: 12, mtimeMs: 1, language: 'Markdown' };
  for (const status of ['ready', 'empty']) {
    const html = renderExplorer({ graph: null, files: [readme], directories: [], status });
    assert.match(html, /data-file-row="README\.md"/, status);
    assert.match(html, /README\.md/, status);
    assert.match(html, /data-file-row="README\.md"[^>]*>/, status);
    assert.doesNotMatch(html, /This folder is empty/, status);
  }
  const nested = renderExplorer({
    graph: null,
    files: [readme, { path: '.agents/goals/GOAL.md', size: 20, mtimeMs: 2, language: 'Markdown' }],
    directories: ['.agents', '.agents/goals'],
    status: 'ready',
  });
  assert.match(nested, /data-folder-row="\.agents"/);
  assert.doesNotMatch(nested, /data-folder-function-count/);
  assert.doesNotMatch(nested, /data-file-function-count/);
  const agentsRow = nested.match(/<button[^>]*data-folder-row="\.agents"[\s\S]*?<\/button>/)?.[0] ?? '';
  assert.ok(agentsRow.includes('data-folder-row=".agents"'));
  assert.doesNotMatch(agentsRow, />0<\/span>/);
  const nestedTree = buildExplorerFileTree([], [
    readme,
    { path: '.agents/goals/GOAL.md', size: 20, mtimeMs: 2, language: 'Markdown' },
  ], ['.agents', '.agents/goals']);
  const agents = nestedTree.children.find((node) => node.name === '.agents');
  const goals = agents.children.find((node) => node.name === 'goals');
  assert.equal(goals.children[0].path, '.agents/goals/GOAL.md');

  const counted = renderExplorer({
    graph: graphOf([fnRecord({ id: 'app_fn', name: 'appFn', filePath: 'src/app.ts', line: 1 })]),
    files: [
      { path: 'src/app.ts', size: 10, mtimeMs: 1, language: 'TypeScript' },
      { path: 'src/empty.ts', size: 2, mtimeMs: 1, language: 'TypeScript' },
    ],
    directories: ['src'],
    status: 'ready',
  });
  assert.match(counted, /title="1 function"/);
  assert.match(counted, /data-folder-function-count="1"/);
  assert.equal(counted.includes('data-file-function-count="0"'), false);
  assert.equal(counted.includes('data-folder-function-count="0"'), false);
  assert.equal(counted.includes('data-file-function-count'), false);

  const canvas = renderCanvas({});
  assert.match(canvas, /This folder is ready/);
  assert.match(canvas, /New file/);
  assert.match(canvas, /New folder/);
  assert.match(canvas, /Open folder/);
  assert.match(canvas, /Add schema/);
  assert.match(canvas, /Add draft/);
  assert.doesNotMatch(canvas, /This scope is empty|manifest/);
});

test('languageForPath covers editor formats and env files', () => {
  assert.equal(languageForPath('src/app.tsx'), 'TSX');
  assert.equal(languageForPath('package.json'), 'JSON');
  assert.equal(languageForPath('README.md'), 'Markdown');
  assert.equal(languageForPath('Cargo.toml'), 'TOML');
  assert.equal(languageForPath('config.yaml'), 'YAML');
  assert.equal(languageForPath('styles.css'), 'CSS');
  assert.equal(languageForPath('index.html'), 'HTML');
  assert.equal(languageForPath('query.sql'), 'SQL');
  assert.equal(languageForPath('.env.example'), 'Env');
  assert.equal(languageForPath('unknown.zzz'), 'Other');
});

test('call-path trail helpers prepend, append, truncate and stop at the root', () => {
  const a = { id: 'a', label: 'a()' };
  const b = { id: 'b', label: 'b()' };
  const c = { id: 'c', label: 'c()' };

  assert.deepEqual(startTrail(crumbFor({ id: 'a', name: 'a' })), [a]);
  assert.deepEqual(prependCrumb([b, c], a), [a, b, c]);
  assert.deepEqual(appendCrumb([a], b), [a, b]);

  assert.deepEqual(truncateTrail([a, b, c], 1), [a, b]);
  assert.deepEqual(truncateTrail([a, b, c], 9), [a, b, c]);
  assert.deepEqual(truncateTrail([a], -1), [a]);

  assert.deepEqual(backTrail([a, b, c]), [a, b]);
  assert.deepEqual(backTrail([a]), [a]);

  assert.deepEqual(currentCrumb([a, b]), b);
  assert.equal(currentCrumb([]), null);
});

test('assistant neighbours are only direct resolved callers and callees', () => {
  const selected = fnRecord({
    id: 'target',
    name: 'target',
    calledBy: [
      { fnId: 'caller', name: 'caller', module: 'src/a.ts', callSite: 'src/a.ts:9' },
      { fnId: null, name: 'outside', module: 'ext', callSite: 'ext:1' },
      { fnId: 'caller', name: 'caller', module: 'src/a.ts', callSite: 'src/a.ts:9' },
    ],
    steps: [
      { id: 's1', callsFnId: 'callee' },
      { id: 's2', callsFnId: 'missing' },
    ],
  });
  const graph = graphOf([
    selected,
    fnRecord({ id: 'caller', name: 'caller' }),
    fnRecord({ id: 'callee', name: 'callee' }),
    fnRecord({ id: 'unrelated', name: 'unrelated' }),
  ]);

  assert.deepEqual(assistantNeighbours(graph, selected), [
    { id: 'caller', name: 'caller', kind: 'caller' },
    { id: 'callee', name: 'callee', kind: 'callee' },
  ]);
});

test('assistant context disclosure names every included part', () => {
  const base = {
    fnId: 'target',
    name: 'target',
    sourceIncluded: true,
    sourceTruncated: false,
    callers: 2,
    callees: 0,
    steps: 6,
    included: 1,
  };
  assert.equal(
    assistantContextLine(base),
    'Context sent: selected source \u00b7 2 callers \u00b7 0 callees \u00b7 6 steps \u00b7 1 neighbour source'
  );
  // Older servers omit the new fields; the line stays unchanged.
  assert.equal(assistantContextLine({ ...base, deduped: [], omittedInline: [] }), assistantContextLine(base));

  const spilled = {
    ...base,
    deduped: ['quoted `a.ts` lines 2 (already shown verbatim)', 'project target'],
    omittedInline: ['selected function `target`', 'goal workspace pointer'],
    spilled: { path: '/tmp/fnscope-spill/s3/context-s3.md', chars: 52000, lines: 900 },
  };
  const line = assistantContextLine(spilled);
  assert.match(line, /\u00b7 2 deduped/);
  assert.match(line, /\u00b7 2 spilled \u2192 context-s3\.md$/);
  const title = assistantContextTitle(spilled);
  assert.match(title, /Deduped: quoted `a\.ts` lines 2 \(already shown verbatim\); project target/);
  assert.match(title, /Omitted inline: selected function `target`; goal workspace pointer/);
  assert.match(title, /Spill file: \/tmp\/fnscope-spill\/s3\/context-s3\.md \(52000 chars, 900 lines\)/);
  assert.equal(assistantContextTitle(base), assistantContextLine(base));
  // Scope-only turns (0 callers, 0 steps) still disclose dedupe/omission/spill.
  assert.equal(hasContextDisclosure(base), true);
  const bare = { ...base, callers: 0, steps: 0, included: 0, sourceIncluded: false };
  assert.equal(hasContextDisclosure(bare), false);
  assert.equal(
    hasContextDisclosure({ ...bare, deduped: ['project target (scope context already shown)'] }),
    true
  );
  assert.equal(hasContextDisclosure({ ...bare, omittedInline: ['goal workspace pointer'] }), true);
  assert.equal(
    hasContextDisclosure({ ...bare, spilled: { path: '/tmp/x.md', chars: 1, lines: 1 } }),
    true
  );
  // The panel uses the predicate so scope-only summaries are not hidden.
  const panelSource = readFileSync(join(root, 'src/assistant/AssistantPanel.tsx'), 'utf8');
  assert.match(panelSource, /turn\.context && hasContextDisclosure\(turn\.context\)/);
});

test('working focus note is honest and skipped when the snapshot already names the target', () => {
  const snapshot = buildScreenSnapshot({
    view: 'map',
    terminalOpen: false,
    fn: { id: 'target', name: 'target', filePath: 'src/target.ts' },
    schemaIds: ['Order'],
    draftIds: ['dfn_checkout'],
    assistantOpen: true,
    drawerOpen: false,
    inspectorOpen: false,
    hasBlueprint: true,
    invokeMode: 'simulate',
    error: null,
  });
  const focus = { kind: 'function', id: 'target', name: 'target' };
  assert.equal(snapshotNamesFocus(snapshot, focus), true);
  assert.equal(agentFocusNote(focus, snapshot), '');
  assert.equal(snapshotNamesFocus(snapshot, { kind: 'schema', id: 'Order', name: 'Order' }), true);
  assert.equal(snapshotNamesFocus(snapshot, { kind: 'draft', id: 'dfn_checkout', name: 'checkout' }), true);
  assert.equal(snapshotNamesFocus(snapshot, null), false);
  const other = { kind: 'function', id: 'other', name: 'other' };
  assert.equal(snapshotNamesFocus(snapshot, other), false);
  const note = agentFocusNote(other, snapshot);
  assert.ok(
    note.startsWith(
      'Current working focus (set by the assistant\'s app.focus) is function "other" (other).'
    )
  );
  assert.ok(agentFocusNote(other, null).startsWith('Current working focus'));
  assert.equal(focusStaleForSelection(focus, 'target'), false);
  assert.equal(focusStaleForSelection(focus, 'other'), true);
  assert.equal(focusStaleForSelection(focus, null), false);
  assert.equal(focusStaleForSelection({ kind: 'schema', id: 'Order', name: 'Order' }, 'other'), false);
  const mentions = [{ seq: 1, id: 'step-1', label: 'Step 1', detail: 'Return x + 1' }];
  const focusText = assistantFocusText(mentions, focus, snapshot);
  assert.match(focusText, /^The user explicitly mentioned: Step 1 \(Return x \+ 1\)\./);
  assert.equal(focusText.includes('Current working focus'), false);
  assert.match(assistantFocusText(mentions, other, snapshot), /Current working focus/);
  assert.equal(assistantFocusText([], null, snapshot), '');
});

test('live operator HUD clamps positions, sizes and the drag threshold', () => {
  const viewport = { width: 1000, height: 800 };
  assert.equal(HUD_SIZE, 44);
  assert.equal(HUD_MARGIN, 12);
  assert.equal(HUD_DRAG_THRESHOLD, 4);
  assert.deepEqual(defaultHudPosition(viewport), {
    x: 1000 - HUD_SIZE - HUD_MARGIN,
    y: 800 - HUD_SIZE - HUD_MARGIN,
  });
  assert.deepEqual(clampHudPosition({ x: -20, y: -4 }, viewport), { x: 12, y: 12 });
  assert.deepEqual(clampHudPosition({ x: 5000, y: 5000 }, viewport), {
    x: 1000 - HUD_SIZE - HUD_MARGIN,
    y: 800 - HUD_SIZE - HUD_MARGIN,
  });
  assert.deepEqual(clampHudPosition({ x: 40.4, y: 88.6 }, viewport), { x: 40, y: 89 });
  assert.deepEqual(clampHudPosition({ x: 999, y: 999 }, { width: 20, height: 20 }), {
    x: HUD_MARGIN,
    y: HUD_MARGIN,
  });

  assert.equal(isHudDrag({ x: 0, y: 0 }, { x: 3, y: 0 }), false);
  assert.equal(isHudDrag({ x: 0, y: 0 }, { x: 0, y: -3 }), false);
  assert.equal(isHudDrag({ x: 0, y: 0 }, { x: 4, y: 0 }), true);
  assert.equal(isHudDrag({ x: 0, y: 0 }, { x: 3, y: 3 }), true);
  assert.equal(HUD_PANEL_MIN_RESIZE, 280);
  assert.equal(HUD_PANEL_MAX_RESIZE, 760);
  assert.equal(clampHudPanelWidth(0), 0);
  assert.equal(clampHudPanelWidth(-10), 0);
  assert.equal(clampHudPanelWidth(120), 280);
  assert.equal(clampHudPanelWidth(520), 520);
  assert.equal(clampHudPanelWidth(900), 760);
});

test('live operator panel stays attached to its checkpoint and inside the viewport', () => {
  const viewport = { width: 1000, height: 800 };
  assert.equal(HUD_PANEL_GAP, 8);
  assert.equal(HUD_PANEL_MIN_WIDTH, 160);
  assert.equal(HUD_PANEL_DESIRED_WIDTH, 420);
  assert.equal(HUD_PANEL_WIDE_WIDTH, 560);
  assert.equal(HUD_PANEL_MIN_ABOVE, 220);

  // Bottom-right default: panel sits to the left, bottom-aligned, growing upward.
  assert.deepEqual(hudPanelLayout({ x: 944, y: 744 }, 420, viewport), {
    alignRight: true,
    width: 420,
    placeBelow: false,
    maxHeight: 776,
  });
  // Left edge: flips to the right side instead of leaving the viewport.
  assert.deepEqual(hudPanelLayout({ x: 12, y: 744 }, 420, viewport), {
    alignRight: false,
    width: 420,
    placeBelow: false,
    maxHeight: 776,
  });
  // Near the top it hangs below the icon and limits height to the bottom margin.
  assert.deepEqual(hudPanelLayout({ x: 400, y: 100 }, 420, viewport), {
    alignRight: false,
    width: 420,
    placeBelow: true,
    maxHeight: 636,
  });
  // On a narrow viewport the panel shrinks to the side that has room.
  assert.deepEqual(hudPanelLayout({ x: 319, y: 544 }, 420, { width: 375, height: 600 }), {
    alignRight: true,
    width: 299,
    placeBelow: false,
    maxHeight: 576,
  });
});

test('live operator HUD yields to the full drawer', () => {
  assert.equal(hudVisible(true, false), true);
  assert.equal(hudVisible(true, true), false);
  assert.equal(hudVisible(false, false), false);
  assert.equal(hudVisible(false, true), false);
});

test('live operator presentation reuses the clean spoken summary', () => {
  assert.equal(hudPresentationText('## Done\n\n**Wired** `orders` to `checkout`.'), 'Done Wired orders to checkout.');
  assert.equal(hudPresentationText('```js\nconst a = 1;\n```'), '');
  assert.equal(hudPresentationText('   '), '');
  const long = hudPresentationText('x'.repeat(300));
  assert.equal(long.length, 240);
  assert.ok(long.endsWith('\u2026'));
});

test('live operator reply surface keeps replies readable and threads bounded', () => {
  const turns = [
    { id: 1, role: 'user', content: '  ' },
    { id: 2, role: 'user', content: 'create the endpoint' },
    { id: 3, role: 'assistant', content: 'Created **GET /**' },
    { id: 4, role: 'user', content: 'run it' },
    { id: 5, role: 'assistant', content: '' },
    { id: 6, role: 'assistant', content: 'HTTP 200' },
  ];
  assert.deepEqual(
    hudThreadTurns(turns, 3).map((turn) => turn.id),
    [3, 4, 6]
  );
  assert.deepEqual(
    hudThreadTurns(turns).map((turn) => turn.id),
    [2, 3, 4, 6]
  );
  assert.equal(hudReplyPreview('done\n\nready'), 'done ready');
  const preview = hudReplyPreview('word '.repeat(100), 40);
  assert.ok(preview.length <= 40);
  assert.ok(preview.endsWith('\u2026'));

  const read = (relative) => readFileSync(join(root, relative), 'utf8');
  const hud = read('src/assistant/LiveOperatorHud.tsx');
  const reply = read('src/assistant/LiveOperatorReply.tsx');
  const workbench = read('src/apiworkbench/ApiWorkbench.tsx');
  const css = read('src/input.css');
  const app = read('src/App.tsx');
  // Reply card lives in its own black-box module; no six-second auto-dismiss.
  assert.match(hud, /import \{ HudReplySurface \} from '\.\/LiveOperatorReply'/);
  assert.match(hud, /<HudReplySurface/);
  assert.match(hud, /data-live-reply-badge/);
  assert.match(hud, /setThreadOpen\(\(open\) => !open\)/);
  assert.equal(hud.includes('setDismissedId(reply.id), 6000'), false);
  assert.match(reply, /data-live-reply-surface/);
  assert.match(reply, /data-live-thread-toggle/);
  assert.match(reply, /aria-label="Dismiss reply"/);
  assert.match(reply, /data-live-thread/);
  assert.match(reply, /import ReactMarkdown from 'react-markdown'/);
  assert.match(reply, /remarkGfm/);
  assert.match(reply, /data-live-reply-markdown/);
  assert.match(reply, /data-live-thread-markdown/);
  assert.match(hud, /const replyText = showReply && reply \? reply\.content : ''/);
  assert.match(css, /\.assistant-markdown\.hud-markdown/);
  // The HUD, docked assistant and floating assistant sit above the full-screen workbench.
  assert.match(workbench, /document\.documentElement\.dataset\.apiWorkbench = 'true'/);
  assert.match(css, /html\[data-api-workbench='true'\] \[data-live-operator\] \{\s*z-index: 135;/);
  assert.match(css, /html\[data-panel-window\] \[data-live-operator\] \{\s*z-index: 135;/);
  assert.match(css, /html\[data-api-workbench='true'\] \.ws-assistant-dock\[data-open='true'\] \{[^}]*z-index: 135;/);
  assert.match(css, /html\[data-api-workbench='true'\] \[data-detachable-panel='assistant'\]\[data-panel-mode='floating'\] \{\s*z-index: 135;/);
  assert.equal(/html\[data-api-workbench='true'\][^{]*\{[^}]*z-index: 130/.test(css), false);
  assert.match(app, /\{ui\.liveOperatorEnabled && scope \? \(/);
  assert.equal(app.includes('!PANEL_WINDOW && ui.liveOperatorEnabled && scope'), false);
});

test('API workspace resolves its scope or falls back to a safe synthetic descriptor', () => {
  const existing = {
    id: 'project-1',
    label: 'Demo App',
    note: 'stored',
    rootDir: '/srv/demo',
    functionCount: 12,
    fileCount: 3,
    languages: [{ id: 'ts', label: 'TypeScript', fileCount: 3 }],
    available: true,
    invokeMode: 'http',
    defaultFunctionId: 'fn-1',
    compatibility: false,
  };
  const target = { scopeId: 'project-1', scopeLabel: 'Demo App' };
  assert.equal(resolveApiWorkspaceScope(target, [existing]), existing);

  const missing = resolveApiWorkspaceScope(
    { scopeId: 'project-2', scopeLabel: 'Other' },
    [existing]
  );
  assert.deepEqual(missing, {
    id: 'project-2',
    label: 'Other',
    note: '',
    rootDir: '',
    functionCount: 0,
    fileCount: 0,
    languages: [],
    available: true,
    invokeMode: null,
    defaultFunctionId: null,
    compatibility: false,
    removable: false,
  });
  assert.equal(resolveApiWorkspaceScope(target, null).id, 'project-1');
  assert.equal(resolveApiWorkspaceScope({ scopeId: '  ', scopeLabel: '' }, []).id, 'api-workspace');
});

test('detached API workspace parses its URL and bounded API rails hint scroll', () => {
  assert.equal(API_WORKSPACE_LABEL, 'fnscope-panel-api-workbench');
  assert.equal(parseApiWorkspaceWindow('?panel=assistant'), null);
  assert.equal(parseApiWorkspaceWindow('?workspace=api'), null);
  assert.deepEqual(
    parseApiWorkspaceWindow('?workspace=api&scope=project-1&label=Demo%20App'),
    { scopeId: 'project-1', scopeLabel: 'Demo App' }
  );
  assert.deepEqual(parseApiWorkspaceWindow('?workspace=api&scope=scope_x'), {
    scopeId: 'scope_x',
    scopeLabel: 'scope_x',
  });

  assert.deepEqual(apiRailScrollEdges(0, 100, 100), { up: false, down: false });
  assert.deepEqual(apiRailScrollEdges(0, 100, 240), { up: false, down: true });
  assert.deepEqual(apiRailScrollEdges(80, 100, 240), { up: true, down: true });
  assert.deepEqual(apiRailScrollEdges(140, 100, 240), { up: true, down: false });

  const read = (relative) => readFileSync(join(root, relative), 'utf8');
  const endpoints = read('src/apiworkbench/EndpointsTab.tsx');
  const scenarios = read('src/apiworkbench/ScenariosTab.tsx');
  const ui = read('src/apiworkbench/ui.tsx');
  const app = read('src/App.tsx');
  const topbar = read('src/components/TopBar.tsx');
  const provenance = read('src/components/ProvenanceStrip.tsx');
  const desktop = read('src/platform/desktop.ts');
  const workspaceWindow = read('src/apiworkbench/workspaceWindow.tsx');
  const workspaceAssistant = read('src/apiworkbench/workspaceAssistant.tsx');
  assert.match(endpoints, /RailScroll/);
  assert.match(endpoints, /max-h-\[260px\]/);
  assert.match(endpoints, /data-api-endpoints-routes-section/);
  assert.match(endpoints, /data-api-endpoints-scenarios-section/);
  assert.match(endpoints, /data-api-endpoints-variables-section/);
  assert.match(scenarios, /RailScroll/);
  assert.match(scenarios, /max-h-\[260px\]/);
  assert.match(scenarios, /data-api-scenarios-variables-section/);
  assert.match(ui, /export function RailScroll/);
  assert.match(ui, /data-api-rail-scroll-hint/);
  assert.match(ui, /scrollbar-width:none/);
  assert.match(ui, /animate-bounce/);
  assert.match(desktop, /PanelWindowSize/);
  assert.match(desktop, /width: size\.width \?\? 520/);
  assert.match(app, /<ApiWorkspaceWindow workspace=\{API_WORKSPACE\}/);
  assert.equal(app.includes('useApiWorkspace'), false);
  assert.equal(app.includes('apiWorkspace.overlay'), false);
  assert.match(workspaceWindow, /API_WORKSPACE_LABEL/);
  assert.match(workspaceWindow, /url\.searchParams\.set\('workspace', 'api'\)/);
  assert.match(workspaceWindow, /width: 1280, height: 860, minWidth: 900, minHeight: 600/);
  assert.match(workspaceWindow, /export function useApiWorkspace/);
  assert.match(workspaceWindow, /export function ApiWorkspaceControl/);
  assert.match(workspaceWindow, /data-api-workbench-trigger/);
  assert.match(workspaceWindow, /Waypoints/);
  assert.match(workspaceWindow, /API workspace/);
  assert.match(workspaceWindow, /createPortal\(overlay, document\.body\)/);
  assert.match(workspaceWindow, /export function ApiWorkspaceWindow/);
  assert.match(workspaceWindow, /closePanelWindow\(\)/);
  assert.match(workspaceWindow, /<ApiWorkspaceAssistant workspace=\{workspace\}>/);
  assert.match(workspaceWindow, /import \{ ApiWorkspaceAssistant \} from '\.\/workspaceAssistant'/);
  assert.match(workspaceAssistant, /fetchScopeList/);
  assert.match(workspaceAssistant, /resolveApiWorkspaceScope/);
  assert.match(workspaceAssistant, /<AssistantActionsProvider/);
  assert.match(workspaceAssistant, /<AssistantProvider/);
  assert.match(workspaceAssistant, /<LiveOperatorHud/);
  assert.match(workspaceAssistant, /className="ws-assistant-dock" data-open="true"/);
  assert.match(workspaceAssistant, /<AssistantPanel/);
  assert.match(workspaceAssistant, /setUiState\(\{ liveOperatorSpeakReplies: value \}\)/);
  assert.equal(topbar.includes('onOpenApiWorkbench'), false);
  assert.equal(topbar.includes('<ApiWorkbench'), false);
  assert.equal(topbar.includes("from '../apiworkbench'"), false);
  assert.equal(topbar.includes('API workbench'), false);
  assert.match(topbar, /data-titlebar-actions/);
  assert.match(topbar, /data-titlebar-tools/);
  assert.match(topbar, /data-titlebar-tools/);
  assert.match(provenance, /ApiWorkspaceControl/);
  assert.equal(provenance.includes('data-api-workbench-trigger'), false);
  assert.ok(
    provenance.indexOf('<ApiWorkspaceControl') > provenance.indexOf('<SourceControlTrigger'),
    'API workspace control stays at the far right of the status bar'
  );
});

test('load simulation sidebar groups request and profile controls with a labelled run button', () => {
  const load = readFileSync(join(root, 'src/apiworkbench/LoadTab.tsx'), 'utf8');
  assert.match(load, /data-load-sidebar/);
  assert.match(load, /data-load-request-section/);
  assert.match(load, /data-load-profile-section/);
  assert.match(load, /leftDefault: 360, leftMin: 300/);
  assert.match(load, /accentButtonClass/);
  assert.match(load, /Run load simulation/);
  assert.match(load, /data-load-empty/);
  assert.equal(load.includes('IconAction'), false);
});

test('desktop menu bar, shortcuts help and browser-behavior guards are wired', () => {
  assert.equal(shortcutLabel('Mod+K'), 'Ctrl+K');
  assert.equal(shortcutLabel('Mod+Shift+E'), 'Ctrl+Shift+E');
  assert.equal(shortcutTitle('Toggle terminal', 'Mod+J'), 'Toggle terminal (Ctrl+J)');
  assert.ok(SHORTCUT_CATALOG.length >= 15);
  assert.ok(SHORTCUT_CATALOG.some((entry) => entry.id === 'shortcuts' && entry.keys === 'Mod+/'));
  assert.ok(SHORTCUT_CATALOG.some((entry) => entry.id === 'search' && entry.keys === 'Mod+K'));

  const read = (relative) => readFileSync(join(root, relative), 'utf8');
  const menu = read('src/components/AppMenuBar.tsx');
  const help = read('src/components/ShortcutHelpDialog.tsx');
  const topbar = read('src/components/TopBar.tsx');
  const editor = read('src/components/FileEditor.tsx');
  const editorMenu = read('src/state/editorMenu.ts');
  const css = read('src/input.css');
  assert.match(menu, /data-app-menubar/);
  assert.match(menu, /label: 'File'/);
  assert.match(menu, /label: 'Edit'/);
  assert.match(menu, /label: 'View'/);
  assert.match(menu, /label: 'Help'/);
  assert.match(menu, /event\.key === 'F5'/);
  assert.match(menu, /key === 'r'/);
  assert.match(menu, /addEventListener\('contextmenu'/);
  assert.match(menu, /event\.preventDefault\(\)/);
  assert.match(menu, /fnscope:editor-menu/);
  assert.match(menu, /data-menu-item/);
  assert.match(menu, /shortcutLabel\(item\.shortcut\)/);
  assert.match(menu, /Mod\+Shift\+E/);
  assert.match(menu, /Mod\+Shift\+A/);
  assert.match(menu, /Mod\+Shift\+N/);
  assert.match(menu, /Mod\+O/);
  assert.match(menu, /Mod\+\//);
  assert.match(menu, /data-app-menu-trigger/);
  assert.match(menu, /data-app-menu-items/);
  assert.match(menu, /aria-expanded=\{expanded\}/);
  assert.match(menu, /ws-menu-panel/);
  assert.match(menu, /ws-menu-separator/);
  assert.match(help, /data-shortcut-help-dialog/);
  assert.match(help, /SHORTCUT_CATALOG/);
  assert.match(help, /shortcutLabel\(entry\.keys\)/);
  assert.match(help, /useFocusTrap/);
  assert.match(topbar, /<AppMenuBar/);
  assert.match(topbar, /<header[\s\S]*<AppMenuBar[\s\S]*<\/header>/);
  assert.match(topbar, /<BrandMark className="h-7 w-7 group-hover:hidden group-focus-visible:hidden" \/>/);
  assert.doesNotMatch(topbar, /ws-brand-text|>\s*fnscope\s*</);
  assert.equal(css.includes('ws-brand-text'), false);
  assert.match(topbar, /<ShortcutHelpDialog/);
  assert.match(topbar, /shortcutTitle\('Toggle the explorer', 'Mod\+Shift\+E'\)/);
  assert.match(topbar, /shortcutTitle\('Ask about the function, input or step you are looking at', 'Mod\+Shift\+A'\)/);
  assert.doesNotMatch(topbar, /aria-label="New project"/);
  assert.doesNotMatch(topbar, /aria-label="Open folder"/);
  assert.doesNotMatch(topbar, /aria-label="Terminal"/);
  assert.doesNotMatch(topbar, /FolderPlus|FolderOpen|<Terminal\b/);
  assert.equal(topbar.includes('ws-topbar-stack'), false);
  assert.match(editor, /useEditorMenuBridge/);
  assert.match(editorMenu, /fnscope:editor-menu/);
  assert.match(editorMenu, /saveRef\.current\(\)/);
  assert.match(editorMenu, /quoteRef\.current\(\)/);
  assert.match(css, /--ws-titlebar-h: 46px/);
  assert.equal(css.includes('--ws-menubar-h'), false);
  assert.match(css, /--ws-header-h: 46px/);
  assert.match(css, /\.ws-inline-menu\s*\{/);
  assert.match(css, /\.ws-menu-items\[data-open='true'\]/);
  assert.match(css, /@media \(min-width: 768px\)/);
  assert.equal(css.includes('.ws-menubar'), false);
  assert.equal(css.includes('.ws-topbar-stack'), false);
  assert.match(css, /html\[data-panel-window\] \.ws-topbar/);
  assert.match(css, /\.ws-theme-switch\s*\{/);
  assert.match(css, /\.ws-theme-switch\[aria-checked='true'\] \.ws-theme-switch-thumb/);
});

test('native shell menu commands map to real app actions and match Rust ids', () => {
  for (const command of NATIVE_MENU_COMMAND_IDS) {
    assert.ok(nativeMenuAction(command), command);
  }
  assert.equal(nativeMenuAction('quit-app'), null);
  assert.equal(nativeMenuAction('placeholder'), null);

  const calls = [];
  const events = [];
  const actions = {
    newProject: () => calls.push('new-project'),
    openFolder: () => calls.push('open-folder'),
    openFile: () => calls.push('open-file'),
    newFile: () => calls.push('new-file'),
    newFolder: () => calls.push('new-folder'),
    searchProject: () => calls.push('search-project'),
    renameActiveFile: () => calls.push('rename-active-file'),
    deleteActiveFile: () => calls.push('delete-active-file'),
    onChangeView: (view) => calls.push(`view:${view}`),
    toggleExplorer: () => calls.push('toggle-explorer'),
    toggleTerminal: () => calls.push('toggle-terminal'),
    toggleAssistant: () => calls.push('toggle-assistant'),
  };
  const dispatch = (name, detail) => events.push([name, detail]);
  for (const command of NATIVE_MENU_COMMAND_IDS) {
    assert.equal(runNativeMenuCommand(command, actions, dispatch), true, command);
  }
  assert.equal(runNativeMenuCommand('nope', actions, dispatch), false);
  assert.ok(calls.includes('new-project'));
  assert.ok(calls.includes('open-folder'));
  assert.ok(calls.includes('open-file'));
  assert.ok(calls.includes('new-file'));
  assert.ok(calls.includes('new-folder'));
  assert.ok(calls.includes('view:story'));
  assert.ok(calls.includes('view:node'));
  assert.ok(calls.includes('toggle-terminal'));
  assert.ok(events.some(([name, detail]) => name === 'fnscope:editor-menu' && detail === 'save'));
  assert.ok(events.some(([name, detail]) => name === 'fnscope:editor-menu' && detail === 'save-as'));
  assert.ok(events.some(([name, detail]) => name === 'fnscope:editor-menu' && detail === 'quote'));
  assert.ok(events.some(([name]) => name === 'fnscope:open-repo-search'));
  assert.ok(events.some(([name]) => name === 'fnscope:open-shortcuts'));

  const read = (relative) => readFileSync(join(root, relative), 'utf8');
  const menuRust = read('../apps/desktop/src-tauri/src/native_menu.rs');
  const mainRust = read('../apps/desktop/src-tauri/src/main.rs');
  const shellRust = read('../apps/desktop/src-tauri/src/shell.rs');
  const block = menuRust.match(/MENU_COMMAND_IDS: &\[&str\] = &\[([\s\S]*?)\];/);
  assert.ok(block, 'Rust menu id table exists');
  const rustIds = [...block[1].matchAll(/"([a-z0-9-]+)"/g)].map((match) => match[1]).sort();
  assert.deepEqual(rustIds, [...NATIVE_MENU_COMMAND_IDS].sort());
  assert.match(menuRust, /Submenu::new\(app, "File"/);
  assert.match(menuRust, /Submenu::new\(app, "Edit"/);
  assert.match(menuRust, /Submenu::new\(app, "View"/);
  assert.match(menuRust, /HELP_SUBMENU_ID/);
  assert.match(menuRust, /WINDOW_SUBMENU_ID/);
  assert.match(menuRust, /cfg\(target_os = "macos"\)/);
  assert.match(menuRust, /CmdOrCtrl\+Shift\+N/);
  assert.match(menuRust, /CmdOrCtrl\+O/);
  assert.match(menuRust, /CmdOrCtrl\+S/);
  assert.match(menuRust, /PredefinedMenuItem::quit/);
  assert.match(menuRust, /PredefinedMenuItem::close_window/);
  assert.match(menuRust, /handle_menu_event/);
  assert.doesNotMatch(menuRust, /"(placeholder|todo|coming soon)"/i);
  assert.match(mainRust, /on_menu_event/);
  assert.match(mainRust, /app\.set_menu\(menu\)\?/);
  assert.match(mainRust, /DragDropEvent::Drop/);
  assert.match(mainRust, /RunEvent::Opened/);
  assert.match(mainRust, /RunEvent::Reopen/);
  assert.match(mainRust, /tauri_plugin_single_instance::init/);
  assert.match(mainRust, /handle_second_instance/);
  assert.match(shellRust, /blocking_pick_file/);
  assert.match(shellRust, /blocking_save_file/);
  assert.match(shellRust, /set_title/);
  assert.match(shellRust, /OPEN_PATH_EVENT/);

  const app = read('src/App.tsx');
  const hook = read('src/platform/useNativeShell.ts');
  const desktop = read('src/platform/desktop.ts');
  const menu = read('src/components/AppMenuBar.tsx');
  const topbar = read('src/components/TopBar.tsx');
  const saveAs = read('src/files/saveAs.ts');
  assert.match(app, /useNativeShell\(/);
  assert.match(app, /workspaceWindowTitle\(scope\)/);
  assert.match(app, /openWorkspaceDetailed\(target\)/);
  assert.match(hook, /set_main_window_title/);
  assert.match(hook, /take_pending_open_path/);
  assert.match(hook, /listenNativeMenuCommands/);
  assert.match(hook, /listenNativeOpenPath/);
  assert.match(hook, /runNativeMenuCommand/);
  assert.match(desktop, /fnscope-menu-command/);
  assert.match(desktop, /fnscope-open-path/);
  assert.match(menu, /if \(isMacDesktop\(\)\) return null/);
  assert.equal(menu.includes('if (isDesktopShell()) return null'), false);
  assert.match(topbar, /fnscope:open-shortcuts/);
  assert.match(saveAs, /save_file_as/);
});

test('zed single-row header hides Goal/Skills nav and exposes theme switch and status workspace triggers', async () => {
  const read = (relative) => readFileSync(join(root, relative), 'utf8');
  const topbar = read('src/components/TopBar.tsx');
  const menu = read('src/components/AppMenuBar.tsx');
  const themeSwitch = read('src/components/ThemeSwitch.tsx');
  const dialog = read('src/goals/GoalDialog.tsx');
  const app = read('src/App.tsx');
  const explorer = read('src/explorer/Explorer.tsx');
  const strip = read('src/components/ProvenanceStrip.tsx');

  assert.match(themeSwitch, /role="switch"/);
  assert.match(themeSwitch, /aria-checked=\{checked\}/);
  assert.match(themeSwitch, /aria-label=\{`Dark theme \(\$\{shortcutLabel\(THEME_SHORTCUT\)\}\)`\}/);
  assert.match(themeSwitch, /title=\{shortcutTitle\(`Switch to \$\{nextPalette\} palette`, THEME_SHORTCUT\)\}/);
  assert.match(themeSwitch, /ws-theme-switch-thumb/);
  assert.match(topbar, /import ThemeSwitch from '\.\/ThemeSwitch'/);
  assert.match(topbar, /<ThemeSwitch checked=\{theme === 'graphite'\} onChange=\{toggleTheme\} \/>/);
  assert.doesNotMatch(topbar, /aria-pressed=\{theme === 'graphite'\}/);
  assert.equal(topbar.includes('Workspace menu'), false);
  assert.equal(topbar.includes('onOpenWorkspace'), false);
  assert.match(strip, /data-workspace-trigger/);
  assert.match(strip, /onOpenWorkspace\?:/);
  assert.match(strip, /PanelsTopLeft/);
  assert.equal(strip.includes('MessageSquare'), false);
  assert.match(strip, /<ApiWorkspaceControl scope=\{scope\} \/>[\s\S]*data-workspace-trigger/);
  assert.match(strip, /data-workspace-trigger[\s\S]*h-\[22px\] w-\[22px\]/);
  assert.equal(strip.includes('data-workspace-types-trigger'), false);
  assert.equal(strip.includes('data-workspace-plan-trigger'), false);
  assert.equal(strip.includes('Types / Models'), false);
  assert.equal(strip.includes('Plan by patch'), false);

  // Header scope + call path are compact inline chrome like Zed's git chip.
  const scopeSwitcher = read('src/components/ScopeSwitcher.tsx');
  assert.match(scopeSwitcher, /flex h-6 items-center gap-1 rounded px-1\.5/);
  assert.match(scopeSwitcher, /max-w-\[132px\].*text-\[11\.5px\]/);
  assert.equal(scopeSwitcher.includes('rounded-md border border-line bg-panel'), false);
  const breadcrumb = read('src/components/BreadcrumbBar.tsx');
  assert.match(breadcrumb, /flex h-6 max-w-\[168px\].*font-mono text-\[11px\]/);
  assert.equal(breadcrumb.includes('border-accent/25 bg-accent/10 text-accent'), false);

  // File / Edit / View / Help live inline in the header with a narrow-width trigger.
  assert.match(menu, /label: 'File'/);
  assert.match(menu, /label: 'Edit'/);
  assert.match(menu, /label: 'View'/);
  assert.match(menu, /label: 'Help'/);
  assert.match(menu, /label: 'Open folder'/);
  assert.match(menu, /label: 'Toggle terminal'/);
  assert.match(menu, /label: 'New file in explorer'/);
  assert.match(menu, /label: 'New folder in explorer'/);
  assert.match(menu, /edit-sep-1/);
  assert.match(menu, /event\.key !== 'Escape'/);
  assert.match(menu, /pointerdown/);
  assert.match(menu, /setExpanded\(false\)/);

  // File-menu creation reveals a collapsed sidebar before the inline input opens.
  assert.match(menu, /if \(!sidebarOpen\) onToggleSidebar\(\)/);
  assert.match(menu, /openExplorerNew\('file'\)/);
  assert.match(menu, /openExplorerNew\('folder'\)/);
  assert.match(explorer, /fnscope:explorer-new-file/);
  assert.match(explorer, /fnscope:explorer-new-folder/);
  assert.match(explorer, /<ExplorerContextMenu/);
  assert.match(explorer, /onNewFile=/);
  assert.match(explorer, /onNewFolder=/);

  // Goal and Skills tabs are gone; their server data still loads for Plan by patch.
  assert.match(dialog, /\['annotations', 'Annotations', MessageSquare\]/);
  assert.match(dialog, /\['types', 'Types \/ Models', Boxes\]/);
  assert.match(dialog, /\['plan', 'Plan by patch', Layers\]/);
  assert.equal(dialog.includes("'goal', 'Goal'"), false);
  assert.equal(dialog.includes("'skill', 'Skills'"), false);
  assert.equal(dialog.includes('fnscope-goal-tab-goal'), false);
  assert.equal(dialog.includes('fnscope-goal-tab-skill'), false);
  assert.equal(dialog.includes('Goal workspace'), false);
  assert.match(dialog, /fetchGoals\(scope\)/);
  assert.match(dialog, /fetchSkills\(scope\)/);
  assert.match(dialog, /fetchPlans\(scope\)/);
  assert.match(dialog, /<PlanTab/);
  assert.match(dialog, /initialTab = 'annotations'/);
  assert.match(app, /useState<WorkspaceTab>\('annotations'\)/);
  assert.match(app, /onOpenWorkspace=\{/);
  assert.match(app, /openWorkspaceTab\('annotations'\)/);
  assert.equal(app.includes('onOpenTypes'), false);
  assert.equal(app.includes('onOpenPlan'), false);

  const entry = `
    import React from 'react';
    import { renderToStaticMarkup } from 'react-dom/server';
    import ThemeSwitch from './src/components/ThemeSwitch';
    export function render(props) {
      return renderToStaticMarkup(React.createElement(ThemeSwitch, props));
    }
  `;
  const outfile = join(outDir, 'theme-switch-render.mjs');
  await build({
    stdin: { contents: entry, resolveDir: root, loader: 'tsx' },
    bundle: true,
    format: 'esm',
    platform: 'node',
    outfile,
    logLevel: 'silent',
    banner: {
      js: "import { createRequire as __createRequire } from 'node:module'; const require = __createRequire(import.meta.url);",
    },
  });
  const { render } = await import(pathToFileURL(outfile).href);
  const off = render({ checked: false, onChange: () => {} });
  const on = render({ checked: true, onChange: () => {} });
  assert.match(off, /role="switch"/);
  assert.match(off, /aria-checked="false"/);
  assert.match(off, /aria-label="Dark theme \(Ctrl\+Shift\+T\)"/);
  assert.match(off, /title="Switch to Graphite palette \(Ctrl\+Shift\+T\)"/);
  assert.match(off, /data-theme-switch/);
  assert.match(on, /aria-checked="true"/);
  assert.match(on, /title="Switch to Paper palette \(Ctrl\+Shift\+T\)"/);

  const headerEntry = `
    import React from 'react';
    import { renderToStaticMarkup } from 'react-dom/server';
    import { ThemeProvider } from './src/components/ThemeProvider';
    import TopBar from './src/components/TopBar';
    export function render(props) {
      return renderToStaticMarkup(React.createElement(ThemeProvider, null, React.createElement(TopBar, props)));
    }
  `;
  const headerOut = join(outDir, 'topbar-render.mjs');
  await build({
    stdin: { contents: headerEntry, resolveDir: root, loader: 'tsx' },
    bundle: true,
    format: 'esm',
    platform: 'node',
    outfile: headerOut,
    logLevel: 'silent',
    banner: {
      js: "import { createRequire as __createRequire } from 'node:module'; const require = __createRequire(import.meta.url);",
    },
  });
  const { render: renderTopBar } = await import(pathToFileURL(headerOut).href);
  const html = renderTopBar({
    scopes: [],
    activeScope: null,
    onSelectScope: () => {},
    onRemoveScope: () => {},
    removingScopeId: null,
    scopeMenuDisabled: true,
    view: 'story',
    onChangeView: () => {},
    trail: [],
    onSelectTrail: () => {},
    functions: [],
    onSelectFunction: () => {},
    onBack: () => {},
    backDisabled: true,
    sidebarOpen: true,
    onToggleSidebar: () => {},
    assistantOpen: false,
    onToggleAssistant: () => {},
    onToggleTerminal: () => {},
    desktop: false,
    openingFolder: false,
    onOpenFolder: () => {},
    onNewProject: () => {},
  });
  assert.match(html, /data-titlebar/);
  assert.match(html, /data-brand-mark="target-eye"/);
  assert.match(html, /src="data:image\/png;base64,/);
  assert.doesNotMatch(html, /ws-brand-text|>\s*fnscope\s*</);
  const iconAt = html.indexOf('data-brand-mark="target-eye"');
  const menusAt = html.indexOf('data-app-menubar');
  const scopeAt = html.indexOf('aria-haspopup="dialog"');
  const backAt = html.indexOf('Back in call path');
  assert.ok(iconAt >= 0 && menusAt > iconAt && scopeAt > menusAt && backAt > scopeAt);
  assert.match(html, /data-app-menubar/);
  assert.match(html, /data-app-menu="file"[^>]*>File<\/button>/);
  assert.match(html, /data-app-menu="edit"[^>]*>Edit<\/button>/);
  assert.match(html, /data-app-menu="view"[^>]*>View<\/button>/);
  assert.match(html, /data-app-menu="help"[^>]*>Help<\/button>/);
  assert.match(html, /data-app-menu-trigger/);
  assert.match(html, /role="switch"/);
  assert.match(html, /aria-checked="false"/);
  assert.doesNotMatch(html, /aria-label="Workspace menu"/);
  assert.doesNotMatch(html, /data-workspace-trigger/);
  assert.doesNotMatch(html, /aria-label="New project"/);
  assert.doesNotMatch(html, /aria-label="Open folder"/);
  assert.doesNotMatch(html, /aria-label="Terminal"/);
  assert.equal(html.includes('ws-menubar'), false);
  assert.equal(html.includes('ws-topbar-stack'), false);
});

test('target-eye brand mark stays unified across header favicon and desktop icon assets', () => {
  const read = (relative) => readFileSync(join(root, relative), 'utf8');
  const pngSize = (buffer) => {
    assert.deepEqual([...buffer.subarray(0, 8)], [137, 80, 78, 71, 13, 10, 26, 10]);
    return [buffer.readUInt32BE(16), buffer.readUInt32BE(20)];
  };
  const decodeDataUrl = (text) => {
    const match = text.match(/data:image\/png;base64,([A-Za-z0-9+/=]+)/);
    assert.ok(match, 'missing PNG data URL');
    return Buffer.from(match[1], 'base64');
  };

  const brand = read('src/components/BrandMark.tsx');
  const asset = read('src/components/brandMarkAsset.ts');
  assert.match(brand, /BRAND_MARK_DATA_URL/);
  assert.match(brand, /data-brand-mark="target-eye"/);
  assert.doesNotMatch(brand, /<svg|function graph/);
  assert.ok(asset.includes("data:image/png;base64,"));
  const headerBytes = decodeDataUrl(asset);
  assert.deepEqual(pngSize(headerBytes), [128, 128]);

  const index = read('index.html');
  assert.match(index, /rel="icon"[\s\S]*type="image\/png"[\s\S]*data:image\/png;base64,/);
  assert.equal(index.includes('ef7a2b'), false);
  assert.deepEqual(pngSize(decodeDataUrl(index)), [64, 64]);

  const desktopSource = join(root, '../apps/desktop/src-tauri/icon-source.png');
  assert.equal(existsSync(join(root, '../apps/desktop/src-tauri/icon-source.svg')), false);
  assert.deepEqual(pngSize(readFileSync(desktopSource)), [1024, 1024]);
  const iconsDir = join(root, '../apps/desktop/src-tauri/icons');
  for (const [name, size] of [
    ['32x32.png', 32],
    ['128x128.png', 128],
    ['128x128@2x.png', 256],
    ['icon.png', 512],
  ]) {
    assert.deepEqual(pngSize(readFileSync(join(iconsDir, name))), [size, size], name);
  }
  const ico = readFileSync(join(iconsDir, 'icon.ico'));
  assert.equal(ico.readUInt16LE(0), 0);
  assert.equal(ico.readUInt16LE(2), 1);
  const icoCount = ico.readUInt16LE(4);
  assert.equal(icoCount, 7);
  assert.ok([...Array(icoCount)].some((_, i) => ico[6 + i * 16] === 0 && ico[6 + i * 16 + 1] === 0));
  const icns = readFileSync(join(iconsDir, 'icon.icns'));
  assert.equal(icns.subarray(0, 4).toString('ascii'), 'icns');
  for (const kind of ['icp4', 'icp5', 'icp6', 'ic07', 'ic08', 'ic09', 'ic10']) {
    assert.ok(icns.includes(kind), `missing ICNS chunk ${kind}`);
  }
  const config = read('../apps/desktop/src-tauri/tauri.conf.json');
  for (const icon of ['32x32.png', '128x128.png', '128x128@2x.png', 'icon.png', 'icon.icns', 'icon.ico']) {
    assert.ok(config.includes(`icons/${icon}`), `tauri config missing ${icon}`);
    assert.ok(readFileSync(join(iconsDir, icon)).length > 0, `empty icon ${icon}`);
  }
});

test('repository search modal normalizes matches and is wired from explorer and Edit menu', () => {
  assert.deepEqual(
    normalizeRepoSearchResult({
      ok: true,
      matches: [
        { path: 'src/a.ts', line: '4', text: 'const x = 1' },
        { path: '', line: 1, text: 'bad' },
        null,
      ],
      truncated: true,
      scannedFiles: 7,
    }),
    {
      matches: [{ path: 'src/a.ts', line: 4, text: 'const x = 1' }],
      truncated: true,
      scannedFiles: 7,
    }
  );
  assert.throws(() => normalizeRepoSearchResult({ ok: false }));

  const read = (relative) => readFileSync(join(root, relative), 'utf8');
  const api = read('src/files/repoSearchApi.ts');
  const modal = read('src/files/RepoSearchModal.tsx');
  const explorer = read('src/explorer/Explorer.tsx');
  const results = read('src/explorer/ExplorerSearchResults.tsx');
  const menu = read('src/components/AppMenuBar.tsx');
  const shortcuts = read('src/state/shortcuts.ts');
  assert.match(api, /requestJsonDetailed/);
  assert.match(api, /\/search\?/);
  assert.match(modal, /data-repo-search-dialog/);
  assert.match(modal, /data-repo-search-input/);
  assert.match(modal, /data-repo-search-result/);
  assert.match(modal, /data-repo-search-file/);
  assert.match(modal, /openMatch\(file\.rows\[0\]\.match\)/);
  assert.match(modal, /searchRepository/);
  assert.match(modal, /useFocusTrap/);
  assert.equal(explorer.includes('ExplorerSearchButton'), false);
  assert.throws(() => read('src/explorer/ExplorerSearchButton.tsx'));
  assert.match(explorer, /<ExplorerSearchResults/);
  assert.match(results, /data-explorer-content-match/);
  assert.match(results, /searchRepository/);
  assert.match(explorer, /fnscope:open-repo-search/);
  assert.match(explorer, /<RepoSearchModal/);
  assert.match(explorer, /startLine: line, endLine: line/);
  assert.match(menu, /fnscope:open-repo-search/);
  assert.match(menu, /Mod\+Shift\+F/);
  assert.match(menu, /Search in repository/);
  assert.match(shortcuts, /repo-search/);
  assert.match(shortcuts, /Search in repository/);
});

test('workbench live context is a bounded index with selection and on-demand detail', () => {
  const selection = {
    ...EMPTY_WORKBENCH_SELECTION,
    endpointId: 'ep_1',
    endpointDirty: true,
    draftMethod: 'POST',
    draftPath: '/bookStay',
    draftBodyChars: 94,
  };
  const endpoints = [
    {
      id: 'ep_1',
      name: 'Book stay',
      method: 'POST',
      path: '/bookStay',
      description: '',
      headers: [{ key: 'X-Secret', value: 'v', enabled: true }],
      body: `{"long":"${'x'.repeat(500)}"}`,
      authProfileId: 'auth_1',
      createdAt: '',
      updatedAt: '',
    },
  ];
  const scenarios = [
    {
      id: 'sc_1',
      name: 'Happy path stay',
      description: '',
      steps: [
        { id: 's1', name: 'health', method: 'GET', path: '/', headers: [], body: 'secret body text', captures: [], assertions: [] },
        { id: 's2', name: 'book', method: 'POST', path: '/bookStay', headers: [], body: 'secret body text', captures: [], assertions: [] },
      ],
      createdAt: '',
      updatedAt: '',
    },
  ];
  const input = {
    scopeLabel: 'testfnscope',
    tab: 'endpoints',
    baseUrl: 'http://127.0.0.1:3000',
    variables: { baseUrl: 'http://127.0.0.1:3000' },
    endpoints,
    scenarios,
    authProfiles: [{ id: 'auth_1', name: 'Staff', kind: 'bearer', secretSet: true, createdAt: '', updatedAt: '' }],
    reports: {
      sc_1: {
        ok: false,
        passedSteps: 1,
        failedSteps: 1,
        skippedSteps: 0,
        assertionsPassed: 0,
        assertionsFailed: 1,
        durationMs: 16,
        totalSteps: 2,
        variables: {},
        steps: [
          { id: 's1', name: 'health', method: 'GET', path: '/', state: 'failed', status: 200, durationMs: 2, error: 'status eq 200 failed', assertions: [], captures: {} },
        ],
      },
    },
    loadReport: null,
    liveOperatorEnabled: true,
    selection,
  };
  const note = buildWorkbenchContext(input);
  assert.ok(note.length <= MAX_WORKBENCH_CONTEXT_CHARS);
  assert.match(note, /API workbench live context/);
  assert.match(note, /you are in the API workbench/);
  assert.match(note, /bookStay/);
  assert.match(note, /Happy path stay/);
  assert.match(note, /"endpointId":"ep_1"/);
  assert.match(note, /"failedStep":"GET \/: status eq 200 failed"/);
  assert.equal(note.includes('secret body text'), false);
  assert.equal(note.includes('X-Secret'), false);
  assert.equal(note.includes('xxxxxx'), false);

  // Selection store dedups identical writes and notifies only on change.
  let calls = 0;
  const off = subscribeWorkbenchSelection(() => { calls += 1; });
  setWorkbenchSelection({ endpointId: 'ep_2' });
  setWorkbenchSelection({ endpointId: 'ep_2' });
  assert.equal(getWorkbenchSelection().endpointId, 'ep_2');
  assert.equal(calls, 1);
  off();
  setWorkbenchSelection({ endpointId: 'ep_3' });
  assert.equal(calls, 1);
  setWorkbenchSelection({ ...EMPTY_WORKBENCH_SELECTION });

  // Large input truncation stays structurally valid JSON.
  const manyEndpoints = Array.from({ length: 60 }, (_, index) => ({
    id: `ep_${index}`,
    name: `Endpoint number ${index} with a long label`,
    method: 'GET',
    path: `/path/${index}/resource`,
    description: '',
    headers: [],
    body: 'secret body',
    authProfileId: null,
    createdAt: '',
    updatedAt: '',
  }));
  const manyScenarios = Array.from({ length: 40 }, (_, index) => ({
    id: `sc_${index}`,
    name: `Scenario ${index} with a long name`,
    description: '',
    steps: [
      { id: `s_${index}`, name: 'step', method: 'GET', path: '/very/long/path/for/truncation', headers: [], body: 'secret body', captures: [], assertions: [] },
    ],
    createdAt: '',
    updatedAt: '',
  }));
  const large = buildWorkbenchContext({ ...input, endpoints: manyEndpoints, scenarios: manyScenarios });
  assert.ok(large.length <= MAX_WORKBENCH_CONTEXT_CHARS);
  const jsonStart = large.indexOf(': {') + 2;
  const parsed = JSON.parse(large.slice(jsonStart));
  assert.equal(parsed.open, true);
  assert.ok(Array.isArray(parsed.endpoints));
  assert.equal(large.includes('secret body'), false);

  // clear resets selection; undefined patch values are ignored.
  setWorkbenchSelection({ endpointId: 'ep_x' });
  clearWorkbenchContext();
  assert.equal(getWorkbenchSelection().endpointId, '');
  setWorkbenchSelection({ endpointId: 'ep_y' });
  setWorkbenchSelection({ endpointId: undefined });
  assert.equal(getWorkbenchSelection().endpointId, 'ep_y');
  clearWorkbenchContext();

  const source = (relative) => readFileSync(join(root, relative), 'utf8');
  const endpointsTab = source('src/apiworkbench/EndpointsTab.tsx');
  const scenariosTab = source('src/apiworkbench/ScenariosTab.tsx');
  const workbench = source('src/apiworkbench/ApiWorkbench.tsx');
  assert.match(endpointsTab, /setWorkbenchSelection\(\{/);
  assert.match(scenariosTab, /setWorkbenchSelection\(\{ scenarioId: active\?\.id/);
  assert.match(workbench, /selection: workbenchSelection/);
  assert.match(workbench, /if \(loading \|\| error\) \{ setWorkbenchContext\(''\); return; \}/);
});

test('live operator reply picks the newest answer and only consent chips', () => {
  const turns = [
    { id: 1, role: 'user', content: 'first' },
    {
      id: 2,
      role: 'assistant',
      content: 'answer',
      actions: [
        { id: 'action-0', status: 'done' },
        { id: 'action-1', status: 'confirmation-required' },
        { id: 'action-2', status: 'queued' },
      ],
    },
    { id: 3, role: 'user', content: 'again' },
  ];
  const reply = latestReply(turns);
  assert.equal(reply.id, 2);
  assert.deepEqual(
    pendingChips(reply).map((chip) => chip.id),
    ['action-1']
  );
  assert.deepEqual(pendingChips({ id: 4, role: 'assistant', content: 'plain' }), []);
  assert.equal(latestReply([{ id: 5, role: 'user', content: 'only' }]), null);
  assert.equal(latestReply([]), null);
  assert.deepEqual(pendingChips(null), []);
});

test('live operator expand targets the latest persisted reply seq', () => {
  assert.equal(latestReplySeq([]), null);
  assert.equal(latestReplySeq([{ id: 1, role: 'user', content: 'q', seq: 4 }]), null);
  assert.equal(
    latestReplySeq([
      { id: 1, role: 'user', content: 'q', seq: 4 },
      { id: 2, role: 'assistant', content: 'a', seq: 5 },
      { id: 3, role: 'user', content: 'again', seq: 6 },
    ]),
    5
  );
  assert.equal(latestReplySeq([{ id: 2, role: 'assistant', content: 'local' }]), null);
});

test('hydrated turns keep seq and rebuild chips at the stopped confirmation', () => {
  const view = {
    id: 'as_1',
    scopeId: 'project',
    createdAt: '',
    updatedAt: '',
    compactionMode: 'deterministic',
    tokenCeiling: 50000,
    focusSeq: 0,
    cultureNotes: '',
  };
  const messages = [
    { id: 'am1', seq: 1, ref: 'm1', role: 'user', content: 'first', status: 'complete', createdAt: '' },
    {
      id: 'am2',
      seq: 2,
      ref: 'm2',
      role: 'assistant',
      content: 'done answer',
      status: 'complete',
      actions: [{ verb: 'ui', action: 'switchView', args: { view: 'map' } }],
      createdAt: '',
    },
    { id: 'am3', seq: 3, ref: 'm3', role: 'user', content: 'second', status: 'complete', createdAt: '' },
    {
      id: 'am4',
      seq: 4,
      ref: 'm4',
      role: 'assistant',
      content: 'waiting',
      status: 'awaiting_confirmation',
      actions: [
        { verb: 'ui', action: 'switchView', args: { view: 'split' } },
        { verb: 'terminal', action: 'run', args: { command: 'npm test' } },
        { verb: 'ui', action: 'closeDrawer', args: {} },
      ],
      createdAt: '',
    },
  ];

  const hydrated = hydrateConversation({ session: view, messages });
  assert.equal(hydrated.focusSeq, 0);
  assert.equal(hydrated.nextId, 5);
  assert.deepEqual(
    hydrated.turns.map((turn) => [turn.id, turn.seq, turn.role, turn.status]),
    [
      [1, 1, 'user', 'complete'],
      [2, 2, 'assistant', 'complete'],
      [3, 3, 'user', 'complete'],
      [4, 4, 'assistant', 'awaiting_confirmation'],
    ]
  );
  assert.deepEqual(
    hydrated.turns[1].actions.map((chip) => chip.status),
    ['done']
  );
  assert.deepEqual(
    hydrated.turns[3].actions.map((chip) => chip.status),
    ['queued', 'queued', 'queued']
  );
  assert.ok(
    hydrated.turns[3].actions.every((chip) => chip.message.startsWith('Historical action')),
    'pre-bridge archived chips are read-only history'
  );

  // Clear Working Focus hides archived turns without deleting them.
  const focused = hydrateConversation({ session: { ...view, focusSeq: 3 }, messages });
  assert.deepEqual(focused.turns.map((turn) => turn.seq), [4]);
  assert.equal(focused.focusSeq, 3);
  assert.equal(focused.nextId, 5);

  // A malformed envelope is dropped and an interrupted turn shows no chips.
  const dirty = hydrateConversation({
    session: view,
    messages: [
      {
        id: 'am9',
        seq: 9,
        ref: 'm9',
        role: 'assistant',
        content: 'partial',
        status: 'interrupted',
        actions: [{ verb: 'terminal' }],
        createdAt: '',
      },
    ],
  });
  assert.deepEqual(dirty.turns[0].actions, undefined);
  assert.deepEqual(restoreActionChips(undefined, 'complete'), []);
});

test('hydration keeps an in-progress streaming turn so pending approvals survive reload', () => {
  const view = {
    id: 'as1',
    scopeId: 'project-aa4316ec85a1a5c7',
    createdAt: '',
    updatedAt: '',
    compactionMode: 'deterministic',
    tokenCeiling: 50000,
    focusSeq: 0,
  };
  const hydrated = hydrateConversation({
    session: view,
    messages: [
      { id: 'am5', seq: 5, ref: 'm5', role: 'user', content: 'go', status: 'complete', createdAt: '' },
      {
        id: 'am6',
        seq: 6,
        ref: 'm6',
        role: 'assistant',
        content: '',
        status: 'streaming',
        createdAt: '',
      },
      {
        id: 'am7',
        seq: 7,
        ref: 'm7',
        role: 'assistant',
        content: '',
        status: 'interrupted',
        createdAt: '',
      },
    ],
  });
  assert.deepEqual(
    hydrated.turns.map((turn) => [turn.seq, turn.role, turn.status]),
    [
      [5, 'user', 'complete'],
      [6, 'assistant', 'streaming'],
      [7, 'assistant', 'interrupted'],
    ]
  );

  // A stopped turn with no prose still stays visible when its scope trace has events.
  const stopped = hydrateConversation(
    {
      session: view,
      messages: [
        { id: 'am8', seq: 8, ref: 'm8', role: 'user', content: 'work', status: 'complete', createdAt: '' },
        {
          id: 'am9',
          seq: 9,
          ref: 'm9',
          role: 'assistant',
          content: '',
          status: 'interrupted',
          createdAt: '',
        },
      ],
    },
    true
  );
  assert.deepEqual(
    stopped.turns.map((turn) => [turn.seq, turn.role, turn.status]),
    [
      [8, 'user', 'complete'],
      [9, 'assistant', 'interrupted'],
    ]
  );
  const empty = stopped.turns.map((turn) =>
    turn.role === 'assistant' ? { ...turn, events: [] } : turn
  );
  assert.deepEqual(
    pruneEmptyInterruptedTurns(empty).map((turn) => turn.seq),
    [8],
    'an interrupted row with no prose, actions or events stays hidden'
  );
  const withTrace = stopped.turns.map((turn) =>
    turn.role === 'assistant'
      ? {
          ...turn,
          events: [{ seq: 1, kind: 'ThoughtCompleted', payload: {}, createdAt: '' }],
        }
      : turn
  );
  assert.deepEqual(
    pruneEmptyInterruptedTurns(withTrace).map((turn) => turn.seq),
    [8, 9],
    'a stopped turn keeps its visible thought/tool trace'
  );
});

test('hydration keeps archived error turns so reload shows why the assistant stopped', () => {
  const view = {
    id: 'as1',
    scopeId: 'project-aa4316ec85a1a5c7',
    createdAt: '',
    updatedAt: '',
    compactionMode: 'deterministic',
    tokenCeiling: 50000,
    focusSeq: 0,
  };
  const messages = [
    { id: 'am1', seq: 1, ref: 'm1', role: 'user', content: 'go', status: 'complete', createdAt: '' },
    {
      id: 'am2',
      seq: 2,
      ref: 'm2',
      role: 'assistant',
      content: 'Provider quota exceeded',
      status: 'error',
      createdAt: '',
    },
    { id: 'am3', seq: 3, ref: 'm3', role: 'assistant', content: '', status: 'failed', createdAt: '' },
    { id: 'am4', seq: 4, ref: 'm4', role: 'assistant', content: '', status: 'complete', createdAt: '' },
  ];
  const hydrated = hydrateConversation({ session: view, messages });
  assert.deepEqual(
    hydrated.turns.map((turn) => [turn.seq, turn.role, turn.status]),
    [
      [1, 'user', 'complete'],
      [2, 'assistant', 'error'],
      [3, 'assistant', 'failed'],
    ]
  );
  assert.equal(hydrated.turns[1].content, 'Provider quota exceeded');
  assert.deepEqual(
    pruneEmptyInterruptedTurns(hydrated.turns).map((turn) => turn.seq),
    [1, 2],
    'an empty failed row without a trace is pruned after events load'
  );
  const focused = hydrateConversation({ session: { ...view, focusSeq: 2 }, messages });
  assert.deepEqual(focused.turns.map((turn) => turn.seq), [3]);
  assert.equal(focused.focusSeq, 2);
});

test('watcher turns hydrate with origin and reconcile into a live placeholder', () => {
  const view = {
    id: 'as1',
    scopeId: 'project-aa4316ec85a1a5c7',
    createdAt: '',
    updatedAt: '',
    compactionMode: 'deterministic',
    tokenCeiling: 50000,
    focusSeq: 0,
    cultureNotes: '',
  };
  const hydrated = hydrateConversation({
    session: view,
    messages: [
      {
        id: 'am2',
        seq: 2,
        ref: 'm2',
        role: 'user',
        content: 'Keep going',
        status: 'complete',
        origin: 'watcher:wat_auto',
        createdAt: '',
      },
      {
        id: 'am3',
        seq: 3,
        ref: 'm3',
        role: 'assistant',
        content: 'Auto continued.',
        status: 'complete',
        origin: 'watcher:wat_auto',
        model: 'auto',
        createdAt: '',
      },
    ],
  });
  assert.equal(hydrated.turns[0].origin, 'watcher:wat_auto');
  assert.equal(hydrated.turns[1].origin, 'watcher:wat_auto');

  // SSE created an empty streaming placeholder for m3; the watcher's user m2
  // is archived without any local optimistic ask.
  const previous = [
    { id: 7, role: 'assistant', content: '', status: 'streaming', seq: 3, events: [] },
    { id: 8, role: 'user', content: 'local draft ask' },
  ];
  let nextId = 20;
  const merged = mergeArchivedTurns(previous, hydrated.turns, () => ++nextId);
  assert.equal(nextId, 21, 'the inserted watcher turn gets a fresh local id');
  assert.deepEqual(
    merged.map((turn) => [turn.id, turn.seq, turn.role, turn.status]),
    [
      [21, 2, 'user', 'complete'],
      [7, 3, 'assistant', 'complete'],
      [8, undefined, 'user', undefined],
    ]
  );
  assert.equal(merged[0].origin, 'watcher:wat_auto');
  assert.equal(merged[1].origin, 'watcher:wat_auto');
  assert.equal(merged[1].content, 'Auto continued.');
  assert.equal(merged[1].model, 'auto');
  assert.deepEqual(merged[1].events, []);
  assert.equal(merged[2].content, 'local draft ask', 'optimistic local turns survive');
  assert.equal(merged[2].origin, undefined);

  // A human archived user row never duplicates an optimistic human turn.
  const humanArchived = hydrateConversation({
    session: view,
    messages: [
      { id: 'am4', seq: 4, ref: 'm4', role: 'user', content: 'hello', status: 'complete', createdAt: '' },
    ],
  }).turns;
  const withOptimistic = [{ id: 1, role: 'user', content: 'hello' }];
  const unchanged = mergeArchivedTurns(withOptimistic, humanArchived, () => {
    throw new Error('no id should be allocated');
  });
  assert.equal(unchanged, withOptimistic);

  // An already-reconciled conversation is returned untouched.
  const same = mergeArchivedTurns(hydrated.turns, hydrated.turns, () => 1);
  assert.equal(same, hydrated.turns);
  assert.equal(same[0].origin, 'watcher:wat_auto');
});

test('watcher owner transcript hydrates every archived row without the main focus cut', () => {
  const turns = hydrateWatcherTurns({
    watcherId: 'w1',
    session: {
      id: 'as_watch',
      scopeId: 'project-1',
      createdAt: '',
      updatedAt: '',
      compactionMode: 'deterministic',
      tokenCeiling: 50000,
      focusSeq: 4,
      cultureNotes: '',
    },
    messages: [
      {
        id: 'am1',
        seq: 1,
        ref: 'm1',
        role: 'user',
        content: 'Manual watcher check',
        status: 'complete',
        createdAt: '',
      },
      {
        id: 'am2',
        seq: 2,
        ref: 'm2',
        role: 'assistant',
        content: '{"verdict":"complete"}',
        status: 'complete',
        origin: 'watcher:w1',
        createdAt: '',
      },
      {
        id: 'am3',
        seq: 3,
        ref: 'm3',
        role: 'user',
        content: 'What is left?',
        status: 'complete',
        createdAt: '',
      },
      {
        id: 'am4',
        seq: 4,
        ref: 'm4',
        role: 'assistant',
        content: 'Read-only reply.',
        status: 'interrupted',
        createdAt: '',
      },
    ],
    agentSession: null,
  });
  assert.deepEqual(
    turns.map((turn) => [turn.id, turn.seq, turn.role, turn.status]),
    [
      [1, 1, 'user', 'complete'],
      [2, 2, 'assistant', 'complete'],
      [3, 3, 'user', 'complete'],
      [4, 4, 'assistant', 'interrupted'],
    ]
  );
  assert.equal(turns[0].origin, undefined);
  assert.equal(turns[1].origin, 'watcher:w1');
  assert.equal(turns[1].content, '{"verdict":"complete"}');
});

test('pending permissions list unresolved approvals and disappear after a reply', () => {
  const asked = {
    seq: 1,
    kind: 'PermissionAsked',
    callId: 'per_1',
    payload: {
      action: 'workspace.generateCode',
      preview: 'OpenCode requests workspace.generateCode',
      resources: ['src/app.py'],
    },
    createdAt: '',
  };
  const pending = pendingPermissions([asked]);
  assert.equal(pending.length, 1);
  assert.equal(pending[0].callId, 'per_1');
  assert.equal(pending[0].action, 'workspace.generateCode');
  assert.deepEqual(pending[0].resources, ['src/app.py']);
  const replied = pendingPermissions([
    asked,
    { seq: 2, kind: 'PermissionReplied', callId: 'per_1', payload: { reply: 'once' }, createdAt: '' },
  ]);
  assert.equal(replied.length, 0);
});

test('legacy hidden context is stripped before a user turn is shown or replayed', () => {
  const json =
    'Active context: {"activeScope":"project-aa4316ec85a1a5c7","selected":{"fn":"test1","seq":1}}';
  const focus = 'The user explicitly mentioned: test1 (src/test1.ts:3).';

  assert.equal(stripActiveContext(`${json}\n\nLets start a new project`), 'Lets start a new project');
  assert.equal(
    stripActiveContext(`${focus}\n\n${json}\n\nLets start a new project`),
    'Lets start a new project'
  );
  assert.equal(stripActiveContext('Lets start a new project'), 'Lets start a new project');
  // Only a leading block is removed; the words inside a typed sentence stay.
  assert.equal(
    stripActiveContext('Explain Active context: in the drawer'),
    'Explain Active context: in the drawer'
  );

  const view = {
    id: 'as1',
    scopeId: 'project-aa4316ec85a1a5c7',
    createdAt: '',
    updatedAt: '',
    compactionMode: 'deterministic',
    tokenCeiling: 50000,
    focusSeq: 0,
  };
  const hydrated = hydrateConversation({
    session: view,
    messages: [
      {
        id: 'am1',
        seq: 1,
        ref: 'm1',
        role: 'user',
        content: `${json}\n\nLets start a new project`,
        status: 'complete',
        createdAt: '',
      },
    ],
  });
  assert.equal(hydrated.turns[0].content, 'Lets start a new project');
});

test('reply metadata hydrates and formats only what the engine reported', () => {
  const view = {
    id: 'as_meta',
    scopeId: 'project',
    createdAt: '',
    updatedAt: '',
    compactionMode: 'deterministic',
    tokenCeiling: 200000,
    focusSeq: 0,
    cultureNotes: '',
  };
  const hydrated = hydrateConversation({
    session: view,
    messages: [
      {
        id: 'am1',
        seq: 1,
        ref: 'm1',
        role: 'assistant',
        content: 'answer',
        status: 'complete',
        model: 'fnscope/deepseek-v4.1-flash',
        durationMs: 32000,
        usage: {
          inputTokens: 469,
          outputTokens: 150,
          reasoningTokens: 496,
          cachedTokens: 23808,
          totalTokens: 24923,
        },
        createdAt: '',
      },
      {
        id: 'am2',
        seq: 2,
        ref: 'm2',
        role: 'assistant',
        content: 'plain',
        status: 'complete',
        createdAt: '',
      },
    ],
  });
  assert.equal(hydrated.turns[0].model, 'fnscope/deepseek-v4.1-flash');
  assert.equal(hydrated.turns[0].durationMs, 32000);
  assert.equal(hydrated.turns[0].usage.totalTokens, 24923);
  assert.equal(hydrated.turns[1].model, undefined);
  assert.equal(hydrated.turns[1].usage, undefined);

  assert.equal(formatReplyDuration(850), '850ms');
  assert.equal(formatReplyDuration(32000), '32s');
  assert.equal(formatReplyDuration(65000), '1m 05s');
  assert.equal(formatReplyDuration(3_720_000), '1h 02m');
  assert.equal(formatReplyDuration(undefined), '');

  assert.equal(formatReplyTokens(980), '980');
  assert.equal(formatReplyTokens(24_923), '24.9k');
  assert.equal(formatReplyTokens(123_400), '123k');
  assert.equal(formatReplyTokens(1_234_567), '1.2M');
  assert.equal(formatReplyTokens(0), '');

  assert.deepEqual(
    replyMetaItems({ model: 'fnscope/deepseek-v4.1-flash', durationMs: 32000, usage: { totalTokens: 24923 } }),
    ['fnscope/deepseek-v4.1-flash', '32s', '24.9k tokens']
  );
  assert.deepEqual(replyMetaItems({}), []);
  assert.deepEqual(replyMetaItems({ durationMs: 1500 }), ['2s']);
  assert.deepEqual(
    replyMetaItems({
      usage: { inputTokens: 72_292, outputTokens: 6_026, reasoningTokens: 2_799, cachedTokens: 284_704, totalTokens: 365_821 },
    }),
    ['72.3k in', '285k cached', '6k out']
  );
  assert.deepEqual(
    replyMetaItems({
      usage: { inputTokens: 1_200, outputTokens: 340, reasoningTokens: 60, cachedTokens: 0, totalTokens: 1_600 },
    }),
    ['1.2k in', '340 out']
  );
  assert.deepEqual(
    replyMetaItems({
      usage: { inputTokens: 469, outputTokens: 150, reasoningTokens: 496, cachedTokens: 23_808, totalTokens: 24_923 },
    }),
    ['469 in', '23.8k cached', '150 out']
  );
  assert.equal(
    replyMetaTitle({
      model: 'm',
      durationMs: 1000,
      usage: { inputTokens: 1200, outputTokens: 340, reasoningTokens: 0, cachedTokens: 800, totalTokens: 1540 },
    }),
    'm · 1s · 1.2k in · 800 cached · 340 out\ninput (uncached) 1,200 · cached 800 · output 340 · total processed 1,540'
  );
  assert.equal(replyMetaTitle({}), '');
});

test('execution scopes number each tool batch and seal only when every step settles', () => {
  const chip = (id, status) => ({
    id,
    status,
    message: `${id} ${status}`,
    envelope: { verb: 'ui', action: 'switchView', args: { view: 'map' } },
  });
  const turns = [
    { id: 1, role: 'user', content: 'do it' },
    { id: 2, seq: 2, role: 'assistant', content: 'done', actions: [chip('a', 'done')] },
    {
      id: 3,
      seq: 3,
      role: 'assistant',
      content: 'more',
      actions: [chip('b', 'running'), chip('c', 'queued')],
    },
    { id: 4, role: 'assistant', content: 'plain reply' },
    {
      id: 5,
      seq: 5,
      role: 'assistant',
      content: 'gate',
      actions: [chip('d', 'done'), chip('e', 'confirmation-required')],
    },
    {
      id: 6,
      seq: 6,
      role: 'assistant',
      content: 'failed',
      actions: [chip('f', 'failed'), chip('g', 'cancelled')],
    },
  ];

  const scopes = executionScopes(turns);
  assert.deepEqual([...scopes.keys()], [2, 3, 5, 6]);
  assert.deepEqual(
    [...scopes.values()].map((meta) => meta.id),
    ['s2', 's3', 's5', 's6']
  );
  // A scope id follows the reply seq, so hiding older turns cannot renumber it.
  const renumbered = executionScopes(turns.slice(2));
  assert.deepEqual(
    [...renumbered.values()].map((meta) => meta.id),
    ['s3', 's5', 's6']
  );

  const sealed = scopes.get(2);
  assert.equal(sealed.state, 'sealed');
  assert.equal(sealed.phase, 'complete');
  assert.equal(sealed.title, 'Execution Scope \u00b7 Task complete');
  assert.equal(sealed.footer, 'Scope sealed \u00b7 Exited');
  assert.match(sealed.summary, /^Used 1 /);

  const working = scopes.get(3);
  assert.equal(working.state, 'open');
  assert.equal(working.phase, 'working');
  assert.equal(working.footer, 'Scope open \u00b7 Working');

  // A pending approval keeps the scope open even though one step already finished.
  const gated = scopes.get(5);
  assert.equal(gated.state, 'open');
  assert.equal(gated.phase, 'needs-approval');
  assert.equal(gated.footer, 'Scope open \u00b7 Waiting for approval');

  const issues = scopes.get(6);
  assert.equal(issues.state, 'sealed');
  assert.equal(issues.phase, 'issues');
  assert.equal(issues.title, 'Execution Scope \u00b7 Issues');

  assert.equal(executionScopePhase(['running', 'confirmation-required']), 'needs-approval');
  assert.equal(executionScopePhase(['done', 'running']), 'working');
  assert.equal(executionScopePhase(['done', 'failed']), 'issues');
  assert.equal(executionScopePhase(['done', 'cancelled']), 'issues');
  assert.equal(executionScopePhase(['done', 'done']), 'complete');
  assert.equal(isScopeOpen('queued'), true);
  assert.equal(isScopeOpen('confirmation-required'), true);
  assert.equal(isScopeOpen('done'), false);

  const alone = executionScopeMeta([chip('x', 'queued')], 's7');
  assert.equal(alone.id, 's7');
  assert.equal(alone.state, 'open');
  // A blank id still yields a renderable scope rather than an empty chip.
  assert.equal(executionScopeMeta([], '  ').id, 's1');

  // A one-step prose answer is not a work scope; a real tool observation is.
  assert.equal(hasScopeWork([{ kind: 'StepStarted' }, { kind: 'FinalReply' }]), false);
  assert.equal(hasScopeWork([{ kind: 'ActionProposed' }]), true);
  assert.equal(hasScopeWork([{ kind: 'Observation' }]), true);
  assert.equal(hasScopeWork([{ kind: 'ThoughtStarted' }]), true);
  assert.equal(hasScopeWork([{ kind: 'ThoughtDelta' }]), true);
  assert.deepEqual(
    executionScopes([
      {
        id: 9,
        seq: 9,
        role: 'assistant',
        content: 'plain',
        events: [{ seq: 1, kind: 'FinalReply', payload: {}, createdAt: '' }],
      },
    ]).size,
    0
  );
  const eventScope = executionScopes([
    {
      id: 10,
      seq: 10,
      role: 'assistant',
      content: 'worked',
      events: [
        { seq: 1, kind: 'ActionProposed', payload: { tool: 'workspace.read_file' }, createdAt: '' },
        { seq: 2, kind: 'Observation', payload: { ok: true }, createdAt: '' },
        { seq: 3, kind: 'ScopeSealed', payload: { reason: 'final' }, createdAt: '' },
      ],
    },
  ]).get(10);
  assert.equal(eventScope.id, 's10');
  assert.equal(eventScope.state, 'sealed');
  assert.equal(eventScope.summary, 'Used 1 Read');
  // The server-side blueprint audit keeps the Blueprint category in the header.
  assert.equal(toolCategory('workspace.checkBlueprint'), 'Blueprint');
});

test('sealed scope footer and live status explain why the assistant stopped', () => {
  const providerError = 'Provider quota exceeded: reset in 12m';
  const events = [
    { seq: 1, kind: 'ActionProposed', callId: 'c1', payload: { tool: 'workspace.read_file' }, createdAt: '' },
    { seq: 2, kind: 'Observation', callId: 'c1', payload: { ok: true }, createdAt: '' },
    { seq: 3, kind: 'ActionFailed', callId: 'engine', payload: { error: providerError, retryable: false }, createdAt: '' },
    { seq: 4, kind: 'ScopeSealed', payload: { reason: 'error' }, createdAt: '' },
  ];
  const meta = executionScopeEventMeta(events, 's4');
  assert.equal(meta.state, 'sealed');
  assert.equal(meta.phase, 'issues');
  assert.equal(meta.stop.kind, 'error');
  assert.match(meta.footer, /^Stopped: Provider quota exceeded/);
  const turn = { id: 4, role: 'assistant', content: '', seq: 4, status: 'error', events };
  const live = deriveLiveStatus([turn], 1e12);
  assert.equal(live.phase, 'issues');
  assert.match(live.label, /Provider quota exceeded/);
  assert.match(live.stop.footer, /Provider quota exceeded/);

  const cancelled = executionScopeEventMeta(
    [{ seq: 1, kind: 'ScopeSealed', payload: { reason: 'cancelled' }, createdAt: '' }],
    's5',
    true,
    'interrupted'
  );
  const stepLimit = executionScopeEventMeta(
    [{ seq: 1, kind: 'ScopeSealed', payload: { reason: 'step_limit' }, createdAt: '' }],
    's6',
    true,
    'interrupted'
  );
  assert.equal(cancelled.phase, 'issues');
  assert.equal(cancelled.footer, 'Stopped: Cancelled');
  assert.equal(stepLimit.footer, 'Stopped: Step limit');
  assert.notEqual(cancelled.footer, stepLimit.footer);
  const cancelledLive = deriveLiveStatus(
    [
      {
        id: 5,
        role: 'assistant',
        content: '',
        seq: 5,
        status: 'interrupted',
        events: [{ seq: 1, kind: 'ScopeSealed', payload: { reason: 'cancelled' }, createdAt: '' }],
      },
    ],
    1e12
  );
  const stepLive = deriveLiveStatus(
    [
      {
        id: 6,
        role: 'assistant',
        content: '',
        seq: 6,
        status: 'interrupted',
        events: [{ seq: 1, kind: 'ScopeSealed', payload: { reason: 'step_limit' }, createdAt: '' }],
      },
    ],
    1e12
  );
  assert.equal(cancelledLive.label, 'Stopped: Cancelled');
  assert.equal(stepLive.label, 'Stopped: Step limit');

  const completed = executionScopeEventMeta(
    [{ seq: 1, kind: 'ScopeSealed', payload: { reason: 'final' }, createdAt: '' }],
    's7',
    true,
    'complete'
  );
  assert.equal(completed.phase, 'complete');
  assert.equal(completed.footer, 'Scope sealed \u00b7 Exited');

  // A later success of the same tool corrects an earlier failure.
  const corrected = executionScopeEventMeta(
    [
      { seq: 1, kind: 'ActionProposed', callId: 'c1', payload: { tool: 'workspace.read_file' }, createdAt: '' },
      { seq: 2, kind: 'ActionFailed', callId: 'c1', payload: { error: 'old transient' }, createdAt: '' },
      { seq: 3, kind: 'ActionProposed', callId: 'c2', payload: { tool: 'workspace.read_file' }, createdAt: '' },
      { seq: 4, kind: 'Observation', callId: 'c2', payload: { ok: true }, createdAt: '' },
      { seq: 5, kind: 'ScopeSealed', payload: { reason: 'final' }, createdAt: '' },
    ],
    's8',
    true,
    'complete'
  );
  assert.equal(corrected.phase, 'complete');
  assert.equal(corrected.footer, 'Scope sealed \u00b7 Exited');
});

test('a scope dropdown closes and reopens without mutating the previous set', () => {  const empty = new Set();
  const one = toggleCollapsedScope(empty, 2);
  assert.deepEqual([...one], [2]);
  assert.equal(empty.size, 0);

  const two = toggleCollapsedScope(one, 5);
  assert.deepEqual([...two], [2, 5]);
  assert.equal(one.size, 1);

  const reopened = toggleCollapsedScope(two, 2);
  assert.deepEqual([...reopened], [5]);
  assert.deepEqual([...two], [2, 5]);
});

test('agent events project into clean scope rows and keep header events out', () => {
  const events = [
    { seq: 1, kind: 'ScopeOpened', payload: {}, createdAt: '' },
    { seq: 2, kind: 'StepStarted', payload: { step: 1, maxSteps: 10 }, createdAt: '' },
    {
      seq: 3,
      kind: 'ActionProposed',
      callId: 'call-1',
      payload: { tool: 'read_file', argsPreview: '{"path":"src/greet.ts"}' },
      createdAt: '',
    },
    {
      seq: 4,
      kind: 'Observation',
      callId: 'call-1',
      payload: { ok: true, summary: '42 lines', simulated: false },
      createdAt: '',
    },
    {
      seq: 5,
      kind: 'Diagnostics',
      callId: null,
      payload: {
        command: 'tsc --noEmit',
        ok: false,
        errors: ['TS2322 at greet.ts:8'],
        checked: ['src/caller.ts', 'tests/greet.test.ts [test]'],
      },
      createdAt: '',
    },
    { seq: 6, kind: 'ScopeSealed', payload: { reason: 'final' }, createdAt: '' },
  ];
  const steps = scopeEventSteps(events);
  assert.deepEqual(
    steps.map((step) => [step.kind, step.state, step.label]),
    [
      ['ActionProposed', 'done', 'read_file'],
      ['Diagnostics', 'failed', 'Diagnostics  tsc --noEmit'],
    ]
  );
  assert.equal(steps[0].detail, '42 lines');
  assert.equal(steps[1].detail, 'TS2322 at greet.ts:8\nChecked: src/caller.ts, tests/greet.test.ts [test]');

  assert.equal(scopeEventStep({ seq: 7, kind: 'ScopeOpened', payload: {}, createdAt: '' }), null);
  assert.equal(scopeEventStep({ seq: 8, kind: 'ScopeSealed', payload: {}, createdAt: '' }), null);
  assert.deepEqual(scopeEventSteps(undefined), []);
});

test('a shell observation renders a terminal block and hides the raw JSON', () => {
  const shellPayload = JSON.stringify({
    shellId: 'term-9',
    command: 'npm test',
    output: 'PASS  orders.test.ts\n',
    exitCode: 0,
    durationMs: 1200,
    ok: true,
  });
  const steps = scopeEventSteps([
    {
      seq: 1,
      kind: 'ActionProposed',
      callId: 'c1',
      payload: { tool: 'terminal.run' },
      createdAt: '',
    },
    {
      seq: 2,
      kind: 'Observation',
      callId: 'c1',
      payload: { ok: true, summary: 'Shell  npm test', output: shellPayload, durationMs: 1200 },
      createdAt: '',
    },
  ]);
  assert.equal(steps.length, 1);
  assert.equal(steps[0].label, 'Shell  npm test');
  assert.equal(steps[0].state, 'done');
  assert.deepEqual(steps[0].shell, {
    id: 'term-9',
    command: 'npm test',
    output: 'PASS  orders.test.ts\n',
    exitCode: 0,
  });
  // The shell payload must not fall through to the generic output drawer.
  assert.equal(steps[0].output, undefined);

  const failed = scopeEventStep({
    seq: 3,
    kind: 'Observation',
    payload: {
      ok: false,
      summary: 'Shell  npm test',
      output: JSON.stringify({
        shellId: 'term-9',
        command: 'npm test',
        output: 'FAIL',
        exitCode: 1,
      }),
    },
    createdAt: '',
  });
  assert.equal(failed.state, 'failed');
  assert.equal(failed.shell.exitCode, 1);
  assert.equal(failed.shell.output, 'FAIL');

  // A plain tool observation keeps its output drawer.
  const plain = scopeEventStep({
    seq: 4,
    kind: 'Observation',
    payload: { ok: true, summary: 'done', output: '{"bytes":42}' },
    createdAt: '',
  });
  assert.equal(plain.shell, undefined);
  assert.equal(plain.output, '{"bytes":42}');

  // JSON without a shell session or command is not a shell block.
  const other = scopeEventStep({
    seq: 5,
    kind: 'Observation',
    payload: { ok: true, output: '{"path":"a.ts","linesAdded":2}' },
    createdAt: '',
  });
  assert.equal(other.shell, undefined);
  assert.equal(other.file.path, 'a.ts');
  assert.equal(other.output, '{"path":"a.ts","linesAdded":2}');
});

test('a simulated observation is labelled with a SIM flag', () => {
  const step = scopeEventStep({
    seq: 9,
    kind: 'Observation',
    callId: 'call-sim',
    payload: { ok: true, summary: 'SIMULATED 12', simulated: true },
    createdAt: '',
  });
  assert.equal(step.state, 'done');
  assert.equal(step.simulated, true);
  assert.match(step.detail, /simulated/);
  const child = scopeEventStep({
    seq: 10,
    kind: 'Observation',
    payload: { ok: true, summary: 's2.1 sealed', childScopeId: 's2.1' },
    createdAt: '',
  });
  assert.equal(child.childScopeId, 's2.1');
});

test('agent events merge one call into one live row and keep the plan', () => {
  const events = [
    {
      seq: 1,
      kind: 'ThoughtStarted',
      payload: { step: 1 },
      createdAt: '',
    },
    {
      seq: 2,
      kind: 'ThoughtCompleted',
      payload: { step: 1, durationMs: 4000, summary: 'Load the schema tool, then write the file.' },
      createdAt: '',
    },
    {
      seq: 3,
      kind: 'ActionProposed',
      callId: 'c1',
      payload: { tool: 'workspace.write_file', argsPreview: '{"path":"src/greet.py"}' },
      createdAt: '',
    },
    {
      seq: 4,
      kind: 'ActionStarted',
      callId: 'c1',
      payload: { label: 'Write  src/greet.py' },
      createdAt: '',
    },
    {
      seq: 5,
      kind: 'PermissionAsked',
      callId: 'c1',
      payload: { action: 'workspace.write_file', preview: '{}' },
      createdAt: '',
    },
    {
      seq: 6,
      kind: 'PermissionReplied',
      callId: 'c1',
      payload: { reply: 'once' },
      createdAt: '',
    },
    {
      seq: 7,
      kind: 'Observation',
      callId: 'c1',
      payload: { ok: true, summary: 'wrote src/greet.py', output: '{"bytes":42}', durationMs: 1000 },
      createdAt: '',
    },
  ];
  const steps = scopeEventSteps(events);
  assert.equal(steps[0].label, 'Thought');
  assert.equal(steps[0].durationMs, 4000);
  assert.match(steps[0].detail, /Load the schema tool/);
  assert.equal(steps[1].label, 'Write  src/greet.py');
  assert.equal(steps[1].state, 'done');
  assert.equal(steps[1].output, '{"bytes":42}');
  assert.equal(steps[1].callId, undefined);
  assert.equal(steps[1].durationMs, 1000);
  assert.equal(scopeEventSteps(events).length, 2);
});

test('a tool proposal stays queued until the provider starts it', () => {
  const events = [
    {
      seq: 1,
      kind: 'ActionProposed',
      callId: 'c1',
      payload: { tool: 'workspace.write_file' },
      createdAt: '',
    },
    {
      seq: 2,
      kind: 'ActionStarted',
      callId: 'c1',
      payload: { label: 'Write  app/main.py' },
      createdAt: '',
    },
  ];
  const proposed = scopeEventStep(events[0]);
  assert.equal(proposed.state, 'queued');
  const queued = scopeEventSteps(events.slice(0, 1));
  assert.equal(queued[0].state, 'queued');
  assert.equal(queued[0].label, 'workspace.write_file');
  const running = scopeEventSteps(events);
  assert.equal(running[0].state, 'working');
  assert.equal(running[0].label, 'Write  app/main.py');
});

test('a permission request and its later tool call merge into one row', () => {
  const events = [
    {
      seq: 1,
      kind: 'PermissionAsked',
      callId: 'per_1',
      payload: { action: 'workspace.generateCode', preview: 'OpenCode requests workspace.generateCode' },
      createdAt: '',
    },
    {
      seq: 2,
      kind: 'PermissionReplied',
      callId: 'per_1',
      payload: { reply: 'once' },
      createdAt: '',
    },
    {
      seq: 3,
      kind: 'ActionProposed',
      callId: 'call_1',
      payload: { tool: 'workspace.generateCode' },
      createdAt: '',
    },
    {
      seq: 4,
      kind: 'ActionStarted',
      callId: 'call_1',
      payload: { label: 'Generate  files' },
      createdAt: '',
    },
    {
      seq: 5,
      kind: 'ActionFailed',
      callId: 'call_1',
      payload: { error: 'denied' },
      createdAt: '',
    },
  ];
  const steps = scopeEventSteps(events);
  assert.equal(steps.length, 1);
  assert.equal(steps[0].state, 'failed');
  assert.equal(steps[0].label, 'Action failed');
  assert.equal(steps[0].callId, undefined);
});

test('a sealed scope leaves no spinner, step row or approval button', () => {
  const working = [
    { seq: 1, kind: 'StepStarted', payload: { step: 1, maxSteps: 10 }, createdAt: '' },
    {
      seq: 2,
      kind: 'ActionProposed',
      callId: 'c1',
      payload: { tool: 'workspace.write_file' },
      createdAt: '',
    },
    {
      seq: 3,
      kind: 'PermissionAsked',
      callId: 'c1',
      payload: { action: 'workspace.write_file', preview: '{}' },
      createdAt: '',
    },
    { seq: 4, kind: 'ScopeSealed', payload: { reason: 'final' }, createdAt: '' },
  ];
  const open = scopeEventSteps(working);
  assert.equal(open.length, 1);
  assert.equal(open[0].callId, 'c1');
  assert.equal(open[0].state, 'approval');
  const sealed = scopeEventSteps(working, true);
  assert.equal(sealed.length, 1);
  assert.equal(sealed[0].state, 'done');
  assert.equal(sealed[0].callId, undefined);
  assert.equal(sealed.some((step) => step.state === 'working'), false);
});

test('the task list updates live and a corrected failure is not an issue', () => {
  const events = [
    {
      seq: 1,
      kind: 'TasksUpdated',
      payload: {
        tasks: [
          { id: 't1', title: 'Create schema', status: 'completed' },
          { id: 't2', title: 'Create draft', status: 'in_progress' },
        ],
      },
      createdAt: '',
    },
    {
      seq: 2,
      kind: 'TasksUpdated',
      payload: {
        tasks: [
          { id: 't1', title: 'Create schema', status: 'completed' },
          { id: 't2', title: 'Create draft', status: 'completed' },
        ],
      },
      createdAt: '',
    },
  ];
  const tasks = scopeTasks(events);
  assert.deepEqual(
    tasks.map((task) => [task.id, task.status]),
    [
      ['t1', 'completed'],
      ['t2', 'completed'],
    ]
  );
  assert.equal(
    scopeTasks(
      [
        {
          seq: 3,
          kind: 'TasksUpdated',
          payload: { tasks: [{ id: 't3', title: 'Unfinished', status: 'in_progress' }] },
          createdAt: '',
        },
      ],
      true
    )[0].status,
    'pending'
  );
  const failedThenFixed = [
    {
      seq: 1,
      kind: 'ActionProposed',
      callId: 'a',
      payload: { tool: 'blueprint.upsertDraft' },
      createdAt: '',
    },
    { seq: 2, kind: 'ActionFailed', callId: 'a', payload: { error: 'missing kind' }, createdAt: '' },
    {
      seq: 3,
      kind: 'ActionProposed',
      callId: 'b',
      payload: { tool: 'blueprint.upsertDraft' },
      createdAt: '',
    },
    { seq: 4, kind: 'Observation', callId: 'b', payload: { ok: true }, createdAt: '' },
    { seq: 5, kind: 'ScopeSealed', payload: { reason: 'final' }, createdAt: '' },
  ];
  assert.equal(hasUnresolvedFailures(failedThenFixed), false);
  const summary = scopeToolSummary(failedThenFixed);
  assert.equal(summary.used, 1);
  assert.equal(summary.categories, 'Blueprint');
});

test('the tasks sticker reads the latest task list across the conversation', () => {
  const turns = [
    {
      id: 1,
      role: 'assistant',
      content: '',
      status: 'complete',
      events: [
        {
          seq: 1,
          kind: 'TasksUpdated',
          payload: { tasks: [{ id: 't1', title: 'Old', status: 'completed' }] },
          createdAt: '',
        },
      ],
    },
    {
      id: 3,
      role: 'assistant',
      content: '',
      status: 'streaming',
      events: [
        {
          seq: 2,
          kind: 'TasksUpdated',
          payload: {
            tasks: [
              { id: 't1', title: 'Schemas', status: 'completed' },
              { id: 't2', title: 'Drafts', status: 'in_progress' },
            ],
          },
          createdAt: '',
        },
      ],
    },
  ];
  assert.deepEqual(
    latestTasks(turns).map((task) => [task.id, task.status]),
    [
      ['t1', 'completed'],
      ['t2', 'in_progress'],
    ]
  );
  const noTasks = { id: 4, role: 'assistant', content: 'hi', status: 'complete' };
  assert.deepEqual(latestTasks([noTasks]), []);
  assert.equal(latestTasks([...turns, noTasks]).length, 2);
});

test('a cleared task list keeps the last real list for the pinned sticker', () => {
  const events = [
    {
      seq: 1,
      kind: 'TasksUpdated',
      payload: {
        tasks: [
          { id: 't1', title: 'Schemas', status: 'completed' },
          { id: 't2', title: 'Drafts', status: 'in_progress' },
        ],
      },
      createdAt: '',
    },
    // The agent clears the list when the turn ends; the sticker must not vanish.
    { seq: 2, kind: 'TasksUpdated', payload: { tasks: [] }, createdAt: '' },
  ];
  assert.deepEqual(
    scopeTasks(events).map((task) => [task.id, task.status]),
    [
      ['t1', 'completed'],
      ['t2', 'in_progress'],
    ]
  );
  const turn = { id: 1, role: 'assistant', content: '', status: 'complete', events };
  assert.equal(latestTasks([turn]).length, 2);
});
test('message references append to the shared composer without losing the draft', () => {
  assert.equal(insertMessageRef('', 1), '@m1 ');
  assert.equal(insertMessageRef('why did this fail?', 12), 'why did this fail? @m12 ');
  assert.equal(insertMessageRef('trailing  \n', 3), 'trailing @m3 ');
  assert.equal(insertMessageRef('keep', null), 'keep');
  assert.equal(insertMessageRef('keep', 0), 'keep');
  assert.equal(insertMessageRef('keep', Number.NaN), 'keep');
});

test('session settings normalize the ceiling and compaction mode payload', () => {
  assert.deepEqual(TOKEN_CEILINGS, [16000, 50000, 200000]);
  assert.deepEqual(COMPACTION_MODES, ['deterministic', 'llm']);
  assert.equal(DEFAULT_TOKEN_CEILING, 200000);
  assert.equal(DEFAULT_COMPACTION_MODE, 'deterministic');

  assert.equal(normalizeTokenCeiling(200000), 200000);
  assert.equal(normalizeTokenCeiling(50000), 50000);
  assert.equal(normalizeTokenCeiling(100000), 200000);
  assert.equal(normalizeTokenCeiling(12000), 200000);
  assert.equal(normalizeTokenCeiling('16000'), 200000);
  assert.equal(normalizeCompactionMode('llm'), 'llm');
  assert.equal(normalizeCompactionMode('magic'), 'deterministic');

  assert.deepEqual(
    sessionSettingsFromAi({ tokenCeiling: 16000, compactionMode: 'llm' }),
    {
      tokenCeiling: 16000,
      compactionMode: 'llm',
      autoCompaction: true,
      compactionBuffer: '15%',
      compactionKeepTokens: 15000,
    }
  );
  assert.deepEqual(
    sessionSettingsPayload('bad', 'bad'),
    {
      tokenCeiling: 200000,
      compactionMode: 'deterministic',
      autoCompaction: true,
      compactionBuffer: '15%',
      compactionKeepTokens: 15000,
    }
  );
  assert.deepEqual(
    sessionSettingsPayload(16000, 'llm', false, '20%', 25000),
    {
      tokenCeiling: 16000,
      compactionMode: 'llm',
      autoCompaction: false,
      compactionBuffer: '20%',
      compactionKeepTokens: 25000,
    }
  );
  assert.deepEqual(
    sessionSettingsFromAi({
      tokenCeiling: 200000,
      compactionMode: 'deterministic',
      autoCompaction: false,
      compactionBuffer: '10%',
      compactionKeepTokens: 9000,
    }),
    {
      tokenCeiling: 200000,
      compactionMode: 'deterministic',
      autoCompaction: false,
      compactionBuffer: '10%',
      compactionKeepTokens: 9000,
    }
  );
});

test('composer context refs dedupe, cap at four and resolve triggers', () => {
  assert.equal(CONTEXT_REF_LIMIT, 4);
  const wallet = { kind: 'schema', id: 'sch_wallet' };
  const draft = { kind: 'draft', id: 'draft_top_up' };
  const fn = { kind: 'function', id: 'fn_top_up' };
  const goal = { kind: 'goal', id: 'goal_1' };
  const skill = { kind: 'skill', id: 'skill_default' };

  assert.equal(contextRefKey(wallet), 'schema:sch_wallet');
  assert.deepEqual(mergeContextRefs([], wallet), [wallet]);
  assert.deepEqual(mergeContextRefs([wallet], wallet), [wallet]);
  const four = mergeContextRefs(mergeContextRefs(mergeContextRefs(mergeContextRefs([], wallet), draft), fn), goal);
  assert.equal(four.length, 4);
  // The fifth distinct target is rejected, but duplicates still return the list.
  assert.deepEqual(mergeContextRefs(four, skill), four);
  assert.deepEqual(mergeContextRefs(four, wallet), four);
  assert.deepEqual(removeContextRef(four, 'draft:draft_top_up'), [wallet, fn, goal]);

  assert.deepEqual(mentionTriggerAt('ask @wal', 8), { start: 4, end: 8, query: 'wal' });
  assert.deepEqual(mentionTriggerAt('@', 1), { start: 0, end: 1, query: '' });
  assert.equal(mentionTriggerAt('mail me@example.com', 19), null);
  assert.equal(mentionTriggerAt('@wallet please', 15), null);
  assert.deepEqual(slashTriggerAt('/pla', 4), { start: 0, end: 4, query: 'pla' });
  assert.deepEqual(slashTriggerAt('/clear-focus', 12), {
    start: 0,
    end: 12,
    query: 'clear-focus',
  });
  assert.equal(slashTriggerAt('hello /plan', 11), null);

  assert.deepEqual(insertMentionText('look at @wa now', 8, 11, 'Wallet'), {
    value: 'look at @Wallet  now',
    caret: 16,
  });
  assert.deepEqual(stripSlashCommand('/build fix it', 0, 6), {
    value: ' fix it',
    caret: 0,
  });

  const candidates = [
    { kind: 'schema', id: 'sch_wallet', label: 'Wallet', detail: 'Schema · 2 fields', group: 'Schemas' },
    { kind: 'function', id: 'fn_top_up', label: 'topUp()', detail: 'src/wallet.ts:4', group: 'Functions' },
  ];
  // `wal` also matches the function's file path, so both wallet-related rows stay.
  assert.equal(filterContextCandidates(candidates, 'wal').length, 2);
  assert.equal(filterContextCandidates(candidates, 'topup src').length, 1);
  assert.equal(filterContextCandidates(candidates, '').length, 2);
  assert.equal(filterContextCandidates(candidates, 'missing').length, 0);

  assert.equal(contextKindLabel('schema'), 'Schema');
  assert.equal(contextKindLabel('skill'), 'Skill');
  assert.equal(contextKindLabel('type'), 'Type / Model');
  assert.equal(contextKindLabel('annotation'), 'Annotation');
  assert.equal(skillCommandSlug('Teach'), 'teach');
  assert.equal(skillCommandSlug('Domain first'), 'domain-first');
  assert.equal(skillCommandSlug('  '), 'skill');
  assert.equal(skillCommandName('teach', 'skill_123'), 'teach');
  assert.equal(skillCommandName('fnscope default planning skill', 'builtin-default'), 'builtin-default');
  assert.equal(viewContextLabel('node'), 'Node view');
  assert.equal(QUESTION_CHAR_LIMIT, 50_000);
  assert.equal(QUESTION_CHAR_COUNTER_THRESHOLD, 40_000);
  assert.equal(questionCounterLabel(120), null);
  assert.equal(questionCounterLabel(40_000), '40,000 / 50,000');
});

test('type definitions normalize, parse fields and cross-link schemas by name', () => {
  const fields = parseTypeFields('id: string\nbalance?: money\nnotes\n# ignored\nid: number');
  assert.deepEqual(
    fields.map((field) => [field.name, field.fieldType, field.required]),
    [
      ['id', 'string', true],
      ['balance', 'money', false],
      ['notes', 'any', true],
    ]
  );
  assert.equal(typeFieldsText(fields), 'id: string\nbalance?: money\nnotes: any');
  const definition = normalizeTypeDefinition({
    id: 'type_wallet',
    name: 'Wallet',
    kind: 'model',
    description: 'Guest credit',
    fields: [{ name: 'balance', fieldType: 'money', required: true }],
    definition: 'type Wallet = { balance: money }',
  });
  assert.ok(definition);
  assert.equal(definition.kind, 'model');
  assert.equal(definition.fields[0].name, 'balance');
  assert.equal(definition.fields[0].required, true);
  assert.equal(normalizeTypeDefinition({ name: '  ' }), null);
  assert.equal(normalizeTypeList({ types: [definition, { name: '' }] }).length, 1);
  assert.equal(typeSummary(definition).includes('1 field'), true);
  assert.equal(
    matchingSchemaForType(definition, [{ id: 'sch_1', name: 'wallet' }])?.id,
    'sch_1'
  );
  assert.equal(matchingSchemaForType(definition, [{ id: 'sch_2', name: 'Room' }]), null);
});

test('annotation helpers keep exact counts and never auto-send prompts', () => {
  const result = normalizeAnnotationList({
    annotations: [
      {
        id: 'annotation_1',
        targetKind: 'schema',
        targetId: 'sch_room',
        targetName: 'Room',
        title: 'Add status enum',
        body: 'Keep status constrained.',
        status: 'open',
        author: 'user',
      },
      { id: '', title: 'ignored' },
    ],
    counts: { open: 2, stale: 1, resolved: 4, dismissed: 1 },
  });
  assert.equal(result.annotations.length, 1);
  assert.equal(result.counts.open, 2);
  assert.equal(result.counts.active, 3);
  assert.equal(isActiveAnnotation(result.annotations[0]), true);
  assert.equal(isActiveAnnotation({ status: 'in_progress' }), true);
  assert.equal(isActiveAnnotation({ status: 'resolved' }), false);
  assert.equal(annotationCountsLine(25, { open: 25, stale: 5 }), 'showing 25 of 30 open, 5 stale');
  assert.equal(
    annotationCountsLine(25, { open: 24, stale: 5, inProgress: 1 }),
    'showing 25 of 30 open, 5 stale, 1 in progress'
  );
  assert.equal(annotationStatusLabel('stale'), 'Stale');
  assert.equal(annotationStatusLabel('in_progress'), 'In progress');
  assert.equal(isAgentAnnotation({ author: 'agent' }), true);
  assert.equal(isAgentAnnotation({ author: 'user' }), false);
  assert.equal(annotationAuthorLabel('agent'), 'Agent note');
  assert.equal(annotationAuthorLabel('user'), 'User note');
  assert.deepEqual(annotationContextRef(result.annotations[0]), {
    kind: 'annotation',
    id: 'annotation_1',
  });
  assert.deepEqual(annotationContextRef(null), { kind: 'annotation', id: 'all' });
  const prompt = annotationReviewPrompt(result.annotations[0]);
  assert.match(prompt, /planned proposal only/);
  assert.match(prompt, /schema "Room" \(sch_room\)/);
  assert.match(allAnnotationsReviewPrompt({ open: 2, stale: 1 }), /2 open, 1 stale/);
  assert.equal(normalizeAnnotation({ title: 'No id' }), null);
});

test('change blueprint helpers require targeted hunks and compact previews', () => {
  const blueprint = normalizeChangeBlueprint({
    id: 'change_1',
    title: 'Add status enum',
    summary: 'One hunk',
    annotationIds: ['annotation_1'],
    status: 'preview',
    patches: [
      {
        id: 'patch_1',
        filePath: 'src/room.ts',
        baseHash: 'fnv1a:abc',
        startLine: 10,
        endLine: 10,
        oldText: 'status: string;',
        replacement: "status: 'open' | 'ready';",
        status: 'preview',
      },
    ],
  });
  assert.ok(blueprint);
  assert.equal(blueprint.patches.length, 1);
  assert.equal(isCompactPreview(blueprint), true);
  assert.equal(changeStatusLabel('preview'), 'Preview');
  assert.match(patchPreviewLine(blueprint.patches[0]), /src\/room\.ts lines 10-10/);
  assert.equal(clipHunk('a\nb', 20), 'a\\nb');
  // A patch without an old hunk is rejected (no full-file content field).
  assert.equal(normalizeChangeBlueprint({ id: 'x', title: 't', patches: [{ filePath: 'a', oldText: '' }] })?.patches.length, 0);
  const list = normalizeChangeList({
    changeBlueprints: [blueprint],
    counts: { preview: 2, applied: 1, promoted: 0, rejected: 1, stale: 1 },
  });
  assert.equal(list.changeBlueprints.length, 1);
  assert.equal(list.counts.preview, 2);
  assert.equal(list.counts.stale, 1);
});

test('the composer pill names only the selected context and tracks the newest archive turn', () => {
  assert.equal(composerContextLabel({ name: 'checkout' }), 'checkout() \u00b7 selected');
  assert.equal(composerContextLabel(null), 'Scope \u00b7 project');

  assert.equal(latestArchivedSeq([]), null);
  assert.equal(latestArchivedSeq([{ seq: undefined }, { seq: 0 }]), null);
  assert.equal(latestArchivedSeq([{ seq: 2 }, { seq: 5 }, { seq: 3 }]), 3);
  assert.equal(latestArchivedSeq([{ seq: 4 }, { seq: Number.NaN }]), 4);
  assert.equal(latestArchivedSeq([{ seq: 7 }, { seq: -1 }]), 7);

  assert.equal(replySnippet('  a  long\nquote  '), 'a long quote');
  const long = replySnippet('word '.repeat(60), 20);
  assert.equal([...long].length, 20);
  assert.ok(long.endsWith('\u2026'));
});

test('thought deltas stream into one row and freeze when completed', () => {
  const events = [
    { seq: 1, kind: 'ThoughtStarted', payload: { step: 1 }, createdAt: '' },
    { seq: 2, kind: 'ThoughtDelta', payload: { step: 1, text: 'We need ' }, createdAt: '' },
    { seq: 3, kind: 'ThoughtDelta', payload: { step: 1, text: 'to build.' }, createdAt: '' },
    {
      seq: 4,
      kind: 'ThoughtCompleted',
      payload: { step: 1, durationMs: 1500, summary: 'We need to build.' },
      createdAt: '',
    },
  ];
  const live = scopeEventSteps(events.slice(0, 3));
  assert.equal(live.length, 1);
  assert.equal(live[0].state, 'working');
  assert.equal(live[0].detail, 'We need to build.');
  assert.equal(live[0].durationMs, undefined);

  const frozen = scopeEventSteps(events);
  assert.equal(frozen.length, 1);
  assert.equal(frozen[0].state, 'done');
  assert.equal(frozen[0].durationMs, 1500);
  assert.equal(frozen[0].detail, 'We need to build.');
});

test('a later phase settles earlier thought rows even without their completion frame', () => {
  const events = [
    { seq: 1, kind: 'ThoughtStarted', payload: { step: 1 }, createdAt: '' },
    { seq: 2, kind: 'ThoughtDelta', payload: { step: 1, text: 'orphan body' }, createdAt: '' },
    // The completion frame is missing (retry/cancel/provider gap) and step 2 starts.
    { seq: 3, kind: 'ThoughtStarted', payload: { step: 2 }, createdAt: '' },
    { seq: 4, kind: 'ThoughtDelta', payload: { step: 2, text: 'second' }, createdAt: '' },
    { seq: 5, kind: 'ActionProposed', callId: 'c1', payload: { tool: 'workspace.read_file' }, createdAt: '' },
    { seq: 6, kind: 'ActionStarted', callId: 'c1', payload: { label: 'Read  a.ts' }, createdAt: '' },
    { seq: 7, kind: 'Observation', callId: 'c1', payload: { ok: true, summary: 'read' }, createdAt: '' },
  ];
  const steps = scopeEventSteps(events);
  const thoughts = steps.filter((step) => step.label === 'Thought');
  assert.equal(thoughts.length, 2);
  assert.deepEqual(thoughts.map((step) => step.state), ['done', 'done']);
  // Only the newest row may stay active; after the tool ran none is.
  assert.equal(steps.filter((step) => step.state === 'working').length, 0);
});

test('an interrupted archived turn is sealed instead of spinning forever', () => {
  const events = [
    { seq: 1, kind: 'ThoughtStarted', payload: { step: 1 }, createdAt: '' },
    {
      seq: 2,
      kind: 'ActionStarted',
      callId: 'c1',
      payload: { label: 'Read  a.ts' },
      createdAt: '',
    },
  ];
  // Without a terminal status the scope is open (the live case).
  assert.equal(executionScopeEventMeta(events, 's2').state, 'open');
  // The archive says the turn was interrupted: it must render sealed.
  const terminal = executionScopeEventMeta(events, 's2', true);
  assert.equal(terminal.state, 'sealed');
  assert.equal(terminal.footer, 'Stopped: Interrupted');
  assert.equal(terminal.phase, 'issues');
  const turn = {
    id: 1,
    role: 'assistant',
    content: '',
    seq: 2,
    status: 'interrupted',
    events,
  };
  const live = deriveLiveStatus([turn], 1e12);
  assert.equal(live.sealed, true);
  assert.notEqual(live.label, 'Working');
});

test('empty settled thought rows are dropped from the thread', () => {
  const steps = scopeEventSteps([
    { seq: 1, kind: 'ThoughtStarted', payload: { step: 1 }, createdAt: '' },
    // No completion for step 1; a later phase moves on.
    { seq: 2, kind: 'ThoughtStarted', payload: { step: 2 }, createdAt: '' },
    { seq: 3, kind: 'ThoughtDelta', payload: { step: 2, text: 'real body' }, createdAt: '' },
    {
      seq: 4,
      kind: 'ThoughtCompleted',
      payload: { step: 2, durationMs: 5, summary: 'real body' },
      createdAt: '',
    },
    // A completed step whose reasoning was empty carries no content to show.
    { seq: 5, kind: 'ThoughtStarted', payload: { step: 3 }, createdAt: '' },
    {
      seq: 6,
      kind: 'ThoughtCompleted',
      payload: { step: 3, durationMs: 4, summary: '', fullText: '' },
      createdAt: '',
    },
    { seq: 7, kind: 'ActionStarted', callId: 'c1', payload: { label: 'Read  a.ts' }, createdAt: '' },
    { seq: 8, kind: 'Observation', callId: 'c1', payload: { ok: true, summary: 'read' }, createdAt: '' },
  ]);
  const thoughts = steps.filter((step) => step.label === 'Thought');
  assert.deepEqual(thoughts.map((step) => step.summary), ['real body']);
});

test('live thought deltas stay at the active step instead of hoisting above step one', () => {
  const persisted = [
    { seq: 2, kind: 'StepStarted', payload: { step: 1 }, createdAt: '' },
    { seq: 3, kind: 'ThoughtStarted', payload: { step: 1 }, createdAt: '' },
    {
      seq: 4,
      kind: 'ThoughtCompleted',
      payload: { step: 1, durationMs: 5, summary: 'first', fullText: 'first' },
      createdAt: '',
    },
    { seq: 5, kind: 'InterimMessage', payload: { step: 1, content: 'first reply' }, createdAt: '' },
    { seq: 6, kind: 'StepStarted', payload: { step: 2 }, createdAt: '' },
    { seq: 7, kind: 'ThoughtStarted', payload: { step: 2 }, createdAt: '' },
  ];
  const deltas = [
    { seq: 0, kind: 'ThoughtDelta', payload: { step: 2, text: 'streamed ' }, createdAt: '' },
    { seq: 0, kind: 'ThoughtDelta', payload: { step: 2, text: 'body' }, createdAt: '' },
  ];
  const merged = mergeEventLists([...persisted, ...deltas], persisted);
  assert.deepEqual(
    merged.map((event) => event.kind),
    [
      'StepStarted',
      'ThoughtStarted',
      'ThoughtCompleted',
      'InterimMessage',
      'StepStarted',
      'ThoughtStarted',
      'ThoughtDelta',
      'ThoughtDelta',
    ]
  );
  const groups = scopeGroups(merged, false);
  assert.equal(groups[0].steps[0].summary, 'first');
  const active = groups[1].steps[0];
  assert.equal(active.kind, 'ThoughtStarted');
  assert.equal(active.state, 'working');
  assert.equal(active.detail, 'streamed body');

  const completed = [
    ...persisted,
    {
      seq: 8,
      kind: 'ThoughtCompleted',
      payload: { step: 2, durationMs: 8, summary: 'second', fullText: 'streamed body' },
      createdAt: '',
    },
  ];
  const settled = mergeEventLists(merged, completed);
  assert.equal(settled.filter((event) => event.kind === 'ThoughtDelta').length, 0);
  const done = scopeGroups(settled, false);
  assert.equal(done[1].steps.length, 1);
  assert.equal(done[1].steps[0].kind, 'ThoughtCompleted');
  assert.equal(done[1].steps[0].summary, 'second');
});

test('a duplicate ThoughtStarted frame never adds an empty thought row', () => {
  const steps = scopeEventSteps([
    { seq: 1, kind: 'ThoughtDelta', payload: { step: 1, text: 'streamed' }, createdAt: '' },
    { seq: 2, kind: 'ThoughtStarted', payload: { step: 1 }, createdAt: '' },
    {
      seq: 3,
      kind: 'ThoughtCompleted',
      payload: { step: 1, durationMs: 5, summary: 'done', fullText: 'streamed' },
      createdAt: '',
    },
  ]);
  assert.equal(steps.length, 1);
  assert.equal(steps[0].kind, 'ThoughtCompleted');
  assert.equal(steps[0].summary, 'done');
  assert.equal(steps[0].detail, 'streamed');
});

test('completed thoughts keep full reasoning beyond 12k and expose the short summary header', () => {
  const full = 'deep reasoning '.repeat(2_000);
  const events = [
    { seq: 1, kind: 'ThoughtStarted', payload: { step: 1 }, createdAt: '' },
    { seq: 2, kind: 'ThoughtDelta', payload: { step: 1, text: full.slice(0, 15_000) }, createdAt: '' },
    { seq: 3, kind: 'ThoughtDelta', payload: { step: 1, text: full.slice(15_000) }, createdAt: '' },
    {
      seq: 4,
      kind: 'ThoughtCompleted',
      payload: { step: 1, durationMs: 900, summary: 'Short header', fullText: full },
      createdAt: '',
    },
  ];
  const streaming = scopeEventSteps(events.slice(0, 3));
  assert.equal(streaming[0].detail, full);
  assert.ok(streaming[0].detail.length > 12_000);
  const frozen = scopeEventSteps(events);
  assert.equal(frozen[0].summary, 'Short header');
  assert.equal(frozen[0].detail, full);
  assert.ok(frozen[0].detail.length > 12_000);

  const deltasOnly = scopeEventSteps([
    { seq: 1, kind: 'ThoughtStarted', payload: { step: 2 }, createdAt: '' },
    { seq: 2, kind: 'ThoughtDelta', payload: { step: 2, text: 'streamed body' }, createdAt: '' },
    {
      seq: 3,
      kind: 'ThoughtCompleted',
      payload: { step: 2, durationMs: 10, summary: 'tiny summary' },
      createdAt: '',
    },
  ]);
  assert.equal(deltasOnly[0].summary, 'tiny summary');
  assert.equal(deltasOnly[0].detail, 'streamed body');
});

test('context ceilings default to 200K while keeping 16K and 50K valid', () => {
  assert.deepEqual(TOKEN_CEILINGS, [16000, 50000, 200000]);
  assert.equal(DEFAULT_TOKEN_CEILING, 200000);
  assert.equal(normalizeTokenCeiling(50000), 50000);
  assert.equal(normalizeTokenCeiling(100000), 200000);
});

test('external engines own context and only advertised thinking levels show', () => {
  assert.equal(PROMPT_BUDGET_LABEL, 'fnscope prompt budget');
  assert.equal(engineManagesOwnContext('opencode'), true);
  assert.equal(engineManagesOwnContext('codex'), true);
  assert.equal(engineManagesOwnContext('builtin'), false);
  assert.equal(engineManagesOwnContext(null), false);
  assert.deepEqual(thinkingOptions(['high', 'low', 'high']), ['default', 'high', 'low']);
  assert.deepEqual(thinkingOptions(undefined), ['default']);
  assert.equal(normalizeThinking('high', ['default', 'high']), 'high');
  assert.equal(normalizeThinking('max', ['default', 'high']), 'default');
  assert.equal(normalizeThinking('', ['default', 'high']), 'default');
});

test('focus events resolve the last target and clearing removes it', () => {
  const functionFocus = {
    seq: 1,
    kind: 'FocusChanged',
    payload: { targetKind: 'function', id: 'create_order', name: 'create_order', file: 'app.py' },
    createdAt: '',
  };
  const draftFocus = {
    seq: 2,
    kind: 'FocusChanged',
    payload: { targetKind: 'draft', id: 'fn_apply', name: 'apply_discount' },
    createdAt: '',
  };
  const cleared = {
    seq: 3,
    kind: 'FocusChanged',
    payload: { targetKind: 'none', id: '', name: '' },
    createdAt: '',
  };
  assert.deepEqual(scopeFocus([functionFocus]), {
    kind: 'function',
    id: 'create_order',
    name: 'create_order',
    file: 'app.py',
  });
  assert.equal(scopeFocus([functionFocus, draftFocus]).name, 'apply_discount');
  assert.equal(scopeFocus([functionFocus, draftFocus, cleared]), null);
  assert.equal(scopeFocus([]), null);
  assert.equal(toolCategory('workspace.setFocus'), 'Focus');
  assert.equal(toolCategory('workspace.clearFocus'), 'Focus');
});

test('an interim message closes one scope group and opens the next', () => {
  const events = [
    { seq: 1, kind: 'ActionProposed', payload: { tool: 'workspace.read_file' }, createdAt: '' },
    {
      seq: 2,
      kind: 'InterimMessage',
      payload: { step: 1, content: 'I found the entry point.' },
      createdAt: '',
    },
    { seq: 3, kind: 'ActionProposed', payload: { tool: 'terminal.run' }, createdAt: '' },
    { seq: 4, kind: 'ActionProposed', payload: { tool: 'workspace.write_file' }, createdAt: '' },
  ];
  const groups = scopeGroups(events);
  assert.equal(groups.length, 2);
  assert.deepEqual(groups[0].steps.map((step) => step.kind), ['ActionProposed']);
  assert.deepEqual(groups[0].used, { used: 1, categories: 'Read' });
  assert.deepEqual(groups[1].messages, ['I found the entry point.']);
  assert.deepEqual(
    groups[1].steps.map((step) => step.kind),
    ['ActionProposed', 'ActionProposed']
  );
  assert.deepEqual(groups[1].used, { used: 2, categories: 'Shell, Write' });
});

test('cross-scope badge splits local, external and indirect references', () => {
  assert.equal(breadcrumbBadge(0, 3, 0, true), '0 local \u00b7 3 external (exported)');
  assert.equal(breadcrumbBadge(0, 2, 0, false), '0 local \u00b7 2 external');
  assert.equal(breadcrumbBadge(0, 0, 4, false), '0 direct \u00b7 4 indirect refs');
  assert.equal(breadcrumbBadge(2, 0, 0, false), '2 callers');
  assert.equal(hasBreadcrumbDetail(1, 0, 0), true);
  assert.equal(hasBreadcrumbDetail(0, 1, 0), true);
  assert.equal(hasBreadcrumbDetail(0, 0, 1), true);
  assert.equal(hasBreadcrumbDetail(0, 0, 0), false);
});

test('screen snapshot describes view, focus, selection, panels and mode', () => {
  const snapshot = buildScreenSnapshot({
    view: 'split',
    theme: 'graphite',
    terminalOpen: false,
    terminalTab: 'cards',
    terminalSessionId: 'term-7',
    fn: { id: 'validate-arguments', name: 'validate_arguments', filePath: 'src/lib.rs' },
    schemaIds: ['Order'],
    draftIds: ['dfn_checkout'],
    edgeIds: ['rel_owner', 'rel_owner'],
    assistantOpen: true,
    drawerOpen: false,
    inspectorOpen: false,
    hasBlueprint: true,
    invokeMode: 'live',
    panelModes: { assistant: 'floating', terminal: 'docked' },
    error: null,
  });
  assert.equal(snapshot.view, 'split');
  assert.equal(snapshot.theme, 'graphite');
  assert.equal(snapshot.inspectorOpen, false);
  assert.equal(snapshot.hasBlueprint, true);
  assert.deepEqual(snapshot.scope, {
    level: 'function',
    kind: 'function',
    id: 'validate-arguments',
    name: 'validate_arguments',
    file: 'src/lib.rs',
  });
  assert.deepEqual(snapshot.selection.nodeIds, ['validate-arguments', 'Order', 'dfn_checkout']);
  assert.deepEqual(snapshot.selection.edgeIds, ['rel_owner']);
  assert.deepEqual(snapshot.selection.schemaSelectedIds, ['Order']);
  assert.deepEqual(snapshot.selection.draftSelectedIds, ['dfn_checkout']);
  assert.deepEqual(snapshot.schemaSelectedIds, ['Order']);
  assert.deepEqual(snapshot.draftSelectedIds, ['dfn_checkout']);
  assert.deepEqual(snapshot.panels.diff, { open: true, mode: 'docked' });
  assert.deepEqual(snapshot.panels.assistant, { open: true, mode: 'floating' });
  assert.deepEqual(snapshot.terminal, { open: false, tab: 'cards', sessionId: 'term-7' });
  assert.equal(snapshot.invokeMode, 'live');
  const line = screenSnapshotLine(snapshot);
  assert.match(line, /view=split/);
  assert.match(line, /theme=graphite/);
  assert.match(line, /inspector=closed/);
  assert.match(line, /blueprint=yes/);
  assert.match(line, /focus=validate_arguments/);
  assert.match(line, /edges=rel_owner/);
  assert.match(line, /invoke=live/);
  const project = buildScreenSnapshot({
    view: 'map',
    terminalOpen: false,
    fn: null,
    schemaIds: [],
    draftIds: [],
    assistantOpen: false,
    drawerOpen: false,
    inspectorOpen: true,
    hasBlueprint: true,
    invokeMode: 'simulate',
    error: 'graph failed',
  });
  // Blueprint is an inspector state, not a view value; the canonical view stays map.
  assert.equal(project.view, 'map');
  assert.equal(project.inspectorOpen, true);
  assert.equal(project.scope.level, 'project');
  assert.equal(project.error, 'graph failed');
});

test('legacy view names normalize onto the canonical canvas views', () => {
  assert.equal(normalizeViewId('story'), 'story');
  assert.equal(normalizeViewId('node'), 'node');
  assert.equal(normalizeViewId('graph'), 'map');
  assert.equal(normalizeViewId('blueprint'), 'node');
  assert.equal(normalizeViewId('code'), 'story');
  assert.equal(normalizeViewId('diff'), 'split');
  assert.equal(normalizeViewId('terminal'), null);
  assert.equal(normalizeViewId('nonsense'), null);
});

test('scope boundaries resolve five levels, collapse pins and zoom in order', () => {
  const graph = {
    functions: [
      {
        id: 'validate-arguments',
        name: 'validate_arguments',
        module: 'crates/fnscope-agent/src',
        className: undefined,
        filePath: 'crates/fnscope-agent/src/controller.rs',
        line: 10,
        steps: [{ id: 'step-1', callsFnId: 'build-registry' }],
        calledBy: [
          {
            fnId: 'handler',
            name: 'handler',
            module: 'crates/fnscope-server',
            callSite: 'crates/fnscope-server/src/lib.rs:42',
          },
        ],
      },
      {
        id: 'build-registry',
        name: 'build_registry',
        module: 'crates/fnscope-agent/src',
        className: 'Controller',
        filePath: 'crates/fnscope-agent/src/controller.rs',
        line: 50,
        steps: [{ id: 'step-1', callsFnId: 'handler' }],
        calledBy: [],
      },
      {
        id: 'handler',
        name: 'handler',
        module: 'crates/fnscope-server/src',
        className: undefined,
        filePath: 'crates/fnscope-server/src/lib.rs',
        line: 20,
        steps: [],
        calledBy: [],
      },
    ],
  };
  const fn = resolveScopeBoundary(graph, 'function', 'validate_arguments');
  assert.equal(fn.level, 'function');
  assert.equal(fn.id, 'validate-arguments');
  assert.equal(fn.inbound.length, 1);
  assert.equal(fn.outbound.length, 1);
  assert.equal(fn.outboundGroups[0].module, 'crates/fnscope-agent/src');

  const cls = resolveScopeBoundary(graph, 'class', 'Controller');
  assert.equal(cls.level, 'class');
  assert.deepEqual(cls.functions, ['build-registry']);

  const file = resolveScopeBoundary(graph, 'file', 'controller.rs');
  assert.equal(file.level, 'file');
  assert.equal(file.functions.length, 2);
  assert.equal(file.internalEdges.length, 1);

  const module = resolveScopeBoundary(graph, 'module', 'crates/fnscope-agent');
  assert.equal(module.level, 'module');
  assert.equal(module.name, 'fnscope-agent');
  assert.equal(module.path, 'crates/fnscope-agent');
  const bare = resolveScopeBoundary(graph, 'module', 'fnscope-agent');
  assert.equal(bare.id, 'crates/fnscope-agent');
  assert.equal(bare.path, 'crates/fnscope-agent');

  const project = resolveScopeBoundary(graph, 'project', '');
  assert.equal(project.level, 'project');
  assert.equal(project.functions.length, 3);

  assert.deepEqual(
    boundaryTrail(fn).map((crumb) => crumb.level),
    ['project', 'module', 'file', 'function']
  );
  assert.equal(boundaryTrail(cls).at(-1).level, 'class');
  const zoomFile = resolveScopeBoundary(graph, 'file', 'controller.rs');
  assert.ok(zoomFile, 'file boundary must resolve');
  assert.equal(zoomOutBoundary(graph, zoomFile).level, 'module');
  assert.equal(
    zoomOutBoundary(graph, resolveScopeBoundary(graph, 'module', 'crates/fnscope-agent')).level,
    'project'
  );
  assert.equal(zoomInBoundary(graph, project).level, 'module');
  assert.equal(zoomInBoundary(graph, module).level, 'file');
  assert.equal(zoomInBoundary(graph, resolveScopeBoundary(graph, 'file', 'controller.rs')).level, 'function');

  const view = buildBoundaryView(graph, file);
  assert.equal(view.nodes.length, 2);
  assert.equal(view.edges.length, 1);
  assert.equal(view.truncated, false);

  const snapshot = buildScreenSnapshot({
    view: 'node',
    terminalOpen: false,
    fn: null,
    schemaIds: [],
    draftIds: [],
    assistantOpen: true,
    drawerOpen: false,
    inspectorOpen: false,
    hasBlueprint: false,
    invokeMode: 'simulate',
    boundary: file,
  });
  assert.equal(snapshot.scope.level, 'file');
  assert.equal(snapshot.scope.path, 'crates/fnscope-agent/src/controller.rs');
  assert.equal(snapshot.scope.internalNodes, 2);
  assert.equal(snapshot.scope.inboundPins, 1);
  assert.equal(snapshot.scope.outboundPins, 1);
  assert.deepEqual(snapshot.panels.breadcrumbs, { open: true, mode: 'docked' });
  const line = screenSnapshotLine(snapshot);
  assert.match(line, /scope=file:crates\/fnscope-agent\/src\/controller.rs/);
  assert.match(line, /internal=2/);
  assert.match(line, /inbound=1/);
  assert.match(line, /outbound=1/);
});

test('session export merge keeps hidden archive rows and pairs optimistic prompts', () => {
  const archive = {
    session: { id: 'as1', focusSeq: 2 },
    messages: [
      { id: 'am1', seq: 1, ref: 'm1', role: 'user', content: 'old', status: 'complete', createdAt: '' },
      { id: 'am2', seq: 2, ref: 'm2', role: 'assistant', content: '', status: 'interrupted', createdAt: '' },
      {
        id: 'am3',
        seq: 3,
        ref: 'm3',
        role: 'user',
        content: 'Keep going',
        status: 'complete',
        origin: 'watcher:wat_auto',
        createdAt: '',
      },
      { id: 'am4', seq: 4, ref: 'm4', role: 'assistant', content: '', status: 'complete', createdAt: '' },
      { id: 'am5', seq: 5, ref: 'm5', role: 'user', content: 'proceed', status: 'complete', createdAt: '' },
      { id: 'am6', seq: 6, ref: 'm6', role: 'assistant', content: '', status: 'streaming', createdAt: '' },
    ],
  };
  const live = [
    { id: 12, role: 'user', content: 'proceed' },
    { id: 13, role: 'assistant', content: '', status: 'streaming', seq: 6 },
  ];
  const merged = mergeArchiveForExport(archive, live);
  assert.deepEqual(
    merged.map((turn) => [turn.seq, turn.role, turn.status, turn.origin]),
    [
      [1, 'user', 'complete', undefined],
      [2, 'assistant', 'interrupted', undefined],
      [3, 'user', 'complete', 'watcher:wat_auto'],
      [4, 'assistant', 'complete', undefined],
      [5, 'user', 'complete', undefined],
      [6, 'assistant', 'streaming', undefined],
    ],
    'focus-hidden and empty archived rows survive without duplicating live turns'
  );
  assert.equal(merged.some((turn) => typeof turn.seq !== 'number'), false);
});

test('session export includes origin in JSON and Markdown', () => {
  const exported = buildSessionExport({
    sessionId: 'session-1',
    scope: { id: 'scope-1', label: 'Scope', rootDir: 'repo' },
    turns: [
      {
        id: 3,
        role: 'user',
        content: 'Keep going',
        seq: 3,
        status: 'complete',
        origin: 'watcher:wat_auto',
      },
    ],
    mode: 'build',
    access: 'full',
    now: new Date('2026-12-13T10:20:30Z'),
  });
  assert.equal(exported.messages[0].origin, 'watcher:wat_auto');
  const markdown = renderSessionMarkdown(exported);
  assert.match(markdown, /## m3 · user · complete · watcher:wat_auto/);
});

test('session export keeps message ids and resolves tool calls', () => {
  const turns = [
    { id: 1, role: 'user', content: 'Audit this function.', seq: 1 },
    {
      id: 2,
      role: 'assistant',
      content: 'It is exposed through the HTTP caller.',
      seq: 2,
      status: 'complete',
      events: [
        {
          seq: 1,
          kind: 'ActionProposed',
          callId: 'call-1',
          payload: {
            tool: 'workspace.traceSymbol',
            argsPreview: '{"symbol":"validate_arguments"}',
            args: { symbol: 'validate_arguments' },
            risk: 'read',
            reason: 'find callers',
          },
          createdAt: '',
        },
        {
          seq: 2,
          kind: 'Observation',
          callId: 'call-1',
          payload: {
            ok: true,
            summary: 'traced validate_arguments: 9 external',
            simulated: false,
            durationMs: 4,
            output:
              '{"truncated":true,"totalLines":420,"spillPath":"/tmp/fnscope-spill/s2/call-1.json"}',
          },
          createdAt: '',
        },
        {
          seq: 5,
          kind: 'ThoughtStarted',
          payload: { step: 1 },
          createdAt: '',
        },
        {
          seq: 6,
          kind: 'ThoughtDelta',
          payload: { step: 1, text: 'Full hidden reasoning line.' },
          createdAt: '',
        },
        {
          seq: 7,
          kind: 'ThoughtCompleted',
          payload: {
            step: 1,
            durationMs: 12,
            summary: 'Short reasoning label',
            fullText: 'Full hidden reasoning line. Second unedited line.',
          },
          createdAt: '',
        },
        {
          seq: 3,
          kind: 'Diagnostics',
          payload: {
            command: 'cargo check',
            ok: false,
            errors: ['src/handler.rs:4: error'],
            checked: ['src/handler.rs'],
          },
          createdAt: '',
        },
        { seq: 4, kind: 'FinalReply', payload: { content: 'done' }, createdAt: '' },
      ],
      childScopes: {
        's2.1': [
          {
            seq: 1,
            kind: 'ActionProposed',
            callId: 'child-1',
            payload: {
              tool: 'workspace.read_file',
              argsPreview: '{"path":"src/handler.rs"}',
              risk: 'read',
            },
            createdAt: '',
          },
          {
            seq: 2,
            kind: 'Observation',
            callId: 'child-1',
            payload: {
              ok: true,
              summary: 'read src/handler.rs (6 lines)',
              simulated: false,
            },
            createdAt: '',
          },
        ],
      },
    },
  ];
  const scope = { id: 'scope-1', label: 'Stage1 Agent', rootDir: 'agent' };
  const trace = [
    {
      scopeId: 's2',
      seq: 1,
      at: '2026-12-13T10:20:00Z',
      stage: 'turn.start',
      message: 'runtime=opencode',
      data: { mode: 'build' },
    },
    {
      scopeId: 's2',
      seq: 2,
      at: '2026-12-13T10:20:01Z',
      stage: 'mcp.call',
      message: 'tools/call fnscope_workspace_write_file ok=true 3ms',
    },
  ];
  const exported = buildSessionExport({
    sessionId: 'session-1',
    scope,
    turns,
    mode: 'build',
    access: 'full',
    focus: { id: 'validate-arguments', name: 'validate_arguments', filePath: 'src/lib.rs' },
    traces: { s2: trace },
    runtime: {
      agent: 'opencode',
      engineName: 'OpenCode',
      engineSessionId: 'ses_d7f6bd820ffe02XCuXISg5qwh3',
    },
    now: new Date('2026-12-13T10:20:30Z'),
  });
  assert.equal(exported.schema, 'fnscope.session.v1');
  assert.equal(exported.sessionId, 'session-1');
  assert.deepEqual(exported.runtime, {
    agent: 'opencode',
    engineName: 'OpenCode',
    engineSessionId: 'ses_d7f6bd820ffe02XCuXISg5qwh3',
  });
  assert.deepEqual(exported.messages[1].trace, trace);
  assert.equal(exported.messages[0].trace, undefined);
  assert.equal(exported.messages[0].ref, 'm1');
  assert.equal(exported.messages[1].ref, 'm2');
  assert.equal(exported.messages[1].toolCalls.length, 2);
  assert.equal(exported.toolCalls.length, 2);
  assert.equal(exported.toolCalls[0].tool, 'workspace.traceSymbol');
  assert.equal(exported.toolCalls[0].observation.ok, true);
  assert.equal(exported.toolCalls[0].observation.durationMs, 4);
  assert.equal(exported.toolCalls[1].scopeId, 's2.1');
  assert.equal(exported.toolCalls[1].tool, 'workspace.read_file');
  assert.deepEqual(exported.toolCalls[0].args, { symbol: 'validate_arguments' });
  assert.equal(
    exported.toolCalls[0].observation.spillPath,
    '/tmp/fnscope-spill/s2/call-1.json'
  );
  assert.equal(exported.toolCalls[0].observation.totalLines, 420);
  assert.equal(exported.messages[1].thinking.length, 1);
  assert.equal(exported.messages[1].thinking[0].step, 1);
  assert.equal(exported.messages[1].thinking[0].summary, 'Short reasoning label');
  assert.equal(exported.messages[1].thinking[0].durationMs, 12);
  assert.equal(
    exported.messages[1].thinking[0].text,
    'Full hidden reasoning line. Second unedited line.'
  );
  assert.equal(
    exported.messages[1].events.some((event) => event.kind === 'ThoughtDelta'),
    false,
    'live-only ThoughtDelta rows must not be exported'
  );

  const midStream = collectThinking([
    {
      seq: 1,
      kind: 'ThoughtDelta',
      payload: { step: 3, text: 'still ' },
      createdAt: '',
    },
    {
      seq: 2,
      kind: 'ThoughtDelta',
      payload: { step: 3, text: 'streaming' },
      createdAt: '',
    },
  ]);
  assert.deepEqual(midStream, []);

  const collected = collectToolCalls('s2', turns[1].events);
  assert.equal(collected.length, 1);
  assert.equal(collected[0].callId, 'call-1');

  const markdown = renderSessionMarkdown(exported);
  assert.match(markdown, /## m1 · user/);
  assert.match(markdown, /## m2 · assistant · complete/);
  assert.match(markdown, /workspace\.traceSymbol/);
  assert.match(markdown, /traced validate_arguments: 9 external/);
  assert.match(markdown, /workspace\.read_file/);
  assert.match(markdown, /Session: session-1/);
  assert.match(markdown, /Focus: validate_arguments \(src\/lib\.rs\)/);
  assert.match(markdown, /### Thinking/);
  assert.match(markdown, /#### Step 1 \(12ms\)/);
  assert.doesNotMatch(markdown, /#### Step 1 · Short reasoning label/);
  assert.doesNotMatch(markdown, /ThoughtDelta/);
  assert.match(markdown, /Full hidden reasoning line\. Second unedited line\./);
  assert.match(markdown, /spillPath: `\/tmp\/fnscope-spill\/s2\/call-1\.json`/);
  assert.match(markdown, /"symbol": "validate_arguments"/);
  assert.match(markdown, /"truncated": true/);
  assert.match(markdown, /"spillPath": "\/tmp\/fnscope-spill\/s2\/call-1\.json"/);
  assert.match(markdown, /- Runtime: OpenCode/);
  assert.match(markdown, /- Engine session: ses_d7f6bd820ffe02XCuXISg5qwh3/);
  assert.match(markdown, /### Trace/);
  assert.match(markdown, /`turn\.start` — runtime=opencode/);
  assert.match(markdown, /`mcp\.call` — tools\/call fnscope_workspace_write_file ok=true 3ms/);
  assert.match(markdown, /"mode": "build"/);

  const filename = exportSessionFilename(exported, 'json');
  assert.match(filename, /^fnscope-stage1-agent-2026-12-13_10-20-30\.json$/);
});

test('multi-step export keeps every message, thought and tool call whole in Markdown', () => {
  const thoughtOne = `${'Analyse the create_record contract and verify the id field. '.repeat(30)}THOUGHT_ONE_END`;
  const thoughtTwo = `${'Check the spill file metadata and confirm the full output path. '.repeat(30)}THOUGHT_TWO_END`;
  assert.ok(thoughtOne.length > 800);
  assert.ok(thoughtTwo.length > 800);
  const turns = [
    { id: 1, role: 'user', content: 'Create a record, inspect the result and report back.', seq: 1 },
    {
      id: 2,
      role: 'assistant',
      content: 'Created rec_42 and verified the spilled output. FINAL_ANSWER_SENTINEL',
      seq: 2,
      status: 'complete',
      events: [
        { seq: 1, kind: 'ThoughtStarted', payload: { step: 1 }, createdAt: '' },
        { seq: 2, kind: 'ThoughtDelta', payload: { step: 1, text: 'partial ' }, createdAt: '' },
        {
          seq: 3,
          kind: 'ThoughtCompleted',
          payload: {
            step: 1,
            durationMs: 1200,
            summary: 'HEADING_SUMMARY_SHOULD_NOT_APPEAR',
            fullText: thoughtOne,
          },
          createdAt: '',
        },
        {
          seq: 4,
          kind: 'ActionProposed',
          callId: 'call-1',
          payload: {
            tool: 'flow.run',
            argsPreview: '{"steps":[{"id":"create"}]}',
            args: {
              steps: [
                { id: 'create', tool: 'workspace.invokeFn', args: { fnId: 'create_record' } },
              ],
              scratchpad: { tenant: 'acme' },
            },
            risk: 'unknown',
          },
          createdAt: '',
        },
        {
          seq: 5,
          kind: 'Observation',
          callId: 'call-1',
          payload: {
            ok: true,
            summary: 'flow completed 2 steps',
            simulated: false,
            durationMs: 45,
            output:
              '{"ok":true,"status":"completed","steps":[{"id":"create","ok":true,"output":{"id":"rec_42","status":"created"}}],"scratchpad":{"id":"rec_42"}}',
          },
          createdAt: '',
        },
        { seq: 6, kind: 'ThoughtStarted', payload: { step: 2 }, createdAt: '' },
        { seq: 7, kind: 'ThoughtDelta', payload: { step: 2, text: 'more ' }, createdAt: '' },
        {
          seq: 8,
          kind: 'ThoughtCompleted',
          payload: {
            step: 2,
            durationMs: 340,
            summary: 'SECOND_SUMMARY_NOT_IN_HEADING',
            fullText: thoughtTwo,
          },
          createdAt: '',
        },
        {
          seq: 9,
          kind: 'ActionProposed',
          callId: 'call-2',
          payload: {
            tool: 'workspace.read_file',
            argsPreview: '{"path":"/tmp/fnscope-spill/s2/call-2.json"}',
            args: { path: '/tmp/fnscope-spill/s2/call-2.json', offset: 1, limit: 50 },
            risk: 'read',
          },
          createdAt: '',
        },
        {
          seq: 10,
          kind: 'Observation',
          callId: 'call-2',
          payload: {
            ok: true,
            summary: 'read spill file',
            simulated: false,
            durationMs: 3,
            output:
              '{"truncated":true,"fullChars":90000,"totalLines":1200,"spillPath":"/tmp/fnscope-spill/s2/call-2.json","headPreview":"first","tailPreview":"last"}',
          },
          createdAt: '',
        },
      ],
    },
    { id: 3, role: 'user', content: 'Thanks, anything else?', seq: 3 },
    { id: 4, role: 'assistant', content: 'Nothing else — all done.', seq: 4, status: 'complete', events: [] },
  ];
  const exported = buildSessionExport({
    sessionId: 'session-multi',
    scope: { id: 'scope-multi', label: 'Multi Step', rootDir: 'agent' },
    turns,
    mode: 'build',
    access: 'full',
    now: new Date('2026-12-16T09:00:00Z'),
  });
  assert.equal(exported.messages.length, 4);
  assert.equal(exported.messages[1].thinking.length, 2);
  assert.equal(exported.messages[1].thinking[0].durationMs, 1200);
  assert.equal(exported.messages[1].thinking[1].text, thoughtTwo);
  assert.equal(exported.toolCalls.length, 2);
  assert.equal(
    exported.messages[1].events.some((event) => event.kind === 'ThoughtDelta'),
    false
  );

  const markdown = renderSessionMarkdown(exported);
  for (const content of [
    'Create a record, inspect the result and report back.',
    'Created rec_42 and verified the spilled output. FINAL_ANSWER_SENTINEL',
    'Thanks, anything else?',
    'Nothing else — all done.',
  ]) {
    assert.ok(markdown.includes(content), `missing message content: ${content}`);
  }
  assert.ok(markdown.includes(thoughtOne), 'first completed thought was cut off');
  assert.ok(markdown.includes(thoughtTwo), 'second completed thought was cut off');
  assert.ok(markdown.includes('#### Step 1 (1200ms)'));
  assert.ok(markdown.includes('#### Step 2 (340ms)'));
  const headings = markdown.split('\n').filter((line) => line.startsWith('#### Step '));
  assert.ok(headings.length >= 2);
  assert.ok(!headings.some((line) => line.includes('HEADING_SUMMARY_SHOULD_NOT_APPEAR')));
  assert.ok(!headings.some((line) => line.includes('SECOND_SUMMARY_NOT_IN_HEADING')));
  assert.ok(!markdown.includes('#### Step 1 ·'));
  assert.ok(!headings.some((line) => line.includes('FINAL_ANSWER_SENTINEL')));
  assert.ok(!markdown.includes('ThoughtDelta'));
  assert.ok(markdown.includes('flow.run'));
  assert.ok(markdown.includes('workspace.read_file'));
  assert.ok(markdown.includes('"fnId": "create_record"'));
  assert.ok(markdown.includes('"name"') || markdown.includes('"tenant": "acme"'));
  assert.ok(markdown.includes('"id": "rec_42"'));
  assert.ok(markdown.includes('"status": "created"'));
  assert.ok(markdown.includes('  - output:\n    ```json\n    {\n'));
  assert.ok(markdown.includes('"spillPath": "/tmp/fnscope-spill/s2/call-2.json"'));
  assert.ok(!markdown.split('\n').some((line) => line.includes('{"ok":true,"status":"completed"')));
});

test('session export runtime carries the tool mode only when provided', () => {
  const base = {
    sessionId: 'session-mode',
    scope: { id: 'scope-mode', label: 'Mode', rootDir: '.' },
    turns: [],
    mode: 'build',
    access: 'full',
    now: new Date('2026-12-19T00:00:00Z'),
  };
  assert.equal(buildSessionExport(base).runtime, undefined);
  const exported = buildSessionExport({
    ...base,
    runtime: { agent: 'opencode', engineName: 'OpenCode', toolMode: 'both' },
  });
  assert.equal(exported.runtime.toolMode, 'both');
  assert.match(renderSessionMarkdown(exported), /- Tool mode: both/);
});

test('engine session ids are shortened while the full id stays copyable', () => {
  assert.equal(shortenSessionId('ses_d7f6bd820ffe02XCuXISg5qwh3'), 'ses_d7f6bd\u2026qwh3');
  assert.equal(shortenSessionId('  short-id  '), 'short-id');
  assert.equal(shortenSessionId(''), '');
  assert.equal(shortenSessionId('a'.repeat(17)), `${'a'.repeat(10)}\u2026aaaa`);
  assert.equal(engineDisplayName('opencode'), 'OpenCode');
  assert.equal(engineDisplayName('builtin'), 'Built-in');
  assert.equal(engineDisplayName('codex'), 'codex');
  assert.equal(engineDisplayName(null), 'Auto');
});

test('thread scroll follows only near the bottom', () => {  assert.equal(isNearBottom({ scrollTop: 900, scrollHeight: 1000, clientHeight: 100 }), true);
  assert.equal(isNearBottom({ scrollTop: 800, scrollHeight: 1000, clientHeight: 100 }), false);
  assert.equal(distanceFromBottom({ scrollTop: 900, scrollHeight: 1000, clientHeight: 100 }), 0);
  assert.equal(distanceFromBottom({ scrollTop: 10, scrollHeight: 1000, clientHeight: 100 }), 890);
  assert.deepEqual(scrollLockState({ scrollTop: 900, scrollHeight: 1000, clientHeight: 100 }, true), {
    locked: true,
    showJump: false,
    alert: false,
  });
  assert.deepEqual(scrollLockState({ scrollTop: 10, scrollHeight: 1000, clientHeight: 100 }, true), {
    locked: false,
    showJump: true,
    alert: true,
  });
  assert.deepEqual(scrollLockState({ scrollTop: 10, scrollHeight: 1000, clientHeight: 100 }, false), {
    locked: false,
    showJump: true,
    alert: false,
  });
});

test('the AI header pill collapses the old badges into one honest state', () => {
  const base = {
    configured: true,
    apiKeySet: true,
    apiKeyHint: '\u20261234',
    baseUrl: 'https://api.openai.com/v1',
    source: 'saved',
  };
  assert.deepEqual(aiStatusPill(base), { label: 'Ready \u00b7 \u20261234', tone: 'ok' });
  assert.deepEqual(
    aiStatusPill({
      ...base,
      apiKeySet: false,
      apiKeyHint: null,
      baseUrl: 'http://127.0.0.1:11434/v1',
    }),
    { label: 'Ready \u00b7 local', tone: 'ok' }
  );
  assert.deepEqual(
    aiStatusPill({ ...base, configured: false, apiKeySet: false, apiKeyHint: null }),
    { label: 'Browser only', tone: 'info' }
  );
  assert.deepEqual(
    aiStatusPill({
      ...base,
      configured: false,
      apiKeySet: false,
      apiKeyHint: null,
      source: 'defaults',
    }),
    { label: 'Needs setup', tone: 'warn' }
  );
  assert.equal(aiStatusPill(null), null);

  assert.equal(isLoopbackBaseUrl('http://localhost:1234/v1'), true);
  assert.equal(isLoopbackBaseUrl('http://127.0.0.1:11434/v1'), true);
  assert.equal(isLoopbackBaseUrl('https://api.openai.com/v1'), false);
  assert.equal(isLoopbackBaseUrl('not a url'), false);

  assert.equal(
    maskedKeyPlaceholder({ apiKeySet: true, apiKeyHint: '\u20261234' }),
    '\u2022\u2022\u2022\u2022\u2022\u20221234'
  );
  assert.equal(
    maskedKeyPlaceholder({ apiKeySet: true, apiKeyHint: null }),
    '\u2022\u2022\u2022\u2022\u2022\u2022'
  );
  assert.match(maskedKeyPlaceholder({ apiKeySet: false, apiKeyHint: null }), /sk-/);
});

test('tool mode selector copy and CLI status stay honest per mode', () => {
  assert.deepEqual(TOOL_MODES, ['mcp', 'code', 'cli', 'both']);
  assert.deepEqual(
    TOOL_MODES.map((mode) => TOOL_MODE_LABEL[mode]),
    ['MCP', 'Code', 'CLI', 'Both']
  );
  assert.equal(
    TOOL_MODE_HELP.mcp,
    "Uses fnscope's MCP tool bridge. Full UI and permission integration."
  );
  assert.equal(
    TOOL_MODE_HELP.code,
    'QuickJS sandbox + small fnscope SDK (fewer tokens).'
  );
  assert.equal(
    TOOL_MODE_HELP.cli,
    'Zero MCP schemas; instructs the assistant to use the fnscope CLI. Starts a fresh engine session.'
  );
  assert.equal(
    TOOL_MODE_HELP.both,
    'Keeps MCP enabled and also exposes the CLI (experimental; MCP schemas still sent).'
  );
  assert.equal(normalizeToolMode(undefined), 'mcp');
  assert.equal(normalizeToolMode('code'), 'code');
  assert.equal(normalizeToolMode('cli'), 'cli');
  assert.equal(normalizeToolMode('both'), 'both');
  assert.equal(normalizeToolMode('invalid'), 'mcp');
  assert.equal(toolModeBadge('mcp'), 'MCP');
  assert.equal(toolModeBadge('code'), 'Code');
  assert.equal(toolModeBadge('cli'), 'CLI');
  assert.equal(toolModeBadge('both'), 'Both');
  assert.equal(toolModeBadge(undefined), '');

  assert.equal(toolModeSwitchWarning('mcp', 'mcp'), null);
  assert.match(toolModeSwitchWarning('code', 'mcp'), /fresh engine session/);
  assert.match(toolModeSwitchWarning('cli', 'mcp'), /fresh engine session/);
  assert.match(toolModeSwitchWarning('both', 'mcp'), /archive stays intact/);

  assert.equal(toolModeBinaryStatus({ toolMode: 'mcp', cliAvailable: true }), null);
  // Code Mode runs its own small runner, so a missing CLI binary is not an error.
  assert.equal(toolModeBinaryStatus({ toolMode: 'code', cliAvailable: false }), null);
  assert.deepEqual(
    toolModeBinaryStatus({ toolMode: 'cli', cliAvailable: true, cliBinary: 'tools/fnscope' }),
    { tone: 'ok', text: 'fnscope CLI: tools/fnscope' }
  );
  assert.deepEqual(
    toolModeBinaryStatus({ toolMode: 'both', cliAvailable: false, cliReason: 'not on PATH' }),
    { tone: 'err', text: 'fnscope CLI unavailable: not on PATH' }
  );
  assert.deepEqual(toolModeBinaryStatus({ toolMode: 'cli', cliAvailable: false }), {
    tone: 'err',
    text: 'fnscope CLI unavailable: fnscope binary not found',
  });
  assert.equal(toolModeEnvOverrideNote(false), null);
  assert.match(toolModeEnvOverrideNote(true), /FNSCOPE_OPENCODE_TOOL_MODE/);
});

test('AI settings default the tool mode to MCP and round-trip every mode', async () => {
  const original = globalThis.fetch;
  const requests = [];
  let reply = {};
  globalThis.fetch = async (url, init) => {
    requests.push({ url: String(url), method: init?.method ?? 'GET', body: init?.body });
    return {
      ok: true,
      status: 200,
      text: async () => JSON.stringify(reply),
      json: async () => reply,
    };
  };
  const base = {
    configured: true,
    apiKeySet: true,
    apiKeyHint: null,
    baseUrl: 'http://127.0.0.1:11434/v1',
    model: 'local',
    enrichScans: false,
    source: 'saved',
    tokenCeiling: 200000,
    compactionMode: 'deterministic',
  };
  try {
    reply = base;
    const missing = await fetchAiSettings();
    assert.equal(missing.toolMode, 'mcp');
    assert.equal(missing.toolModeEnvOverride, false);
    assert.equal(missing.cliAvailable, false);
    assert.equal(missing.cliBinary, '');

    reply = {
      ...base,
      toolMode: 'cli',
      toolModeEnvOverride: true,
      cliAvailable: true,
      cliBinary: ' tools/fnscope ',
    };
    const cli = await fetchAiSettings();
    assert.equal(cli.toolMode, 'cli');
    assert.equal(cli.toolModeEnvOverride, true);
    assert.equal(cli.cliAvailable, true);
    assert.equal(cli.cliBinary, 'tools/fnscope');

    reply = { ...base, toolMode: 'both', cliAvailable: false, cliReason: 'fnscope not on PATH' };
    const both = await fetchAiSettings();
    assert.equal(both.toolMode, 'both');
    assert.equal(both.cliReason, 'fnscope not on PATH');

    reply = { ...base, toolMode: 'code', cliAvailable: false };
    const code = await fetchAiSettings();
    assert.equal(code.toolMode, 'code');
    assert.equal(code.cliAvailable, false);

    reply = { ...base, toolMode: 'nonsense' };
    assert.equal((await fetchAiSettings()).toolMode, 'mcp');

    reply = { ...base, toolMode: 'cli' };
    const saved = await saveAiSettings({
      baseUrl: base.baseUrl,
      model: base.model,
      enrichScans: false,
      tokenCeiling: 200000,
      compactionMode: 'deterministic',
      toolMode: 'cli',
    });
    assert.equal(saved.toolMode, 'cli');
    const put = requests.at(-1);
    assert.equal(put.url, '/api/ai/settings');
    assert.equal(put.method, 'PUT');
    assert.equal(JSON.parse(put.body).toolMode, 'cli');

    reply = { ...base, toolMode: 'code' };
    const savedCode = await saveAiSettings({
      baseUrl: base.baseUrl,
      model: base.model,
      enrichScans: false,
      tokenCeiling: 200000,
      compactionMode: 'deterministic',
      toolMode: 'code',
    });
    assert.equal(savedCode.toolMode, 'code');
    assert.equal(JSON.parse(requests.at(-1).body).toolMode, 'code');
  } finally {
    globalThis.fetch = original;
  }
});

test('the assistant context badge is compact while the full line stays available', () => {
  assert.equal(
    assistantContextBadge({ callers: 2, steps: 6 }),
    '2 callers \u00b7 6 steps'
  );
  assert.equal(assistantContextBadge({ callers: 1, steps: 1 }), '1 caller \u00b7 1 step');
  assert.match(
    assistantContextLine({
      fnId: 'target',
      name: 'target',
      sourceIncluded: true,
      sourceTruncated: false,
      callers: 2,
      callees: 0,
      steps: 6,
      included: 1,
    }),
    /^Context sent: selected source/
  );
});

test('JSON preview summaries stay short and honest', () => {
  assert.equal(jsonSummary({ a: 1, b: 2 }), 'object \u00b7 2 keys');
  assert.equal(jsonSummary([1, 2, 3]), 'array \u00b7 3 items');
  assert.equal(jsonSummary('abc'), 'string \u00b7 3 chars');
  assert.equal(jsonSummary(null), 'null');
  assert.equal(jsonSummary(4), 'number');
  assert.equal(jsonSummary(true), 'boolean');
  assert.deepEqual(parseJsonText('{"a":1}'), { ok: true, value: { a: 1 } });
  assert.equal(parseJsonText('{').ok, false);
});

test('JSON highlight escapes markup and colours keys, strings and literals', () => {
  const html = highlightJson('{ "a": "<x>", "b": true, "c": 2 }');
  assert.ok(html.includes('json-key'));
  assert.ok(html.includes('json-string'));
  assert.ok(html.includes('json-bool'));
  assert.ok(html.includes('json-num'));
  assert.ok(html.includes('&lt;x&gt;'));
  assert.ok(!html.includes('<x>'));
});

test('run step states follow the replay index and failure marker', () => {
  const base = {
    fnId: 'f',
    phase: 'revealing',
    stepIndex: 1,
    stepIds: ['a', 'b', 'c'],
    failedStepId: null,
    startedAt: 0,
    finishedAt: null,
    ok: null,
  };
  assert.equal(runStepState(base, 'f', 0, 'a'), 'done');
  assert.equal(runStepState(base, 'f', 1, 'b'), 'active');
  assert.equal(runStepState(base, 'f', 2, 'c'), 'pending');
  assert.equal(runStepState({ ...base, phase: 'done' }, 'f', 2, 'c'), 'done');
  assert.equal(runStepState({ ...base, phase: 'failed', failedStepId: 'b' }, 'f', 0, 'a'), 'done');
  assert.equal(runStepState({ ...base, phase: 'failed', failedStepId: 'b' }, 'f', 1, 'b'), 'failed');
  assert.equal(runStepState({ ...base, phase: 'failed', failedStepId: 'b' }, 'f', 2, 'c'), 'pending');
  assert.equal(runStepState(base, 'other', 1, 'b'), 'idle');
  assert.equal(runStatusText(base, 3), 'Step 2/3');
  assert.equal(runStatusText({ ...base, phase: 'done' }, 3), 'Completed');
});

test('JSON explorer rows are preorder with depth, type and branch counts', () => {
  const rows = treeRowsFor({ a: 1, b: { c: true }, d: [null] }, 'record');
  assert.equal(rows[0].label, 'record');
  assert.equal(rows[0].kind, 'branch');
  assert.equal(rows[0].count, 3);
  assert.equal(rows[0].depth, 0);
  assert.deepEqual(rows.find((row) => row.label === 'a')?.path, ['a']);
  assert.equal(rows.find((row) => row.label === 'b')?.kind, 'branch');
  assert.equal(rows.find((row) => row.label === 'c')?.depth, 2);
  assert.equal(rows.find((row) => row.label === 'd')?.type, 'array');
  assert.equal(pathText('record', ['b', 'c']), 'record / b / c');
});

test('JSON explorer writes, renames and deletes without mutating the input', () => {
  const root = { a: 1, b: { c: true }, d: ['x', 'y'] };
  const edited = setAt(root, ['b', 'c'], false);
  assert.equal(getAt(edited, ['b', 'c']), false);
  assert.equal(root.b.c, true);

  const renamed = renameKeyAt(root, ['a'], 'alpha');
  assert.deepEqual(Object.keys(renamed), ['alpha', 'b', 'd']);

  const removed = deleteAt(root, ['d', 0]);
  assert.deepEqual(getAt(removed, ['d']), ['y']);
  assert.deepEqual(root.d, ['x', 'y']);

  assert.deepEqual(blankArrayItem([{ id: 1 }]), {});
  assert.equal(blankArrayItem([2]), 0);
  assert.equal(blankArrayItem([false]), false);
  assert.equal(blankArrayItem(['x']), '');
});

test('JSON explorer scalar parsing keeps null, booleans, numbers and text distinct', () => {
  assert.equal(parseScalarText(''), null);
  assert.equal(parseScalarText('null'), null);
  assert.equal(parseScalarText('true'), true);
  assert.equal(parseScalarText('false'), false);
  assert.equal(parseScalarText('42'), 42);
  assert.equal(parseScalarText('-1.5'), -1.5);
  assert.equal(parseScalarText('hello'), 'hello');
  assert.deepEqual(parseScalarText('{"x":1}'), { x: 1 });
  assert.deepEqual(parseScalarText('[1,2]'), [1, 2]);
});

test('node view walks forward and backward from the anchor only', () => {
  const graph = graphOf([
    fnRecord({
      id: 'a',
      name: 'a',
      steps: [{ id: 'step-1', callsFnId: 'b' }],
    }),
    fnRecord({
      id: 'b',
      name: 'b',
      steps: [{ id: 'step-1', callsFnId: 'c' }],
    }),
    fnRecord({ id: 'c', name: 'c', steps: [] }),
    fnRecord({
      id: 'x',
      name: 'x',
      steps: [{ id: 'step-1', callsFnId: 'a' }],
    }),
  ]);

  const forward = buildNodeView(graph, 'a', 'forward');
  assert.deepEqual(
    forward.nodes.map((fn) => fn.id),
    ['a', 'b', 'c']
  );
  assert.deepEqual(
    forward.edges.map((edge) => `${edge.from}->${edge.to}:${edge.stepId}`),
    ['a->b:step-1', 'b->c:step-1']
  );

  const backward = buildNodeView(graph, 'a', 'backward');
  assert.deepEqual(
    backward.nodes.map((fn) => fn.id),
    ['a', 'x']
  );
  assert.deepEqual(
    backward.edges.map((edge) => `${edge.from}->${edge.to}:${edge.stepId}`),
    ['x->a:step-1']
  );

  const limited = buildNodeView(graph, 'a', 'forward', 2);
  assert.deepEqual(
    limited.nodes.map((fn) => fn.id),
    ['a', 'b']
  );
  assert.equal(limited.truncated, true);
  assert.equal(globalStepId('a', 'step-1'), 'a:step-1');
});

test('node canvas fits and zooms around a point', () => {
  const single = fitCanvas(1000, 800, 260, 116);
  assert.ok(single.zoom > 1 && single.zoom <= 1.6, `single zoom ${single.zoom}`);
  assert.ok(single.x > 0 && single.y > 0);

  const pair = fitCanvas(1000, 800, 540, 116);
  assert.ok(pair.zoom > 1 && pair.zoom <= 1.6);

  const wide = fitCanvas(900, 600, 1380, 536);
  assert.ok(wide.zoom < 1 && wide.zoom >= 0.1);
  const centerX = wide.x + (1380 * wide.zoom) / 2;
  const centerY = wide.y + (536 * wide.zoom) / 2;
  assert.ok(Math.abs(centerX - 450) < 0.001);
  assert.ok(Math.abs(centerY - 300) < 0.001);

  const smallViewport = fitCanvas(400, 300, 800, 600);
  assert.ok(smallViewport.zoom >= 0.1 && smallViewport.zoom < 1);
  assert.ok(smallViewport.x > 0 && smallViewport.y > 0);

  assert.equal(clampZoom(99), MAX_ZOOM);
  const zoomed = zoomAtPoint({ zoom: 1, x: 0, y: 0 }, 2, 100, 100);
  assert.equal(zoomed.zoom, 2);
  assert.deepEqual({ x: zoomed.x, y: zoomed.y }, { x: -100, y: -100 });

  assert.deepEqual(placePopover({ left: 100, top: 100, width: 212, height: 68 }, [], 1000, 700), {
    left: 322,
    top: 100,
  });
  const anchor = { left: 100, top: 100, width: 212, height: 68 };
  const blockedRight = { left: 350, top: 100, width: 212, height: 68 };
  const placed = placePopover(anchor, [anchor, blockedRight], 1000, 700);
  const overlaps = (rect, other) =>
    rect.left < other.left + other.width &&
    rect.left + 324 > other.left &&
    rect.top < other.top + other.height &&
    rect.top + 260 > other.top;
  assert.equal(overlaps(placed, anchor), false);
  assert.equal(overlaps(placed, blockedRight), false);
  assert.ok(
    Math.abs(placed.left - anchor.left) + Math.abs(placed.top - (anchor.top + anchor.height)) <=
      30,
    'popover stays next to its own card'
  );
});

test('node blocks label kind and detect downstream leaves', () => {
  assert.equal(nodeKindLabel({ name: 'constructor', className: undefined }), 'CTOR');
  assert.equal(nodeKindLabel({ name: 'add', className: 'Counter' }), 'CLASS');
  assert.equal(nodeKindLabel({ name: 'add', className: undefined }), 'FN');
  assert.equal(isLeafFunction({ steps: [] }), true);
  assert.equal(isLeafFunction({ steps: [{ id: 's', callsFnId: 'next' }] }), false);
});

test('ui state normalizes persisted values and clamps panel sizes', () => {
  const saved = normalizeUiState({
    scopeId: ' project-2 ',
    selectedFnId: ' fn-1 ',
    view: 'node',
    nodeDirection: 'backward',
    sidebarOpen: true,
    sidebarWidth: 999,
    terminalOpen: true,
    terminalHeight: 4,
    terminalTab: 'cards',
    terminalSessionId: ' term-7 ',
    theme: 'graphite',
  });
  assert.equal(saved.scopeId, 'project-2');
  assert.equal(saved.selectedFnId, 'fn-1');
  assert.equal(saved.view, 'node');
  assert.equal(saved.nodeDirection, 'backward');
  assert.equal(saved.sidebarOpen, true);
  assert.equal(saved.sidebarWidth, 480);
  assert.equal(saved.terminalOpen, true);
  assert.equal(saved.terminalHeight, 120);
  assert.equal(saved.terminalMaximized, false);
  assert.deepEqual(saved.terminalHistory, []);
  assert.equal(saved.terminalTab, 'cards');
  assert.equal(saved.terminalSessionId, 'term-7');
  assert.equal(saved.theme, 'graphite');

  const fallback = normalizeUiState({
    view: 'bogus',
    nodeDirection: 'sideways',
    sidebarOpen: 'yes',
    sidebarWidth: Number.NaN,
    terminalHeight: 9999,
    terminalTab: 'sideways',
    terminalSessionId: 42,
    theme: 'neon',
  });
  assert.equal(fallback.view, 'story');
  assert.equal(fallback.nodeDirection, 'forward');
  assert.equal(fallback.sidebarOpen, null);
  assert.equal(fallback.sidebarWidth, 270);
  assert.equal(fallback.terminalHeight, 480);
  assert.equal(fallback.terminalTab, 'pty');
  assert.equal(fallback.terminalSessionId, null);
  assert.equal(fallback.theme, 'paper');
  assert.equal(normalizeUiState(null).scopeId, null);
  assert.equal(normalizeUiState({}).terminalTab, 'pty');

  assert.equal(clampSidebarWidth(100), 220);
  assert.equal(clampSidebarWidth(500), 480);
  assert.equal(clampTerminalHeight(4), 120);
  assert.equal(clampTerminalHeight(9999), 480);

  const historyState = normalizeUiState({
    terminalHistory: [' ls ', '', 3, 'cd src'],
    terminalMaximized: true,
  });
  assert.deepEqual(historyState.terminalHistory, ['ls', 'cd src']);
  assert.equal(historyState.terminalMaximized, true);
});

test('assistant drawer width clamps, defaults and survives a restore', () => {
  assert.equal(ASSISTANT_MIN, 320);
  assert.equal(ASSISTANT_MAX, 720);
  assert.equal(ASSISTANT_DEFAULT, 340);
  assert.equal(clampAssistantWidth(200), 320);
  assert.equal(clampAssistantWidth(999), 720);
  assert.equal(clampAssistantWidth(420.6), 421);

  assert.equal(normalizeUiState({}).assistantWidth, 340);
  assert.equal(normalizeUiState({ assistantWidth: 900 }).assistantWidth, 720);
  assert.equal(normalizeUiState({ assistantWidth: 100 }).assistantWidth, 320);
  assert.equal(normalizeUiState({ assistantWidth: 'wide' }).assistantWidth, 340);
  assert.equal(normalizeUiState({ assistantWidth: Number.NaN }).assistantWidth, 340);
  // The explorer and the dock keep independent widths in one snapshot.
  const both = normalizeUiState({ sidebarWidth: 400, assistantWidth: 500 });
  assert.equal(both.sidebarWidth, 400);
  assert.equal(both.assistantWidth, 500);
});

test('ui state normalizes live operator HUD settings', () => {
  const defaults = normalizeUiState({});
  assert.equal(defaults.liveOperatorEnabled, false);
  assert.equal(defaults.liveOperatorPos, null);
  assert.equal(defaults.liveOperatorSpeakReplies, true);
  assert.equal(defaults.liveOperatorComposerHeight, 0);

  const saved = normalizeUiState({
    liveOperatorEnabled: true,
    liveOperatorPos: { x: 12.6, y: 99.2 },
    liveOperatorSpeakReplies: false,
    liveOperatorComposerHeight: 150,
  });
  assert.equal(saved.liveOperatorEnabled, true);
  assert.deepEqual(saved.liveOperatorPos, { x: 13, y: 99 });
  assert.equal(saved.liveOperatorSpeakReplies, false);
  assert.equal(saved.liveOperatorComposerHeight, 150);

  const invalid = normalizeUiState({
    liveOperatorEnabled: 'yes',
    liveOperatorPos: { x: '12', y: 4 },
    liveOperatorSpeakReplies: 'yes',
    liveOperatorComposerHeight: 'big',
  });
  assert.equal(invalid.liveOperatorEnabled, false);
  assert.equal(invalid.liveOperatorPos, null);
  assert.equal(invalid.liveOperatorSpeakReplies, true);
  assert.equal(invalid.liveOperatorComposerHeight, 0);
});

test('live operator HUD exposes a persisted horizontal width handle', () => {
  const read = (relative) => readFileSync(join(root, relative), 'utf8');
  const hud = read('src/assistant/LiveOperatorHud.tsx');
  const resize = read('src/assistant/useHudWidthResize.tsx');
  assert.match(hud, /useHudWidthResize/);
  assert.match(hud, /<HudWidthHandle/);
  assert.match(hud, /widthResize\.begin\(event, panel\.width, panel\.alignRight\)/);
  assert.match(hud, /widthResize\.reset/);
  assert.match(resize, /data-live-operator-width-handle/);
  assert.match(resize, /aria-orientation="vertical"/);
  assert.match(resize, /aria-label="Resize Live Operator width"/);
  assert.match(resize, /clampHudPanelWidth/);
  assert.match(resize, /fnscope\.liveOperatorPanelWidth/);
  assert.match(resize, /beginWidthResize|const begin =/);
  assert.match(resize, /pointermove/);
  assert.match(resize, /persistWidth\(next\)/);
  assert.match(resize, /persistWidth\(0\)/);
});

test('takeover pub/sub reports the session once per event and unsubscribes', () => {
  const seen = [];
  const unsubscribe = subscribeTakeover((sessionId) => seen.push(sessionId));
  reportTakeover('term-1');
  reportTakeover(' term-2 ');
  reportTakeover('   ');
  assert.deepEqual(seen, ['term-1', 'term-2']);

  unsubscribe();
  reportTakeover('term-3');
  assert.deepEqual(seen, ['term-1', 'term-2']);

  const survived = [];
  const broken = subscribeTakeover(() => {
    throw new Error('listener failed');
  });
  const healthy = subscribeTakeover((sessionId) => survived.push(sessionId));
  reportTakeover('term-4');
  broken();
  healthy();
  assert.deepEqual(survived, ['term-4']);
});

test('takeover gate claims every real key in an agent session, never a user one', () => {
  const agent = createTakeoverGate('agent');
  assert.equal(agent.claim(), true);
  assert.equal(agent.claim(), true);

  const user = createTakeoverGate('user');
  assert.equal(user.claim(), false);
  assert.equal(user.claim(), false);
});

test('terminal session and output normalizers keep valid rows and reject junk', () => {
  assert.deepEqual(
    normalizeTerminalSession({
      id: ' term-1 ',
      title: '  ',
      owner: 'agent',
      status: 'running',
      exitCode: 3,
      command: 'ls',
    }),
    {
      id: 'term-1',
      title: 'term-1',
      owner: 'agent',
      status: 'running',
      exitCode: 3,
      command: 'ls',
    }
  );
  assert.equal(normalizeTerminalSession({ id: 'x', owner: 'robot', status: 'idle' }), null);
  assert.equal(normalizeTerminalSession({ id: 'x', owner: 'user', status: 'sleeping' }), null);
  assert.equal(normalizeTerminalSession({ owner: 'user', status: 'idle' }), null);
  assert.equal(
    normalizeTerminalSession({
      id: 'term-scoped',
      owner: 'user',
      status: 'idle',
      scopeId: ' project-a ',
    }).scopeId,
    'project-a'
  );

  const output = normalizeTerminalOutput(
    {
      sessionId: 'term-1',
      status: 'exited',
      exitCode: 0,
      command: 'ls',
      durationMs: 12,
      text: 'done\r\n',
    },
    'test-output'
  );
  assert.equal(output.status, 'exited');
  assert.equal(output.exitCode, 0);
  assert.equal(output.digest, null);
  assert.equal(output.durationMs, 12);
  assert.equal(output.text, 'done\r\n');
  assert.throws(
    () => normalizeTerminalOutput({ sessionId: 's', status: 'bogus', text: '' }, 'test-output'),
    SyntaxError
  );
  assert.throws(
    () => normalizeTerminalOutput({ sessionId: 's', status: 'idle' }, 'test-output'),
    SyntaxError
  );

  const bytes = decodeTerminalBytes(Buffer.from('A\x1b[31m', 'binary').toString('base64'));
  assert.deepEqual(Array.from(bytes), [65, 27, 91, 51, 49, 109]);
});

test('terminal gap frames expose the missed count and ignore junk', () => {
  assert.equal(parseTerminalGap('{"missed":7}'), 7);
  assert.equal(parseTerminalGap('{"missed":0}'), 0);
  assert.equal(parseTerminalGap('{"missed":2.9}'), 2);
  assert.equal(parseTerminalGap('{"missed":-1}'), null);
  assert.equal(parseTerminalGap('{"missed":"seven"}'), null);
  assert.equal(parseTerminalGap('not json'), null);
  assert.equal(parseTerminalGap('null'), null);
});

test('cancelling a turn posts to the scope route and reports the live count', async () => {
  const calls = [];
  const original = globalThis.fetch;
  globalThis.fetch = async (url, options) => {
    calls.push({ url, method: options?.method });
    return new Response(JSON.stringify({ ok: true, cancelled: 2 }), {
      status: 200,
      headers: { 'content-type': 'application/json' },
    });
  };
  try {
    const cancelled = await cancelAssistantTurn({ id: 'project-abc', compatibility: false });
    assert.equal(cancelled, 2);
    assert.equal(calls.length, 1);
    assert.equal(calls[0].url, '/api/scopes/project-abc/assistant/cancel');
    assert.equal(calls[0].method, 'POST');
  } finally {
    globalThis.fetch = original;
  }
});

test('a legacy compatibility scope has no server turn to cancel', async () => {
  const original = globalThis.fetch;
  globalThis.fetch = async () => {
    throw new Error('compatibility scopes must not call the cancel route');
  };
  try {
    assert.equal(await cancelAssistantTurn({ id: 'default', compatibility: true }), 0);
  } finally {
    globalThis.fetch = original;
  }
});

test('a page hide cancels through a beacon on the scope route', () => {
  const beacons = [];
  const original = globalThis.navigator;
  Object.defineProperty(globalThis, 'navigator', {
    configurable: true,
    value: {
      sendBeacon: (url) => {
        beacons.push(url);
        return true;
      },
    },
  });
  try {
    cancelAssistantTurnOnUnload({ id: 'project-xyz', compatibility: false });
    cancelAssistantTurnOnUnload({ id: 'default', compatibility: true });
    assert.deepEqual(beacons, ['/api/scopes/project-xyz/assistant/cancel']);
  } finally {
    Object.defineProperty(globalThis, 'navigator', { configurable: true, value: original });
  }
});

test('terminal stream forwards gap events to the gap handler', () => {
  const original = globalThis.EventSource;
  const sources = [];
  class FakeEventSource {
    constructor(url) {
      this.url = url;
      this.listeners = new Map();
      sources.push(this);
    }
    addEventListener(name, listener) {
      const list = this.listeners.get(name) ?? [];
      list.push(listener);
      this.listeners.set(name, list);
    }
    emit(name, data) {
      for (const listener of this.listeners.get(name) ?? []) listener({ data });
    }
    close() {}
  }
  globalThis.EventSource = FakeEventSource;
  try {
    const gaps = [];
    subscribeTerminalSession('term-1', {
      onOutput: () => {},
      onStatus: () => {},
      onGap: (missed) => gaps.push(missed),
    });
    assert.equal(sources[0].url, '/api/terminal/sessions/term-1/stream');
    sources[0].emit('gap', '{"missed":5}');
    sources[0].emit('gap', '{"missed":2}');
    sources[0].emit('gap', 'not json');
    assert.deepEqual(gaps, [5, 2]);
  } finally {
    globalThis.EventSource = original;
  }
});

test('terminal first open keeps a live saved tab, falls back, or creates', () => {
  const sessions = [{ id: 'term-a' }, { id: 'term-b' }];
  assert.deepEqual(planFirstTerminalOpen(sessions, ' term-b '), {
    kind: 'keep',
    sessionId: 'term-b',
  });
  assert.deepEqual(planFirstTerminalOpen(sessions, 'term-gone'), {
    kind: 'select',
    sessionId: 'term-a',
  });
  assert.deepEqual(planFirstTerminalOpen([], 'term-gone'), { kind: 'create' });
  assert.deepEqual(planFirstTerminalOpen([], null), { kind: 'create' });
});

test('terminal scope planning never reuses another project user shell', () => {
  const sessions = [
    { id: 'term-a', owner: 'user', scopeId: 'project-a' },
    { id: 'term-b', owner: 'user', scopeId: 'project-b' },
    { id: 'term-agent', owner: 'agent', scopeId: 'project-a' },
  ];
  assert.equal(matchingUserShell(sessions, 'project-b')?.id, 'term-b');
  assert.equal(matchingUserShell(sessions, 'project-c'), null);
  // Saved scoped shell in the active scope stays selected.
  assert.deepEqual(planFirstTerminalOpen(sessions, 'term-b', 'project-b'), {
    kind: 'keep',
    sessionId: 'term-b',
  });
  // A saved user shell from another project must not win.
  assert.deepEqual(planFirstTerminalOpen(sessions, 'term-a', 'project-b'), {
    kind: 'select',
    sessionId: 'term-b',
  });
  // No shell for the active scope creates one instead of inheriting project-a.
  assert.deepEqual(planFirstTerminalOpen(sessions, 'term-a', 'project-c'), {
    kind: 'create',
  });
  assert.deepEqual(planFirstTerminalOpen([], null, 'project-c'), { kind: 'create' });
  // Explicit agent sessions still open when shown, even outside the scope.
  assert.deepEqual(planFirstTerminalOpen(sessions, 'term-agent', 'project-c'), {
    kind: 'keep',
    sessionId: 'term-agent',
  });
});

test('terminal scope cwd lookup and scoped session creation use the scope id', async () => {
  const calls = [];
  const original = globalThis.fetch;
  globalThis.fetch = async (url, init) => {
    calls.push({ url, init });
    if (String(url).startsWith('/api/terminal/scope-cwd')) {
      return new Response(JSON.stringify({ scopeId: 'project-a', cwd: '/repo/project-a' }), {
        status: 200,
        headers: { 'content-type': 'application/json' },
      });
    }
    return new Response(
      JSON.stringify({ id: 'term-1', title: 'shell', owner: 'user', status: 'idle', scopeId: 'project-a' }),
      { status: 200, headers: { 'content-type': 'application/json' } }
    );
  };
  try {
    assert.equal(await fetchTerminalScopeCwd('project a'), '/repo/project-a');
    const created = await createTerminalSession({
      owner: 'user',
      scopeId: 'project-a',
      rows: 24,
      cols: 80,
    });
    assert.equal(created.scopeId, 'project-a');
    assert.equal(calls[0].url, '/api/terminal/scope-cwd?scopeId=project%20a');
    assert.equal(JSON.parse(calls[1].init.body).scopeId, 'project-a');
  } finally {
    globalThis.fetch = original;
  }
});

test('live shell matcher binds a shell row to the newest live agent session', () => {
  const sessions = [
    { id: 'term-old', owner: 'agent', command: 'npm test', status: 'exited' },
    { id: 'term-user', owner: 'user', command: 'npm test', status: 'running' },
    { id: 'term-run', owner: 'agent', command: 'npm test', status: 'running' },
  ];
  assert.equal(findLiveShellSession(sessions, 'npm test'), 'term-run');
  assert.equal(findLiveShellSession(sessions, 'npm test\u2026'), 'term-run');
  assert.equal(findLiveShellSession(sessions, 'echo other'), null);
  assert.equal(findLiveShellSession(sessions, '', 'term-explicit'), 'term-explicit');
  assert.equal(findLiveShellSession(sessions, 'npm', ' term-2 '), 'term-2');
});

test('terminal tab helpers build stable ids and roving navigation indexes', () => {
  assert.equal(tabDomId('cards'), 'terminal-tab-cards');
  assert.equal(panelDomId('term-1'), 'terminal-panel-term-1');
  assert.equal(nextTabIndex(0, 3, 'ArrowLeft'), 2);
  assert.equal(nextTabIndex(2, 3, 'ArrowRight'), 0);
  assert.equal(nextTabIndex(1, 3, 'Home'), 0);
  assert.equal(nextTabIndex(1, 3, 'End'), 2);
  assert.equal(nextTabIndex(1, 0, 'Home'), null);
  assert.equal(nextTabIndex(1, 3, 'Tab'), null);
});

test('terminal input posts serialize per session', async () => {
  const calls = [];
  let releaseFirst;
  const firstGate = new Promise((resolve) => {
    releaseFirst = resolve;
  });
  const originalFetch = globalThis.fetch;
  globalThis.fetch = async (_url, init) => {
    const input = JSON.parse(init.body).input;
    calls.push(input);
    if (input === 'a') await firstGate;
    return new Response(null, { status: 204 });
  };
  try {
    const first = writeTerminalInput('term-queue', 'a');
    const second = writeTerminalInput('term-queue', 'b');
    await new Promise((resolve) => setTimeout(resolve, 0));
    assert.deepEqual(calls, ['a']);
    releaseFirst();
    await Promise.all([first, second]);
    assert.deepEqual(calls, ['a', 'b']);
  } finally {
    globalThis.fetch = originalFetch;
  }
});

test('terminal detects path completion context and quotes spaces', () => {
  assert.deepEqual(pathCompletionContext('cd Vid'), {
    command: 'cd',
    prefix: 'Vid',
    directoriesOnly: true,
  });
  assert.deepEqual(pathCompletionContext('cd '), {
    command: 'cd',
    prefix: '',
    directoriesOnly: true,
  });
  assert.deepEqual(pathCompletionContext('ls Do'), {
    command: 'ls',
    prefix: 'Do',
    directoriesOnly: false,
  });
  assert.equal(pathCompletionContext('echo hi'), null);
  assert.equal(pathCompletionContext('ls -l'), null);
  assert.equal(pathCompletionContext('cd'), null);
  assert.equal(pathCompletionContext('cd "Program Files').prefix, '"Program Files');
  assert.equal(quoteCompletion('Program Files'), '"Program Files"');
  assert.equal(quoteCompletion('Videos'), 'Videos');
});

test('terminal tokenizes commands and shortens the prompt path', () => {
  assert.deepEqual(tokenizeCommand('fnscope scan "my folder"'), ['fnscope', 'scan', 'my folder']);
  assert.equal(isWorkspaceCommand('fnscope scan .'), true);
  assert.equal(isWorkspaceCommand('./target/release/fnscope open src'), true);
  assert.equal(isWorkspaceCommand('fnscope.exe scan .'), true);
  assert.equal(isWorkspaceCommand('fnscope --help'), false);
  assert.equal(isWorkspaceCommand('echo fnscope scan .'), false);
  assert.equal(shortCwd('/home/user/project/src'), '…/project/src'); // culture-allow: absolute path: test input for POSIX cwd shortening
  assert.equal(shortCwd('C:\\Users\\me\\app'), '…/me/app'); // culture-allow: absolute path: test input for Windows cwd shortening
  assert.equal(shortCwd('/srv'), '/srv');
  assert.equal(promptFor('/home/user/project'), '…/user/project $'); // culture-allow: absolute path: test input for the prompt path
  assert.equal(promptFor(null), 'workspace $');
});

test('terminal formats listings, JSON, fnscope summaries and errors', () => {
  const listing = formatTerminalOutput(
    'Directory: ./src\n\nMode      LastWriteTime        Length Name\n----      -------------        ------ ----\nd-----    12/4/2026 8:10 PM          src\n-a----    12/4/2026 8:10 PM    567   Cargo.toml\n',
    { command: 'ls', cwd: null, exitCode: 0 }
  );
  const table = listing.blocks.find((block) => block.kind === 'table');
  assert.ok(table, 'listing becomes a table');
  assert.equal(table.caption, './src');
  assert.deepEqual(table.rows[0], ['src', '12/4/2026 8:10 PM', '', 'd-----']);
  assert.deepEqual(table.rows[1], ['Cargo.toml', '12/4/2026 8:10 PM', '567', '-a----']);
  assert.deepEqual(table.rowKinds, ['dir', 'file']);

  const json = formatTerminalOutput('{"ok":true,"count":2}', {
    command: 'echo',
    cwd: null,
    exitCode: 0,
  });
  assert.equal(json.blocks[0].kind, 'json');
  assert.deepEqual(json.blocks[0].value, { ok: true, count: 2 });

  const summary = formatTerminalOutput(
    'scanning ./app ...\nscanned 6 functions in 3 files\nstored 6 functions in 2 files in ./fnscope.db',
    { command: 'fnscope scan .', cwd: null, exitCode: 0 }
  );
  const metrics = summary.blocks.find((block) => block.kind === 'metrics');
  assert.ok(metrics, 'fnscope scan gets metrics');
  assert.deepEqual(
    metrics.items.map((item) => `${item.label}=${item.value}`),
    ['Functions=6', 'Files=2']
  );
  const details = summary.blocks.find((block) => block.kind === 'keyValue');
  assert.ok(details, 'store path is a detail row');
  assert.equal(details.entries[0].value, './fnscope.db');

  const genericTable = formatTerminalOutput(
    'NAME   READY   STATUS\n----   -----   ------\nweb    1       Running',
    { command: 'kubectl get pods', cwd: null, exitCode: 0 }
  );
  const kubernetes = genericTable.blocks.find((block) => block.kind === 'table');
  assert.ok(kubernetes, 'generic aligned columns become a table');
  assert.deepEqual(kubernetes.columns.map((column) => column.label), ['NAME', 'READY', 'STATUS']);
  assert.deepEqual(kubernetes.rows[0], ['web', '1', 'Running']);

  const failure = formatTerminalOutput('error: cannot open file', {
    command: 'cat missing.txt',
    cwd: null,
    exitCode: 1,
  });
  assert.equal(failure.blocks[0].tone, 'err');
  assert.equal(stripAnsi('\u001b[31mred\u001b[0m'), 'red');
});

test('terminal suggestions rank history and skip exact commands', () => {
  assert.deepEqual(suggestCommands('cl', [], ['clear', 'cls', 'cd']), ['clear', 'cls']);
  assert.deepEqual(suggestCommands('git', ['git status'], ['git diff']), [
    'git status',
    'git diff',
  ]);
  assert.deepEqual(suggestCommands('clear', [], ['clear', 'cls']), []);
  assert.deepEqual(suggestCommands('c', ['clear', 'cargo test'], ['cd'], 2), [
    'cargo test',
    'clear',
  ]);
  assert.deepEqual(suggestCommands('', ['clear'], ['clear']), []);
});

test('every project preset fills the stack and keeps the typed fields', () => {
  assert.equal(PROJECT_PRESETS.length, 4);
  const base = { path: './demo', name: 'demo', language: '', framework: '', database: '', notes: 'orders API' };
  for (const preset of PROJECT_PRESETS) {
    const applied = applyPreset(base, preset);
    assert.equal(applied.language, preset.language);
    assert.equal(applied.framework, preset.framework);
    assert.equal(applied.database, preset.database);
    assert.equal(applied.path, './demo');
    assert.equal(applied.name, 'demo');
    assert.equal(applied.notes, 'orders API');
  }
  assert.deepEqual(
    PROJECT_PRESETS.map((preset) => preset.label),
    [
      'TypeScript + NestJS + Prisma',
      'Python + FastAPI + SQLAlchemy',
      'Go + Gin',
      'Rust + Axum',
    ]
  );
});

test('freeform stack values survive edits and are never rejected', () => {
  const rust = applyPreset(
    { path: './demo', name: 'demo', language: '' },
    PROJECT_PRESETS[3]
  );
  const edited = { ...rust, database: 'SurrealDB' };
  assert.deepEqual(validateBlueprintDraft(edited), {});
  assert.equal(buildCreatePayload(edited).database, 'SurrealDB');
  assert.equal(buildCreatePayload(edited).framework, 'Axum');

  const unknown = { path: './x', name: 'x', language: 'Elixir', framework: 'Phoenix', database: 'None' };
  assert.deepEqual(validateBlueprintDraft(unknown), {});
  assert.equal(buildCreatePayload(unknown).language, 'Elixir');
});

test('folder-first new project requires only a folder and derives the workspace name', () => {
  const errors = validateBlueprintDraft({ path: '  ', name: '', language: '\t' });
  assert.deepEqual(Object.keys(errors), ['path']);
  assert.ok(errors.path);
  assert.deepEqual(validateBlueprintDraft({ path: './demo', name: '', language: '' }), {});
  assert.deepEqual(validateBlueprintDraft({ path: './demo', name: 'demo', language: 'Go' }), {});
  assert.deepEqual(buildCreatePayload({ path: './orders-api/', name: '', language: '' }), {
    path: './orders-api/',
    name: 'orders-api',
    language: '',
  });
  assert.equal(buildCreatePayload({ path: '.', name: '', language: '' }).name, '');
  assert.equal(buildCreatePayload({ path: 'C:\\work\\billing', name: '', language: '' }).name, 'billing'); // culture-allow: absolute path: test input for Windows folder names
});

test('new project dialog is folder-first with optional blueprint metadata', async () => {
  const entry = `
    import React from 'react';
    import { renderToStaticMarkup } from 'react-dom/server';
    import NewProjectDialog from './src/projects/NewProjectDialog';
    export function render() {
      return renderToStaticMarkup(React.createElement(NewProjectDialog, {
        open: true, onClose: () => {}, onCreated: () => {},
      }));
    }
  `;
  const outfile = join(outDir, 'new-project-render.mjs');
  await build({
    stdin: { contents: entry, resolveDir: root, loader: 'tsx' },
    bundle: true,
    format: 'esm',
    platform: 'node',
    outfile,
    logLevel: 'silent',
    banner: {
      js: "import { createRequire as __createRequire } from 'node:module'; const require = __createRequire(import.meta.url);",
    },
  });
  const { render } = await import(pathToFileURL(outfile).href);
  const html = render();
  assert.match(html, /Folder path/);
  assert.match(html, /Workspace name \(derived from folder\)/);
  assert.match(html, /data-project-blueprint-details/);
  assert.match(html, /Blueprint metadata \(optional\)/);
  assert.match(html, /Language \(optional\)/);
  assert.match(html, /Opens as/);
  assert.match(html, /Open folder/);
  assert.doesNotMatch(html, /Create project|Stack values are blueprint metadata only/);
  const dialog = readFileSync(join(root, 'src/projects/NewProjectDialog.tsx'), 'utf8');
  const details = readFileSync(join(root, 'src/projects/BlueprintDetails.tsx'), 'utf8');
  assert.match(dialog, /desktopInvoke<string \| null>\('pick_folder'\)/);
  assert.match(dialog, /folderNameFromPath/);
  assert.match(details, /PROJECT_PRESETS/);
  assert.match(details, /Language \(optional\)/);
});

test('project names must be one normal folder component', () => {
  for (const name of ['../escape', 'a/b', 'a\\b', '.', '..', '   ']) {
    assert.equal(isSafeProjectName(name), false, `"${name}" should be unsafe`);
  }
  assert.equal(isSafeProjectName('demo'), true);
  assert.equal(isSafeProjectName(' my-api '), true);
  const errors = validateBlueprintDraft({ path: './x', name: '../escape', language: 'Go' });
  assert.ok(errors.name);
  assert.equal(errors.path, undefined);
});

test('create payload trims values and omits empty optional fields', () => {
  const payload = buildCreatePayload({
    path: ' ./demo ',
    name: ' demo ',
    language: 'TypeScript',
    framework: '  ',
    database: '',
    notes: ' orders API ',
  });
  assert.deepEqual(payload, {
    path: './demo',
    name: 'demo',
    language: 'TypeScript',
    notes: 'orders API',
  });
  assert.equal('framework' in payload, false);
  assert.equal('database' in payload, false);
  assert.deepEqual(
    normalizeBlueprintDraft({ path: './demo', name: 'demo', language: 'Go' }),
    { path: './demo', name: 'demo', language: 'Go' }
  );
});

test('an empty scope list is a welcome state, not a legacy fallback', () => {
  assert.deepEqual(normalizeScopeList({ scopes: [], defaultScope: '' }), {
    scopes: [],
    defaultScope: 'default',
  });
  assert.deepEqual(normalizeScopeList([]), { scopes: [], defaultScope: 'default' });
  assert.equal(
    normalizeScopeList({ scopes: [], defaultScope: 'project-1' }).defaultScope,
    'project-1'
  );
  const single = normalizeScopeList({
    scopes: [{ id: 'project-1', label: 'demo', available: true, functionCount: 0 }],
    defaultScope: 'project-1',
  });
  assert.equal(single.scopes.length, 1);
  assert.equal(single.defaultScope, 'project-1');
  assert.throws(() => normalizeScopeList({ ok: true }), /scope list/);
});

const SAMPLE_USER = {
  id: 'sch_user',
  name: ' User ',
  description: ' A person ',
  fields: [
    { id: 'fld_id', name: ' id ', fieldType: 'uuid', required: true, constraints: { unique: true } },
    { name: '   ', fieldType: 'string' },
  ],
  relations: [
    { id: 'rel_owner', kind: 'belongsTo', targetSchemaId: 'sch_wallet', label: ' owner ' },
    { kind: '', targetSchemaId: '' },
  ],
};

test('schema normalization trims, keeps ids and drops malformed rows', () => {
  const schema = normalizeSchemaRecord(SAMPLE_USER);
  assert.ok(schema);
  assert.equal(schema.id, 'sch_user');
  assert.equal(schema.name, 'User');
  assert.equal(schema.description, 'A person');
  assert.equal(schema.fields.length, 1);
  assert.equal(schema.fields[0].id, 'fld_id');
  assert.deepEqual(schema.fields[0].constraints, { unique: true });
  assert.equal(schema.relations.length, 1);
  assert.equal(schema.relations[0].label, 'owner');
  assert.equal(normalizeSchemaRecord({ name: '  ' }), null);
});

test('schema payload preserves existing ids and omits new ones', () => {
  const schema = normalizeSchemaRecord(SAMPLE_USER);
  assert.ok(schema);
  const draft = draftFromSchema(schema);
  draft.fields.push({ id: '', name: 'email', fieldType: 'string', required: true, constraints: {} });
  draft.relations.push({ id: '', kind: 'hasMany', targetSchemaId: 'sch_user', label: '  ' });
  const payload = buildSchemaPayload(draft);
  assert.equal(payload.id, 'sch_user');
  assert.equal(payload.name, 'User');
  assert.equal(payload.fields[0].id, 'fld_id');
  assert.deepEqual(payload.fields[0].constraints, { unique: true });
  assert.equal('id' in payload.fields[1], false, 'a new field must omit its id');
  assert.equal('constraints' in payload.fields[1], false);
  assert.equal(payload.relations[0].id, 'rel_owner');
  assert.equal('id' in payload.relations[1], false, 'a new relation must omit its id');
  assert.equal('label' in payload.relations[1], false);

  const blank = emptySchemaDraft();
  const blankPayload = buildSchemaPayload(blank);
  assert.equal('id' in blankPayload, false, 'a new schema must omit its id');
});

test('draft edits do not mutate the source schema', () => {
  const schema = normalizeSchemaRecord(SAMPLE_USER);
  assert.ok(schema);
  const draft = draftFromSchema(schema);
  draft.fields[0].name = 'identifier';
  draft.fields[0].constraints.unique = false;
  assert.equal(schema.fields[0].name, 'id');
  assert.equal(schema.fields[0].constraints.unique, true);
});

test('constraint parsing keeps booleans, numbers, JSON and text', () => {
  assert.equal(parseConstraintValue('true'), true);
  assert.equal(parseConstraintValue('false'), false);
  assert.equal(parseConstraintValue('42'), 42);
  assert.equal(parseConstraintValue('-1.5'), -1.5);
  assert.deepEqual(parseConstraintValue('{"kind":"email"}'), { kind: 'email' });
  assert.equal(parseConstraintValue('pending'), 'pending');
  assert.equal(parseConstraintValue('  '), '');
});

test('constraint pills label presets and custom rules', () => {
  assert.equal(constraintPillLabel('unique', true), 'unique');
  assert.equal(constraintPillLabel('min', 3), 'min: 3');
  assert.equal(constraintPillLabel('default', 'free'), 'default: free');
  assert.equal(constraintPillLabel('pattern', '^a+$'), 'pattern: ^a+$');
  assert.equal(constraintPillLabel('validate', 'isEmail'), 'validate: isEmail');
  assert.equal(constraintPillLabel('enum', ['a', 'b']), 'enum: ["a","b"]');
  assert.equal(parsePresetValue('min', '3'), 3);
  assert.equal(parsePresetValue('max', '10'), 10);
  assert.equal(parsePresetValue('default', 'free'), 'free');
  assert.equal(parsePresetValue('pattern', '^a+$'), '^a+$');
  assert.throws(() => parsePresetValue('min', 'abc'), /number/);
  assert.throws(() => parsePresetValue('pattern', '  '), /empty/);

  const constraints = { unique: true, min: 1, validate: 'isEmail' };
  assert.deepEqual(withConstraint(constraints, 'validate', undefined), { unique: true, min: 1 });
  assert.deepEqual(withConstraint(constraints, 'max', 9), {
    unique: true,
    min: 1,
    validate: 'isEmail',
    max: 9,
  });
  assert.deepEqual(constraints, { unique: true, min: 1, validate: 'isEmail' });
});

test('409 referrers format as schema plus relation ids', () => {
  assert.deepEqual(
    formatSchemaReferrers({
      referrers: [
        { name: 'Wallet', relationIds: ['rel_owner'] },
        { name: 'Order', relationIds: [] },
        { name: '  ', relationIds: ['rel_x'] },
      ],
    }),
    ['Wallet (rel_owner)', 'Order']
  );
  assert.deepEqual(formatSchemaReferrers({ error: 'nope' }), []);
  assert.deepEqual(
    formatSchemaReferrers({
      referrers: [],
      draftReferrers: [
        { fnId: 'dfn_checkout', name: 'POST /checkout', edgeIds: ['fse_wallet'] },
        { fnId: 'dfn_x', name: '', edgeIds: [] },
      ],
    }),
    ['draft POST /checkout (fse_wallet)', 'draft dfn_x']
  );
});

test('schema layout is a deterministic wrapped grid with relation wires', () => {
  const user = normalizeSchemaRecord(SAMPLE_USER);
  const wallet = normalizeSchemaRecord({
    id: 'sch_wallet',
    name: 'Wallet',
    fields: [{ id: 'fld_balance', name: 'balance', fieldType: 'money', required: true }],
    relations: [],
  });
  assert.ok(user && wallet);
  const layout = layoutSchemaBlocks([user, wallet]);
  assert.equal(layout.positions.get('sch_user').x, 24);
  assert.equal(layout.positions.get('sch_user').y, 24);
  assert.ok(layout.positions.get('sch_wallet').x > layout.positions.get('sch_user').x);
  assert.equal(layout.wires.length, 1);
  assert.deepEqual(layout.wires[0], {
    relationId: 'rel_owner',
    from: 'sch_user',
    to: 'sch_wallet',
    kind: 'belongsTo',
    label: 'owner',
  });
  assert.ok(layout.width > 0 && layout.height > 0);
  const empty = layoutSchemaBlocks([]);
  assert.equal(empty.positions.size, 0);
  assert.equal(empty.wires.length, 0);

  const preview = schemaFieldPreview(user, 1);
  assert.deepEqual(preview, [{ name: 'id', fieldType: 'uuid', required: true }]);

  const saved = layoutSchemaBlocks([user, wallet], {
    sch_user: { x: 500, y: 400 },
  });
  assert.equal(saved.positions.get('sch_user').x, 500);
  assert.equal(saved.positions.get('sch_user').y, 400);
  assert.notEqual(saved.positions.get('sch_wallet').x, 500);
  assert.ok(saved.width >= 500 + 224);
});

test('connection checks block duplicates and warn on structural hints', () => {
  const user = normalizeSchemaRecord(SAMPLE_USER);
  const wallet = normalizeSchemaRecord({
    id: 'sch_wallet',
    name: 'Wallet',
    fields: [{ id: 'fld_balance', name: 'balance', fieldType: 'money', required: true }],
    relations: [{ id: 'rel_owner', kind: 'belongsTo', targetSchemaId: 'sch_user' }],
  });
  const product = normalizeSchemaRecord({
    id: 'sch_product',
    name: 'Product',
    fields: [
      { id: 'fld_sku', name: 'id', fieldType: 'uuid', required: true },
      { id: 'fld_code', name: 'sku', fieldType: 'string', required: true },
    ],
    relations: [],
  });
  const empty = normalizeSchemaRecord({ id: 'sch_empty', name: 'Empty', fields: [], relations: [] });
  const noId = normalizeSchemaRecord({
    id: 'sch_no_id',
    name: 'NoId',
    fields: [{ id: 'fld_code', name: 'sku', fieldType: 'string', required: true }],
    relations: [],
  });
  assert.ok(user && wallet && product && empty && noId);

  assert.equal(checkConnection(user, product, 'hasMany').verdict, 'valid');
  assert.equal(
    checkConnection(wallet, user, 'belongsTo', 'rel_owner').verdict,
    'warning',
    'the existing relation is ignored while editing it'
  );
  assert.equal(checkConnection(wallet, user, 'belongsTo').verdict, 'invalid');
  assert.equal(checkConnection(wallet, user, 'hasMany').verdict, 'warning');
  assert.equal(checkConnection(user, user, 'hasOne').verdict, 'warning');
  assert.match(checkConnection(user, user, 'hasOne').reason, /Self-relation/);
  assert.equal(checkConnection(user, empty, 'hasMany').verdict, 'warning');
  assert.match(checkConnection(user, empty, 'hasMany').reason, /no fields/);
  assert.equal(checkConnection(user, noId, '').verdict, 'warning');
  assert.match(checkConnection(user, noId, '').reason, /no id field/);

  const tree = normalizeSchemaRecord({
    id: 'sch_tree',
    name: 'Tree',
    fields: [{ id: 'fld_tree_id', name: 'id', fieldType: 'uuid', required: true }],
    relations: [{ id: 'rel_parent', kind: 'hasOne', targetSchemaId: 'sch_tree' }],
  });
  assert.ok(tree);
  assert.equal(checkConnection(tree, tree, 'hasOne').verdict, 'invalid');
  assert.equal(checkConnection(tree, tree, 'hasOne', 'rel_parent').verdict, 'warning');
});

test('schema lists compare by value and saved positions are sanitized', () => {
  const user = normalizeSchemaRecord(SAMPLE_USER);
  assert.ok(user);
  assert.equal(schemaListsEqual([user], [user]), true);
  assert.equal(schemaListsEqual([user], [{ ...user, name: 'Other' }]), false);
  assert.deepEqual(
    normalizeSchemaPositions({
      'project-1': {
        sch_user: { x: 12.4, y: -3.6 },
        bad: { x: 'nope', y: 2 },
      },
      '': { sch_user: { x: 1, y: 1 } },
      'project-2': 'not-a-map',
    }),
    { 'project-1': { sch_user: { x: 12, y: -4 } } }
  );
  assert.deepEqual(
    normalizeSchemaSizes({
      'project-1': {
        sch_user: { width: 300.4, height: 90.2 },
        bad: { width: -1, height: 40 },
      },
      '': { sch_user: { width: 200, height: 80 } },
      'project-2': 'not-a-map',
    }),
    { 'project-1': { sch_user: { width: 300, height: 90 } } }
  );
});

test('schema sizes clamp and decide the compact card', () => {
  assert.deepEqual(clampSchemaSize(10, 10), { width: 140, height: 56 });
  assert.deepEqual(clampSchemaSize(900, 900), { width: 520, height: 420 });
  assert.equal(isCompactSchemaSize(140, 56), true);
  assert.equal(isCompactSchemaSize(224, 112), false);

  const user = normalizeSchemaRecord(SAMPLE_USER);
  const wallet = normalizeSchemaRecord({
    id: 'sch_wallet',
    name: 'Wallet',
    fields: [{ id: 'fld_balance', name: 'balance', fieldType: 'money', required: true }],
    relations: [],
  });
  assert.ok(user && wallet);
  const layout = layoutSchemaBlocks(
    [user, wallet],
    { sch_user: { x: 24, y: 24 }, sch_wallet: { x: 500, y: 24 } },
    { sch_user: { width: 300, height: 90 } }
  );
  assert.equal(layout.positions.get('sch_user').width, 300);
  assert.equal(layout.positions.get('sch_user').height, 90);
  assert.equal(layout.positions.get('sch_wallet').width, 224);
  assert.ok(layout.width >= 500 + 224);
});

const SAMPLE_DRAFT = {
  id: 'dfn_checkout',
  kind: ' controller ',
  name: ' POST /checkout ',
  module: ' checkout ',
  description: ' Takes payment ',
  inputs: [
    { id: 'inp_amount', name: ' amount ', fieldType: ' money ', required: true, default: ' 0 ' },
    { id: '', name: '   ', fieldType: 'string' },
  ],
  steps: [
    { id: 'stp_charge', title: ' Charge card ', detail: ' via stripe ' },
    { id: '', title: '   ' },
  ],
  returns: ' Receipt ',
  errors: ['  card_declined ', ''],
  edges: [
    { id: 'fse_pay', fnId: 'dfn_checkout', targetSchemaId: ' sch_payment ', kind: ' mutates ', label: ' owner ' },
    { id: 'fse_bad', targetSchemaId: '', kind: 'reads' },
  ],
};

test('draft normalization trims fields, keeps ids and drops malformed children', () => {
  const draft = normalizeDraftRecord(SAMPLE_DRAFT);
  assert.ok(draft);
  assert.equal(draft.id, 'dfn_checkout');
  assert.equal(draft.kind, 'controller');
  assert.equal(draft.name, 'POST /checkout');
  assert.equal(draft.module, 'checkout');
  assert.equal(draft.description, 'Takes payment');
  assert.equal(draft.returns, 'Receipt');
  assert.deepEqual(draft.errors, ['card_declined']);
  assert.equal(draft.inputs.length, 1);
  assert.equal(draft.inputs[0].id, 'inp_amount');
  assert.equal(draft.inputs[0].fieldType, 'money');
  assert.equal(draft.inputs[0].default, '0');
  assert.equal(draft.steps.length, 1);
  assert.equal(draft.steps[0].detail, 'via stripe');
  assert.equal(draft.edges.length, 1);
  assert.deepEqual(draft.edges[0], {
    id: 'fse_pay',
    fnId: 'dfn_checkout',
    targetSchemaId: 'sch_payment',
    kind: 'mutates',
    label: 'owner',
  });
  assert.equal(normalizeDraftRecord({ name: '  ' }), null);
  assert.equal(normalizeDraftRecord(null), null);
});

test('draft payload preserves supplied ids, omits blank ones and stamps edges', () => {
  const draft = normalizeDraftRecord(SAMPLE_DRAFT);
  assert.ok(draft);
  draft.inputs.push({ id: '', name: ' coupon ', fieldType: ' string ', required: false, default: '  ' });
  draft.edges.push(newDraftEdge('dfn_checkout', ' sch_user ', ' reads ', '  '));
  const payload = buildDraftPayload(draft);
  assert.equal(payload.id, 'dfn_checkout');
  assert.equal(payload.kind, 'controller');
  assert.equal(payload.name, 'POST /checkout');
  assert.equal(payload.module, 'checkout');
  assert.equal(payload.inputs[0].id, 'inp_amount');
  assert.equal(payload.inputs[0].default, '0');
  assert.equal('id' in payload.inputs[1], false, 'a new input must omit its id');
  assert.equal('default' in payload.inputs[1], false);
  assert.equal(payload.steps[0].id, 'stp_charge');
  assert.equal('detail' in payload.steps[0], true);
  assert.equal(payload.edges[0].id, 'fse_pay');
  assert.equal(payload.edges[0].fnId, 'dfn_checkout');
  assert.equal(payload.edges[1].fnId, 'dfn_checkout', 'every edge is stamped with the owner');
  assert.equal(payload.edges[1].label, undefined);

  const blank = emptyDraft();
  assert.equal(blank.kind, 'controller');
  assert.equal(blank.name, '');
  const blankPayload = buildDraftPayload(blank);
  assert.equal('id' in blankPayload, false, 'a new draft must omit its id');
  assert.deepEqual(blankPayload.inputs, []);
  assert.deepEqual(blankPayload.steps, []);
  assert.deepEqual(blankPayload.errors, []);
  assert.deepEqual(blankPayload.edges, []);
});

test('new draft rows generate URL-safe ids and trim freeform labels', () => {
  assert.match(newDraftInput().id, /^inp_[A-Za-z0-9_-]+$/);
  assert.match(newDraftStep().id, /^stp_[A-Za-z0-9_-]+$/);
  const edge = newDraftEdge(' dfn_x ', ' sch_y ', ' reads ', ' owner ');
  assert.match(edge.id, /^fse_[A-Za-z0-9_-]+$/);
  assert.equal(edge.fnId, 'dfn_x');
  assert.equal(edge.targetSchemaId, 'sch_y');
  assert.equal(edge.kind, 'reads');
  assert.equal(edge.label, 'owner');
  const bare = newDraftEdge('dfn_x', 'sch_y', 'custom', '   ');
  assert.equal('label' in bare, false);
});

test('draft edge checks reject blanks, warn duplicates and ignore the edited edge', () => {
  const draft = normalizeDraftRecord(SAMPLE_DRAFT);
  assert.ok(draft);
  assert.equal(checkDraftEdge([draft], 'dfn_checkout', '', 'reads', '').verdict, 'invalid');
  assert.equal(checkDraftEdge([draft], 'dfn_checkout', 'sch_payment', '  ', '').verdict, 'invalid');
  const duplicate = checkDraftEdge([draft], 'dfn_checkout', 'sch_payment', 'mutates', 'owner');
  assert.equal(duplicate.verdict, 'warning');
  assert.match(duplicate.reason, /Duplicate/);
  assert.equal(
    checkDraftEdge([draft], 'dfn_checkout', 'sch_payment', 'mutates', 'owner', 'fse_pay').verdict,
    'valid',
    'the edge being edited is ignored'
  );
  assert.equal(checkDraftEdge([draft], 'dfn_checkout', 'sch_payment', 'mutates', 'other').verdict, 'valid');
  assert.equal(draftEdgeLabel({ kind: ' reads ', label: ' owner ' }), 'reads · owner');
  assert.equal(draftEdgeLabel({ kind: 'reads' }), 'reads');
});

test('draft sizes clamp and decide the compact card', () => {
  assert.deepEqual(clampDraftSize(10, 10), { width: 160, height: 72 });
  assert.deepEqual(clampDraftSize(900, 900), { width: 520, height: 460 });
  assert.deepEqual(clampDraftSize(240.4, 136.5), { width: 240, height: 137 });
  assert.equal(isCompactDraftSize(160, 72), true);
  assert.equal(isCompactDraftSize(240, 136), false);
  assert.equal(isCompactDraftSize(179, 460), true);
});

test('draft layout keeps saved positions and sizes and claims free cells', () => {
  const checkout = draftOf({ id: 'dfn_checkout', name: 'Checkout', module: 'checkout' });
  const audit = draftOf({ id: 'dfn_audit', name: 'Audit' });
  assert.ok(checkout && audit);
  const layout = layoutDraftBlocks(
    [checkout, audit],
    { dfn_checkout: { x: 500, y: 400 } },
    { dfn_checkout: { width: 300, height: 210 } }
  );
  assert.deepEqual(layout.positions.get('dfn_checkout'), {
    id: 'dfn_checkout',
    x: 500,
    y: 400,
    width: 300,
    height: 210,
  });
  const auto = layout.positions.get('dfn_audit');
  assert.ok(auto);
  assert.equal(auto.x, 36);
  assert.equal(auto.y, 36);
  assert.equal(auto.width, 240);
  assert.equal(auto.height, 136);
  assert.equal(layout.modules.length, 1);
  assert.equal(layout.modules[0].name, 'checkout');
  assert.deepEqual(layout.modules[0].rect, { x: 474, y: 374, width: 352, height: 262 });
  assert.ok(layout.width >= 500 + 300 + 36);
  assert.ok(layout.height >= 400 + 210 + 36);

  const empty = layoutDraftBlocks([]);
  assert.equal(empty.positions.size, 0);
  assert.equal(empty.modules.length, 0);
});

test('draft module groups preserve order and skip blank modules', () => {
  const drafts = [
    draftOf({ id: 'dfn_a', name: 'A', module: 'checkout' }),
    draftOf({ id: 'dfn_b', name: 'B' }),
    draftOf({ id: 'dfn_c', name: 'C', module: ' checkout ' }),
    draftOf({ id: 'dfn_d', name: 'D', module: 'auth' }),
  ].filter(Boolean);
  const groups = moduleGroups(drafts);
  assert.deepEqual(
    groups.map((group) => [group.name, group.drafts.map((draft) => draft.id)]),
    [
      ['checkout', ['dfn_a', 'dfn_c']],
      ['auth', ['dfn_d']],
    ]
  );
});

test('draft lists compare by value and draft positions and sizes are sanitized', () => {
  const draft = normalizeDraftRecord(SAMPLE_DRAFT);
  assert.ok(draft);
  assert.equal(draftsEqual([draft], [draft]), true);
  assert.equal(draftsEqual([draft], [{ ...draft, name: 'Other' }]), false);
  assert.deepEqual(
    normalizeDraftPositions({
      'project-1': {
        dfn_checkout: { x: 12.4, y: -3.6 },
        bad: { x: 'nope', y: 2 },
      },
      '': { dfn_checkout: { x: 1, y: 1 } },
      'project-2': 'not-a-map',
    }),
    { 'project-1': { dfn_checkout: { x: 12, y: -4 } } }
  );
  assert.deepEqual(
    normalizeDraftSizes({
      'project-1': {
        dfn_checkout: { width: 300.4, height: 90.2 },
        bad: { width: -1, height: 40 },
      },
      '': { dfn_checkout: { width: 200, height: 80 } },
      'project-2': 'not-a-map',
    }),
    { 'project-1': { dfn_checkout: { width: 300, height: 90 } } }
  );
});

test('generate plan normalization drops junk files and links and defaults the stack', () => {
  const plan = normalizeGeneratePlan({
    files: [
      { path: ' src/models.ts ', action: 'created', bytes: 12.6, diff: 'line', generated: true },
      { path: 'prisma/schema.prisma', action: 'updated', bytes: -1 },
      { path: '', action: 'created' },
      { path: 'src/bad.ts', action: 'deleted' },
      { action: 'blocked' },
      'junk',
    ],
    links: [
      { fnId: ' dfn_a ', file: ' src/a.ts ', symbol: ' a ' },
      { fnId: '', file: 'src/b.ts', symbol: 'b' },
      { fnId: 'dfn_c', file: 'src/c.ts' },
    ],
    language: '',
    framework: '  NestJS ',
    database: '   ',
    applied: 'yes',
  });

  assert.deepEqual(
    plan.files.map((file) => [file.path, file.action, file.bytes, file.generated]),
    [
      ['src/models.ts', 'created', 13, true],
      ['prisma/schema.prisma', 'updated', 0, false],
    ]
  );
  assert.equal(plan.files[1].diff, '');
  assert.deepEqual(plan.links, [
    { fnId: 'dfn_a', file: 'src/a.ts', symbol: 'a' },
  ]);
  assert.equal(plan.language, 'typescript');
  assert.equal(plan.framework, 'NestJS');
  assert.equal('database' in plan, false);
  assert.equal(plan.applied, false);
  assert.deepEqual(normalizeGeneratePlan(null).files, []);
  assert.equal(normalizeGeneratePlan({ language: 'Python' }).language, 'Python');
});

test('generate plan counts are recomputed from normalized files, never trusted', () => {
  const plan = normalizeGeneratePlan({
    files: [
      { path: 'a.ts', action: 'created' },
      { path: 'b.ts', action: 'created' },
      { path: 'c.ts', action: 'updated' },
      { path: 'd.ts', action: 'unchanged' },
      { path: 'e.ts', action: 'blocked' },
      { path: 'f.ts', action: 'blocked' },
    ],
    created: 99,
    updated: 99,
    unchanged: 99,
    blocked: 99,
  });
  assert.equal(plan.created, 2);
  assert.equal(plan.updated, 1);
  assert.equal(plan.unchanged, 1);
  assert.equal(plan.blocked, 2);
});

test('plan summary carries every count plus the link total', () => {
  const plan = normalizeGeneratePlan({
    files: [
      { path: 'a.ts', action: 'created' },
      { path: 'b.ts', action: 'updated' },
    ],
    links: [{ fnId: 'dfn_a', file: 'a.ts', symbol: 'a' }],
  });
  assert.deepEqual(codegenSummary(plan), {
    created: 1,
    updated: 1,
    unchanged: 0,
    blocked: 0,
    links: 1,
  });
  assert.deepEqual(codegenSummary(normalizeGeneratePlan({})), {
    created: 0,
    updated: 0,
    unchanged: 0,
    blocked: 0,
    links: 0,
  });
});

test('generated fn ids come only from applied links and are empty before an apply', () => {
  const dry = normalizeGeneratePlan({
    files: [{ path: 'src/a.ts', action: 'created' }],
  });
  assert.deepEqual([...codegenFnIds(dry)], []);

  const applied = normalizeGeneratePlan({
    applied: true,
    files: [{ path: 'src/a.ts', action: 'created' }],
    links: [
      { fnId: 'dfn_a', file: 'src/a.ts', symbol: 'a' },
      { fnId: 'dfn_a', file: 'src/a.ts', symbol: 'a' },
      { fnId: 'dfn_b', file: 'src/b.ts', symbol: 'b' },
    ],
  });
  assert.deepEqual([...codegenFnIds(applied)].sort(), ['dfn_a', 'dfn_b']);
  assert.equal(applied.applied, true);
});

test('blocked detection warns only when a plan has protected targets', () => {
  const clean = normalizeGeneratePlan({
    files: [
      { path: 'a.ts', action: 'created' },
      { path: 'b.ts', action: 'unchanged' },
    ],
  });
  assert.equal(codegenBlocked(clean), false);
  const blocked = normalizeGeneratePlan({
    files: [
      { path: 'a.ts', action: 'created' },
      { path: 'b.ts', action: 'blocked' },
    ],
  });
  assert.equal(codegenBlocked(blocked), true);
  assert.equal(codegenBlocked(normalizeGeneratePlan({})), false);
});

const CHECK_SCHEMAS = [
  {
    id: 'sch_wallet',
    name: 'Wallet',
    fields: [
      { id: 'fld_balance', name: 'balance', fieldType: 'float', required: true, constraints: {} },
    ],
    relations: [],
  },
];

const CHECK_DRAFTS = [
  {
    id: 'dfn_checkout',
    kind: 'controller',
    name: 'Checkout',
    inputs: [],
    steps: [{ id: 'stp_charge', title: 'Charge' }],
    errors: [],
    edges: [],
  },
];

/** Minimal finding; tests override only the fields under test. */
function findingOf(overrides) {
  return {
    id: 'fnd_rule_target',
    severity: 'warning',
    rule: 'rule',
    targetId: 'sch_wallet',
    targetKind: 'schema',
    message: 'message',
    ...overrides,
  };
}

test('blueprint check normalization drops malformed findings and zeroes counts', () => {
  const result = normalizeBlueprintCheck({
    findings: [
      findingOf({ id: 'fnd_a' }),
      findingOf({ id: 'fnd_b', severity: 'fatal' }),
      findingOf({ id: 'fnd_c', message: '   ' }),
      { severity: 'error' },
      findingOf({
        id: 'fnd_patch',
        patch: { resource: 'schema', id: 'sch_wallet', body: { id: 'sch_wallet' } },
      }),
      findingOf({ id: 'fnd_bad_patch', patch: { resource: 'table', id: 'x', body: {} } }),
    ],
    checked: { schemas: 1.9, drafts: 'nope' },
  });

  assert.deepEqual(
    result.findings.map((finding) => finding.id),
    ['fnd_a', 'fnd_patch', 'fnd_bad_patch']
  );
  assert.equal(result.findings[1].patch.resource, 'schema');
  assert.equal('patch' in result.findings[2], false);
  assert.deepEqual(result.checked, { schemas: 1, drafts: 0, edges: 0, rules: 0 });

  const empty = { findings: [], checked: { schemas: 0, drafts: 0, edges: 0, rules: 0 } };
  assert.deepEqual(normalizeBlueprintCheck(null), empty);
  assert.deepEqual(normalizeBlueprintCheck({ findings: {} }), empty);
});

test('severity rank orders errors before warnings before info, then target and rule', () => {
  assert.equal(severityRank('error'), 0);
  assert.equal(severityRank('warning'), 1);
  assert.equal(severityRank('info'), 2);

  const sorted = sortFindings([
    findingOf({ id: 'info', severity: 'info', targetId: 'b', rule: 'r1' }),
    findingOf({ id: 'warn', severity: 'warning', targetId: 'z', rule: 'r1' }),
    findingOf({ id: 'err-b2', severity: 'error', targetId: 'b', rule: 'r2' }),
    findingOf({ id: 'err-a9', severity: 'error', targetId: 'a', rule: 'r9' }),
    findingOf({ id: 'err-a1', severity: 'error', targetId: 'a', rule: 'r1' }),
  ]);
  assert.deepEqual(
    sorted.map((finding) => finding.id),
    ['err-a1', 'err-a9', 'err-b2', 'warn', 'info']
  );
});

test('field and step findings resolve to their owning schema or draft card', () => {
  const cardOf = (overrides) =>
    findingCardId(findingOf(overrides), CHECK_SCHEMAS, CHECK_DRAFTS);

  assert.equal(cardOf({ targetKind: 'field', targetId: 'fld_balance' }), 'sch_wallet');
  assert.equal(cardOf({ targetKind: 'step', targetId: 'stp_charge' }), 'dfn_checkout');
  assert.equal(cardOf({ targetKind: 'schema', targetId: 'sch_wallet' }), 'sch_wallet');
  assert.equal(cardOf({ targetKind: 'draft', targetId: 'dfn_checkout' }), 'dfn_checkout');
  assert.equal(cardOf({ targetKind: 'blueprint', targetId: 'blueprint' }), null);
  assert.equal(cardOf({ targetKind: 'field', targetId: 'fld_missing' }), null);
});

test('merged severities keep the worst finding per card and ignore blueprint-wide rows', () => {
  const merged = mergeSeverities(
    [
      findingOf({ id: 'a', severity: 'info', targetKind: 'schema', targetId: 'sch_wallet' }),
      findingOf({ id: 'b', severity: 'error', targetKind: 'field', targetId: 'fld_balance' }),
      findingOf({ id: 'c', severity: 'warning', targetKind: 'draft', targetId: 'dfn_checkout' }),
      findingOf({ id: 'd', severity: 'info', targetKind: 'step', targetId: 'stp_charge' }),
      findingOf({ id: 'e', severity: 'error', targetKind: 'blueprint', targetId: 'blueprint' }),
    ],
    CHECK_SCHEMAS,
    CHECK_DRAFTS
  );
  assert.deepEqual(merged, { sch_wallet: 'error', dfn_checkout: 'warning' });
});

test('an empty blueprint check is clean, not missing', () => {
  const result = normalizeBlueprintCheck({
    findings: [],
    checked: { schemas: 0, drafts: 0, edges: 0, rules: 9 },
  });
  assert.deepEqual(result.findings, []);
  assert.equal(result.checked.rules, 9);
  assert.deepEqual(mergeSeverities(result.findings, CHECK_SCHEMAS, CHECK_DRAFTS), {});
  assert.deepEqual(sortFindings(result.findings), []);
});

test('applyBlueprintPatch refuses an unknown resource before any write', async () => {
  await assert.rejects(
    () => applyBlueprintPatch({ id: 'scope' }, { resource: 'table', id: 'x', body: {} }),
    /Unsupported blueprint patch resource/
  );
});

test('a compatibility scope never requests schemas', async () => {
  const schemas = await fetchSchemas({
    id: 'legacy',
    label: 'legacy',
    note: '',
    rootDir: '.',
    functionCount: 0,
    fileCount: 0,
    languages: [],
    available: true,
    invokeMode: null,
    defaultFunctionId: null,
    compatibility: true,
  });
  assert.deepEqual(schemas, []);
});

const {
  draftSchemaTargets,
  parseSelectionKey,
  resolveSelection,
  schemaNeighbourhood,
  selectionKey,
  selectionLabel,
} = await bundle('src/state/selection.ts', 'selection');

/** Two schemas that point at one target, plus a draft pair with overlapping edges. */
const SELECTION_SCHEMAS = [
  {
    id: 'sch_account',
    name: 'Account',
    description: 'A customer',
    fields: [
      { id: 'fld_id', name: 'id', fieldType: 'uuid', required: true, constraints: {} },
    ],
    relations: [{ id: 'rel_owner', kind: 'hasMany', targetSchemaId: 'sch_order' }],
  },
  { id: 'sch_order', name: 'Order', fields: [], relations: [] },
  {
    id: 'sch_line',
    name: 'Line',
    fields: [],
    relations: [{ id: 'rel_order', kind: 'belongsTo', targetSchemaId: 'sch_order' }],
  },
  { id: 'sch_lonely', name: 'Lonely', fields: [], relations: [] },
];

const SELECTION_DRAFTS = [
  {
    id: 'dfn_checkout',
    kind: 'controller',
    name: 'Checkout',
    inputs: [],
    steps: [],
    errors: [],
    edges: [
      { id: 'e1', fnId: 'dfn_checkout', targetSchemaId: 'sch_order', kind: 'mutates' },
      { id: 'e2', fnId: 'dfn_checkout', targetSchemaId: 'sch_order', kind: 'reads' },
      { id: 'e3', fnId: 'dfn_checkout', targetSchemaId: 'sch_order', kind: 'mutates' },
    ],
  },
  {
    id: 'dfn_report',
    kind: 'query',
    name: 'Report',
    inputs: [],
    steps: [],
    errors: [],
    edges: [
      { id: 'e4', fnId: 'dfn_report', targetSchemaId: 'sch_order', kind: 'reads' },
      { id: 'e5', fnId: 'dfn_report', targetSchemaId: 'sch_line', kind: 'reads' },
    ],
  },
];

test('selection keys round-trip every kind and survive empty values', () => {
  for (const kind of ['fn', 'schema', 'draft']) {
    const selection = { kind, id: `${kind}_1` };
    assert.equal(selectionKey(selection), `${kind}:${kind}_1`);
    assert.deepEqual(parseSelectionKey(selectionKey(selection)), selection);
  }
  assert.equal(selectionKey(null), '');
  assert.equal(selectionKey({ kind: 'fn', id: '' }), '');
  assert.deepEqual(parseSelectionKey('schema:a:b'), { kind: 'schema', id: 'a:b' });
});

test('selection labels prefer a real record and fall back to the id', () => {
  const fn = fnRecord({ id: 'fn_a', name: 'alpha' });
  const context = {
    fn,
    schemas: SELECTION_SCHEMAS,
    drafts: SELECTION_DRAFTS,
  };
  assert.equal(selectionLabel(null, context), 'Scope overview');
  assert.equal(selectionLabel({ kind: 'fn', id: 'fn_a' }, context), 'alpha()');
  assert.equal(selectionLabel({ kind: 'schema', id: 'sch_order' }, context), 'Order');
  assert.equal(selectionLabel({ kind: 'draft', id: 'dfn_report' }, context), 'Report');
  assert.equal(selectionLabel({ kind: 'schema', id: 'sch_missing' }, context), 'sch_missing');
});

test('resolveSelection returns the four real states without throwing', () => {
  const fn = fnRecord({ id: 'fn_a', name: 'alpha' });
  const context = { fn, schemas: SELECTION_SCHEMAS, drafts: SELECTION_DRAFTS };
  assert.equal(resolveSelection(context, null).kind, 'scope');
  assert.equal(resolveSelection(context, { kind: 'fn', id: 'fn_a' }).fn, fn);
  assert.equal(
    resolveSelection(context, { kind: 'schema', id: 'sch_order' }).schema.name,
    'Order'
  );
  assert.equal(
    resolveSelection(context, { kind: 'draft', id: 'dfn_checkout' }).draft.name,
    'Checkout'
  );
  assert.equal(resolveSelection(context, { kind: 'schema', id: 'sch_missing' }).kind, 'scope');
});

test('parseSelectionKey rejects junk before any view sees it', () => {
  assert.equal(parseSelectionKey(''), null);
  assert.equal(parseSelectionKey('nonsense'), null);
  assert.equal(parseSelectionKey('widget:abc'), null);
  assert.equal(parseSelectionKey('fn:'), null);
  assert.equal(parseSelectionKey(':abc'), null);
  assert.deepEqual(parseSelectionKey('fn:fn_a'), { kind: 'fn', id: 'fn_a' });
});

test('schema neighbourhood bounds inbound and outbound to real targets', () => {
  const order = SELECTION_SCHEMAS.find((schema) => schema.id === 'sch_order');
  assert.ok(order);
  const neighbourhood = schemaNeighbourhood(order, SELECTION_SCHEMAS, SELECTION_DRAFTS);

  assert.deepEqual(
    neighbourhood.inbound.map((schema) => schema.id),
    ['sch_account', 'sch_line']
  );
  assert.deepEqual(neighbourhood.outbound.map((schema) => schema.id), []);
  assert.deepEqual(
    neighbourhood.drafts.map((entry) => entry.draft.id),
    ['dfn_checkout', 'dfn_report']
  );

  const account = SELECTION_SCHEMAS.find((schema) => schema.id === 'sch_account');
  assert.ok(account);
  const outbound = schemaNeighbourhood(account, SELECTION_SCHEMAS, SELECTION_DRAFTS);
  assert.deepEqual(outbound.inbound, []);
  assert.deepEqual(outbound.outbound.map((schema) => schema.id), ['sch_order']);
  assert.deepEqual(outbound.drafts, []);
});

test('schema neighbourhood keeps deduped draft edge kinds in edge order', () => {
  const order = SELECTION_SCHEMAS.find((schema) => schema.id === 'sch_order');
  assert.ok(order);
  const neighbourhood = schemaNeighbourhood(order, SELECTION_SCHEMAS, SELECTION_DRAFTS);
  const checkout = neighbourhood.drafts.find((entry) => entry.draft.id === 'dfn_checkout');
  const report = neighbourhood.drafts.find((entry) => entry.draft.id === 'dfn_report');
  assert.deepEqual(checkout?.kinds, ['mutates', 'reads']);
  assert.deepEqual(report?.kinds, ['reads']);
});

test('draft schema targets dedupe repeated edges and skip unknown ids', () => {
  const checkout = SELECTION_DRAFTS.find((draft) => draft.id === 'dfn_checkout');
  assert.ok(checkout);
  assert.deepEqual(
    draftSchemaTargets(checkout, SELECTION_SCHEMAS).map((schema) => schema.id),
    ['sch_order']
  );

  const withUnknown = {
    ...checkout,
    edges: [
      ...checkout.edges,
      { id: 'e6', fnId: checkout.id, targetSchemaId: 'sch_missing', kind: 'reads' },
      { id: 'e7', fnId: checkout.id, targetSchemaId: 'sch_account', kind: 'reads' },
    ],
  };
  assert.deepEqual(
    draftSchemaTargets(withUnknown, SELECTION_SCHEMAS).map((schema) => schema.id),
    ['sch_order', 'sch_account']
  );
});

test('schema links normalize trim malformed rows and unknown verbs', () => {
  const links = normalizeSchemaLinks([
    { fnId: ' fn_a ', schemaId: ' sch_user ', kind: ' READ ' },
    { fnId: '', schemaId: 'sch_user', kind: 'reads' },
    { fnId: 'fn_b', schemaId: '   ', kind: 'writes' },
    { fnId: 'fn_c', schemaId: 'sch_user', kind: '  ' },
    null,
    'nope',
    42,
    ['x'],
  ]);
  assert.deepEqual(links, [{ fnId: 'fn_a', schemaId: 'sch_user', kind: 'read' }]);
});

test('schema links dedupe every pair to its strongest verb', () => {
  const links = normalizeSchemaLinks([
    { fnId: 'fn_a', schemaId: 'sch_user', kind: 'reads' },
    { fnId: 'fn_a', schemaId: 'sch_user', kind: 'writes' },
    { fnId: 'fn_a', schemaId: 'sch_user', kind: 'deletes' },
    { fnId: 'fn_a', schemaId: 'sch_order', kind: 'reads' },
    { fnId: 'fn_b', schemaId: 'sch_user', kind: 'creates' },
  ]);
  assert.deepEqual(
    links.map((link) => `${link.fnId}:${link.schemaId}:${link.kind}`),
    ['fn_a:sch_user:deletes', 'fn_a:sch_order:reads', 'fn_b:sch_user:creates']
  );
});

test('linksForSchema and linksForFn keep only real matches', () => {
  const links = normalizeSchemaLinks([
    { fnId: 'fn_a', schemaId: 'sch_user', kind: 'reads' },
    { fnId: 'fn_a', schemaId: 'sch_order', kind: 'writes' },
    { fnId: 'fn_b', schemaId: 'sch_user', kind: 'creates' },
  ]);
  assert.deepEqual(
    linksForSchema(links, 'sch_user').map((link) => link.fnId),
    ['fn_a', 'fn_b']
  );
  assert.deepEqual(
    linksForFn(links, 'fn_a').map((link) => link.schemaId),
    ['sch_user', 'sch_order']
  );
  assert.deepEqual(linksForSchema(links, '   '), []);
  assert.deepEqual(linksForFn(undefined, 'fn_a'), []);
});

test('summarizeKinds orders deletes before creates before writes before reads', () => {
  const links = normalizeSchemaLinks([
    { fnId: 'fn_a', schemaId: 'sch_user', kind: 'reads' },
    { fnId: 'fn_b', schemaId: 'sch_user', kind: 'writes' },
    { fnId: 'fn_c', schemaId: 'sch_user', kind: 'creates' },
    { fnId: 'fn_d', schemaId: 'sch_user', kind: 'deletes' },
    { fnId: 'fn_e', schemaId: 'sch_user', kind: 'writes' },
  ]);
  assert.equal(summarizeKinds(links), 'DELETES \u00b7 CREATES \u00b7 WRITES \u00b7 READS');
  assert.equal(
    summarizeKinds(normalizeSchemaLinks([{ fnId: 'fn_a', schemaId: 's', kind: 'reads' }])),
    'READS'
  );
  assert.equal(schemaLinkKindLabel('writes'), 'WRITES');
  assert.equal(schemaLinkKindLabel('freeform'), 'FREEFORM');
  assert.ok(schemaLinkKindRank('deletes') < schemaLinkKindRank('creates'));
  assert.ok(schemaLinkKindRank('reads') < schemaLinkKindRank('freeform'));
});

test('empty and invalid link payloads read as no links', () => {
  assert.deepEqual(normalizeSchemaLinks(undefined), []);
  assert.deepEqual(normalizeSchemaLinks(null), []);
  assert.deepEqual(normalizeSchemaLinks({ links: [] }), []);
  assert.equal(summarizeKinds([]), '');
  assert.equal(summarizeKinds(undefined), '');
});

const linkScope = (overrides = {}) => ({
  id: 'project-1',
  label: 'Demo',
  note: '',
  rootDir: '.',
  functionCount: 0,
  fileCount: 0,
  languages: [],
  available: true,
  invokeMode: null,
  defaultFunctionId: null,
  compatibility: false,
  ...overrides,
});

test('fetchSchemaLinks reads the scoped route and normalizes the payload', async () => {
  const original = globalThis.fetch;
  const requested = [];
  globalThis.fetch = async (url) => {
    requested.push(String(url));
    return {
      ok: true,
      status: 200,
      text: async () =>
        JSON.stringify({
          links: [
            { fnId: ' fn_a ', schemaId: ' sch_user ', kind: 'writes' },
            { fnId: 'fn_a', schemaId: 'sch_user', kind: 'reads' },
          ],
        }),
    };
  };
  try {
    const links = await fetchSchemaLinks(linkScope());
    assert.deepEqual(links, [{ fnId: 'fn_a', schemaId: 'sch_user', kind: 'writes' }]);
    assert.deepEqual(requested, ['/api/scopes/project-1/schema-links']);
  } finally {
    globalThis.fetch = original;
  }
});

test('file API reads inventory and content and preserves 409 conflict payloads', async () => {
  const original = globalThis.fetch;
  const calls = [];
  const reply = (payload, status = 200) => ({
    ok: status >= 200 && status < 300,
    status,
    text: async () => JSON.stringify(payload),
    json: async () => payload,
  });
  globalThis.fetch = async (url, init) => {
    const target = String(url);
    calls.push([target, init?.method ?? 'GET', init?.body ? JSON.parse(String(init.body)) : null]);
    if (target.endsWith('/files')) {
      return reply({
        ok: true,
        truncated: false,
        files: [
          { path: ' src/a.ts ', size: 12, mtimeMs: 99, language: 'TypeScript' },
          { path: 'README.md', size: 3, mtimeMs: 5, language: 'Markdown' },
        ],
      });
    }
    if (target.includes('/file/content?')) {
      return reply({
        ok: true,
        path: 'src/a.ts',
        content: 'export const a = 1;\n',
        size: 21,
        mtimeMs: 100,
        hash: 'fnv1a:base',
        readOnly: false,
      });
    }
    if (target.endsWith('/file') && init?.method === 'PUT') {
      return reply({ ok: true, error: 'file changed on disk', currentHash: 'fnv1a:new', currentMtimeMs: 123 }, 409);
    }
    throw new Error(`unexpected ${target}`);
  };
  try {
    const listed = await fetchScopeFiles('project-1');
    assert.equal(listed.truncated, false);
    assert.deepEqual(listed.files[0], {
      path: 'src/a.ts',
      size: 12,
      mtimeMs: 99,
      language: 'TypeScript',
    });
    const content = await fetchFileContent('project-1', 'src/a.ts');
    assert.equal(content.content, 'export const a = 1;\n');
    assert.equal(content.hash, 'fnv1a:base');
    assert.equal(content.readOnly, false);
    await assert.rejects(
      () => saveFileContent('project-1', 'src/a.ts', 'changed', 'fnv1a:base'),
      (error) => {
        assert.equal(error instanceof ApiError, true);
        assert.equal(error.status, 409);
        assert.equal(error.body.currentHash, 'fnv1a:new');
        return true;
      }
    );
    assert.equal(calls[0][0], '/api/scopes/project-1/files');
    assert.equal(
      calls[1][0],
      '/api/scopes/project-1/file/content?path=src%2Fa.ts'
    );
    assert.deepEqual(calls[2][2], {
      path: 'src/a.ts',
      content: 'changed',
      baseHash: 'fnv1a:base',
    });
  } finally {
    globalThis.fetch = original;
  }
});

test('fetchSchemaLinks stays empty for compatibility scopes and missing routes', async () => {
  const original = globalThis.fetch;
  let called = false;
  globalThis.fetch = async () => {
    called = true;
    throw new Error('compatibility scopes must not fetch links');
  };
  try {
    assert.deepEqual(await fetchSchemaLinks(linkScope({ compatibility: true })), []);
    assert.equal(called, false);
  } finally {
    globalThis.fetch = original;
  }

  globalThis.fetch = async () => ({ ok: false, status: 404, text: async () => '{}' });
  try {
    assert.deepEqual(await fetchSchemaLinks(linkScope()), []);
  } finally {
    globalThis.fetch = original;
  }
});

test('the server tool manifest is the one schema for frontend and backend tools', async () => {
  const manifest = [
    {
      name: 'ui.switchView',
      description: 'Switch the canvas view.',
      schema: {
        type: 'object',
        properties: { view: { type: 'string', enum: ['story', 'map', 'split', 'raw', 'node'] } },
        required: ['view'],
      },
      origin: 'frontend',
      permission: 'allow',
    },
    {
      name: 'workspace.applyFix',
      description: 'Apply a deterministic blueprint fix.',
      schema: {
        type: 'object',
        properties: { patch: { type: 'object' } },
        required: ['patch'],
      },
      origin: 'frontend',
      permission: 'allow',
    },
  ];
  const originalFetch = globalThis.fetch;
  const requested = [];
  globalThis.fetch = async (url) => {
    requested.push(String(url));
    return new Response(JSON.stringify({ tools: manifest }), {
      status: 200,
      headers: { 'content-type': 'application/json' },
    });
  };
  try {
    const fetched = await fetchToolManifest();
    assert.deepEqual(requested, ['/api/tools']);
    assert.equal(fetched[0].origin, 'frontend');
    assert.equal(fetched[0].schema.properties.view.enum.includes('node'), true);
    assert.equal(fetched[1].schema.required.includes('patch'), true);
  } finally {
    globalThis.fetch = originalFetch;
  }
});

test('historical action chips normalize as read-only records without a local catalog', () => {
  const normalized = normalizeHistoricalAction({
    verb: ' ui ',
    action: ' switchView ',
    args: { view: 'map' },
    reason: ' show the map ',
  });
  assert.deepEqual(normalized, {
    verb: 'ui',
    action: 'switchView',
    args: { view: 'map' },
    reason: 'show the map',
  });
  assert.equal(normalizeHistoricalAction({ verb: 'ui' }), null);
  assert.equal(normalizeHistoricalAction('not an object'), null);

  const chips = hydrateActionChips([
    { verb: 'ui', action: 'switchView', args: { view: 'map' }, reason: 'show the map' },
    { verb: 'ui', action: 'launchMissiles', args: {} },
    { verb: 'blueprint' },
    { verb: 'terminal', action: 'run', args: { command: 'cargo test' } },
  ]);
  assert.equal(chips.length, 3);
  assert.equal(chips[0].id, 'action-0');
  assert.equal(chips[0].status, 'done');
  assert.equal(chips[0].message, 'ui.switchView');
  assert.equal(chips[0].envelope.reason, 'show the map');
  assert.equal(chips[1].message, 'ui.launchMissiles');
  assert.equal(chips[2].message, 'terminal.run');
});

test('terminal chip data keeps digest and tail separately, digest first', () => {
  const payload = {
    status: 'done',
    sessionId: 'term-7',
    exitCode: 0,
    digest: 'printf hi | exit 0 | 12 ms\nhi',
    tail: 'hi',
  };
  const rendered = terminalChipData(payload);
  assert.equal(rendered.status, 'done');
  assert.equal(rendered.sessionId, 'term-7');
  assert.equal(rendered.digest, payload.digest);
  assert.equal(rendered.tail, payload.tail);

  const running = terminalChipData({
    status: 'awaiting_input',
    sessionId: 'term-8',
    tail: 'password:',
  });
  assert.equal(running.status, 'awaiting_input');
  assert.equal(running.digest, null);
  assert.equal(running.tail, 'password:');
  assert.equal(terminalChipData('raw'), null);
  assert.equal(terminalChipData({ status: 'idle' }), null);
});

test('UiBridgeClient dispatches Tauri command events and emits native acks', async () => {
  const calls = [];
  let callback = null;
  const internals = {
    invoke: async (command, args) => {
      calls.push([command, args]);
      if (command === 'plugin:event|listen') return 42;
      return null;
    },
    transformCallback: (fn) => {
      callback = fn;
      return 7;
    },
  };
  const httpAcks = [];
  const client = new UiBridgeClient({
    desktop: true,
    internals,
    acknowledgeHttp: async (...args) => httpAcks.push(args),
  });
  assert.equal(client.usesDesktopIpc(), true);
  const seen = [];
  const unsubscribe = client.subscribe((command) => seen.push(command));
  await Promise.resolve();
  await Promise.resolve();
  const listen = calls.find(([command]) => command === 'plugin:event|listen');
  assert.equal(listen[1].event, UI_COMMAND_EVENT);
  assert.deepEqual(listen[1].target, { kind: 'Any' });
  assert.equal(listen[1].handler, 7);

  callback({
    payload: { commandId: 'c1', action: 'ui.switchView', params: { view: 'blueprint' } },
  });
  callback({ payload: { commandId: '', action: 'ui.switchView', params: {} } });
  assert.deepEqual(seen, [
    { commandId: 'c1', action: 'ui.switchView', params: { view: 'blueprint' } },
  ]);
  assert.deepEqual(normalizeUiCommand({ commandId: 'c2', action: 'x', params: [] }), {
    commandId: 'c2',
    action: 'x',
    params: {},
  });

  await client.acknowledge(null, 'c1', {
    ok: true,
    snapshot: { view: 'node' },
    image: { mime: 'image/jpeg', data: '/9j/AAAA' },
  });
  const emit = calls.find(([command]) => command === 'plugin:event|emit');
  assert.equal(emit[1].event, UI_ACK_EVENT);
  assert.deepEqual(emit[1].payload, {
    commandId: 'c1',
    ok: true,
    snapshot: { view: 'node' },
    image: { mime: 'image/jpeg', data: '/9j/AAAA' },
  });
  assert.deepEqual(httpAcks, []);
  unsubscribe();
  await Promise.resolve();
  assert.ok(calls.some(([command]) => command === 'plugin:event|unlisten'));
});

test('UiBridgeClient keeps the browser HTTP acknowledgement path', async () => {
  const httpAcks = [];
  const client = new UiBridgeClient({
    desktop: false,
    internals: null,
    acknowledgeHttp: async (scope, commandId, payload) =>
      httpAcks.push({ scope: scope.id, commandId, payload }),
  });
  assert.equal(client.usesDesktopIpc(), false);
  assert.equal(typeof client.subscribe(() => assert.fail('browser uses SSE')), 'function');
  await client.acknowledge({ id: 'project-1' }, 'c2', {
    ok: false,
    snapshot: {},
    error: 'nope',
  });
  assert.deepEqual(httpAcks, [
    {
      scope: 'project-1',
      commandId: 'c2',
      payload: { ok: false, snapshot: {}, error: 'nope' },
    },
  ]);
});

test('UiBridgeClient honors bridge=sse for daemon-attached desktop windows', () => {
  const previousWindow = globalThis.window;
  globalThis.window = {
    location: { search: '?token=abc&bridge=sse' },
    __TAURI_INTERNALS__: {},
  };
  try {
    const client = new UiBridgeClient({ internals: null, acknowledgeHttp: async () => {} });
    assert.equal(client.usesDesktopIpc(), false);
  } finally {
    if (previousWindow === undefined) delete globalThis.window;
    else globalThis.window = previousWindow;
  }
});

test('global skills normalize provenance, conflicts and promotion proposals', () => {
  const effective = normalizeEffectiveSkills({
    skills: [
      { id: 'g1', name: 'Review', source: 'global', shadows: [], sourceProjectRoot: '/repo' },
      { id: 'p1', name: 'Review', source: 'project', shadows: ['global'] },
    ],
    conflicts: [
      {
        slug: 'review',
        winnerSource: 'project',
        winnerId: 'p1',
        shadowedSource: 'global',
        shadowedId: 'g1',
      },
    ],
  });
  assert.equal(effective.skills.length, 2);
  assert.deepEqual(effective.skills[1].shadows, ['global']);
  assert.equal(effective.conflicts[0].shadowedId, 'g1');
  assert.equal(skillSourceLabel('global'), 'Global');
  const promotions = normalizeSkillPromotions({
    promotions: [{ id: 'promo_1', name: 'Review', status: 'proposed' }],
  });
  assert.equal(promotions[0].id, 'promo_1');
  assert.equal(promotions[0].status, 'proposed');
});

test('Show Terminal selects the PTY session without focusing the xterm', () => {
  assert.deepEqual(terminalShowState(' term-7 '), {
    terminalOpen: true,
    terminalTab: 'pty',
    terminalSessionId: 'term-7',
  });
  // A programmatic selection has no focus request, even when the tab is active.
  assert.equal(shouldFocusActivation(true, null, null), false);
  assert.equal(shouldFocusActivation(true, undefined, null), false);
  // A direct tab click requests focus once; the consumed request never repeats.
  assert.equal(shouldFocusActivation(true, 3, null), true);
  assert.equal(shouldFocusActivation(true, 3, 3), false);
  assert.equal(shouldFocusActivation(false, 3, null), false);
});

test('a timed-out run is labeled awaiting_input only when the tail asks', () => {
  assert.equal(terminalTimeoutStatus('Continue? [y/n]'), 'awaiting_input');
  assert.equal(terminalTimeoutStatus('Password: '), 'awaiting_input');
  assert.equal(terminalTimeoutStatus('line 1\nline 2\n> '), 'awaiting_input');
  assert.equal(terminalTimeoutStatus('building the widget...'), 'running');
  assert.equal(terminalTimeoutStatus(''), 'running');
});

test('agent run without a session creates one, polls to exit and returns the digest', async () => {
  const created = [];
  const reads = [];
  const delays = [];
  const outputs = [
    { status: 'running', exitCode: null, digest: null, text: 'hi\n' },
    {
      status: 'exited',
      exitCode: 0,
      digest: 'printf hi · exit 0 · 12 ms\nhi',
      text: 'hi',
    },
  ];
  const api = {
    createSession: async (input) => {
      created.push(input);
      return { id: 'term-agent' };
    },
    readOutput: async (sessionId, lines) => {
      reads.push({ sessionId, lines });
      const next = outputs[Math.min(reads.length - 1, outputs.length - 1)];
      return {
        sessionId,
        status: next.status,
        exitCode: next.exitCode,
        command: 'printf hi',
        digest: next.digest,
        durationMs: next.exitCode === null ? null : 12,
        text: next.text,
      };
    },
    writeInput: async () => assert.fail('a new run must not write input'),
  };

  const result = await runTerminalCommand(
    api,
    { command: 'printf hi' },
    { now: () => 0, sleep: async (ms) => delays.push(ms) }
  );
  assert.deepEqual(created, [{ owner: 'agent', command: 'printf hi' }]);
  assert.deepEqual(
    reads,
    [
      { sessionId: 'term-agent', lines: 25 },
      { sessionId: 'term-agent', lines: 25 },
    ]
  );
  assert.deepEqual(delays, [150]);
  assert.equal(result.status, 'done');
  assert.equal(result.sessionId, 'term-agent');
  assert.equal(result.exitCode, 0);
  assert.equal(result.digest, 'printf hi · exit 0 · 12 ms\nhi');
  assert.equal(result.tail, 'hi');
});

test('agent run timeout classifies the tail and never exceeds the deadline', async () => {
  for (const [tail, expected] of [
    ['Password: ', 'awaiting_input'],
    ['still building…', 'running'],
  ]) {
    let now = 0;
    const delays = [];
    const api = {
      createSession: async () => ({ id: 'term-agent' }),
      readOutput: async (sessionId) => ({
        sessionId,
        status: 'running',
        exitCode: null,
        command: 'sleep 30',
        digest: null,
        durationMs: null,
        text: tail,
      }),
      writeInput: async () => undefined,
    };
    const result = await runTerminalCommand(
      api,
      { command: 'sleep 30', timeoutMs: 4 },
      {
        now: () => now,
        sleep: async (ms) => {
          delays.push(ms);
          now += ms;
        },
      }
    );
    // timeoutMs 4 clamps up to the 1 s floor; polling never overshoots it.
    assert.equal(now, 1000);
    assert.ok(delays.every((ms) => ms <= 150));
    assert.equal(result.status, expected);
    assert.equal(result.tail, tail);
  }
});

test('agent read clamps lines and sends the clamped window to the API', async () => {
  assert.equal(clampReadLines(undefined), 25);
  assert.equal(clampReadLines(0), 1);
  assert.equal(clampReadLines(3.7), 4);
  assert.equal(clampReadLines(999), 100);
  assert.equal(clampReadLines('10'), 25);
  assert.equal(clampReadLines(Number.NaN), 25);

  const reads = [];
  const api = {
    createSession: async () => assert.fail('read must not create a session'),
    readOutput: async (sessionId, lines) => {
      reads.push(lines);
      return {
        sessionId,
        status: 'running',
        exitCode: null,
        command: null,
        digest: null,
        durationMs: null,
        text: 'tail',
      };
    },
    writeInput: async () => assert.fail('read must not write input'),
  };
  assert.equal((await readTerminalTail(api, 'term-7')).tail, 'tail');
  assert.equal((await readTerminalTail(api, 'term-7', 0)).tail, 'tail');
  assert.equal((await readTerminalTail(api, 'term-7', 500)).tail, 'tail');
  assert.deepEqual(reads, [25, 1, 100]);
});

test('agent targeted run writes command plus CR and agent send writes exact bytes', async () => {
  const writes = [];
  const reads = [];
  const api = {
    createSession: async () => assert.fail('a targeted run must not create a session'),
    readOutput: async (sessionId, lines) => {
      reads.push({ sessionId, lines });
      return {
        sessionId,
        status: 'awaiting_input',
        exitCode: null,
        command: null,
        digest: null,
        durationMs: null,
        text: 'Continue? [y/n]',
      };
    },
    writeInput: async (sessionId, input) => writes.push({ sessionId, input }),
  };

  const run = await runTerminalCommand(
    api,
    { command: 'printf hi', sessionId: ' term-7 ' },
    { sleep: async () => undefined }
  );
  assert.deepEqual(writes[0], { sessionId: 'term-7', input: 'printf hi\r' });
  assert.equal(run.status, 'awaiting_input');
  assert.equal(run.sessionId, 'term-7');

  const send = await sendTerminalBytes(
    api,
    { sessionId: 'term-7', input: 'y' },
    { sleep: async () => undefined }
  );
  assert.deepEqual(writes[1], { sessionId: 'term-7', input: 'y' });
  assert.equal(send.tail, 'Continue? [y/n]');
  assert.deepEqual(reads, [
    { sessionId: 'term-7', lines: 25 },
    { sessionId: 'term-7', lines: 25 },
  ]);
});

test('a session created while open is merged into the tab list', () => {
  const base = {
    title: 'shell',
    owner: 'user',
    status: 'running',
    exitCode: null,
    command: null,
  };
  const current = [{ ...base, id: 'term-1' }];
  const incoming = [
    { ...base, id: 'term-1', status: 'awaiting_input' },
    { ...base, id: 'term-agent', owner: 'agent', title: 'agent run' },
  ];
  const merged = mergeTerminalSessions(current, incoming);
  assert.deepEqual(merged.map((session) => session.id), ['term-1', 'term-agent']);
  // Server rows win for a known id, and duplicates never add a second tab.
  assert.equal(merged[0].status, 'awaiting_input');
  assert.equal(merged[1].owner, 'agent');
});

test('terminal reconcile drops tabs the server reaped', () => {
  const base = {
    title: 'shell',
    owner: 'agent',
    status: 'exited',
    exitCode: 0,
    command: 'echo done',
  };
  const current = [
    { ...base, id: 'term-1' },
    { ...base, id: 'term-reaped' },
  ];
  const incoming = [{ ...base, id: 'term-1', status: 'running', title: 'still here' }];
  const reconciled = mergeTerminalSessions(current, incoming);
  assert.deepEqual(reconciled.map((session) => session.id), ['term-1']);
  assert.equal(reconciled[0].status, 'running');
  assert.equal(reconciled[0].title, 'still here');
  assert.deepEqual(mergeTerminalSessions(reconciled, []), []);
});

test('the context note is compact JSON and spoken summaries stay short', () => {
  const header = buildContextHeader({
    activeScope: 'project-1',
    activeView: 'map',
    selected: { kind: 'draft', id: 'fn_checkout' },
    openDrawer: { kind: 'draft', id: 'fn_checkout' },
  });
  const note = contextNote(header);
  assert.match(note, /^Active context: \{/);
  const parsed = JSON.parse(note.replace('Active context: ', ''));
  assert.equal(parsed.activeView, 'map');
  assert.equal(parsed.selected.id, 'fn_checkout');
  assert.equal('visibleBlockIds' in parsed, false);

  const spoken = spokenSummary('## Done\n\n**Created** `User` with three fields.\n');
  assert.equal(spoken, 'Done Created User with three fields.');
  assert.ok(spokenSummary('x'.repeat(400)).length <= 240);
});

test('vision gate attaches only for a vision model and a visual turn', () => {
  assert.equal(
    shouldAttachViewport({ vision: false, requested: false, question: 'why is this clipped?' }),
    false
  );
  assert.equal(
    shouldAttachViewport({ vision: false, requested: true, question: 'create a schema' }),
    false
  );
  assert.equal(
    shouldAttachViewport({ vision: true, requested: false, question: 'why is this clipped?' }),
    true
  );
  assert.equal(
    shouldAttachViewport({ vision: true, requested: false, question: 'show me the layout' }),
    true
  );
  assert.equal(
    shouldAttachViewport({ vision: true, requested: false, question: 'create a User schema' }),
    false
  );
  assert.equal(
    shouldAttachViewport({ vision: true, requested: true, question: 'create a User schema' }),
    true
  );
  assert.equal(VISION_QUESTION.test('the drawer overlaps the footer'), true);
});

test('voice provider resolution prefers Speech Spark and hides the mic otherwise', () => {
  const full = { available: true, provider: 'speechspark', tts: true, stt: true };
  assert.equal(chooseVoiceProvider(full), 'speechspark');
  assert.equal(chooseVoiceProvider({ ...full, stt: false }), null);
  assert.equal(chooseVoiceProvider({ ...full, available: false }), null);
  assert.equal(chooseVoiceProvider(null), null);
});

test('encodeWav writes a mono 16-bit PCM header and little-endian samples', () => {
  const samples = new Float32Array([0, 0.5, -0.5]);
  const buffer = encodeWav(samples, 22050);
  assert.equal(buffer.byteLength, 44 + samples.length * 2);
  const view = new DataView(buffer);
  const ascii = (offset, length) =>
    Array.from({ length }, (_, index) => String.fromCharCode(view.getUint8(offset + index))).join('');
  assert.equal(ascii(0, 4), 'RIFF');
  assert.equal(ascii(8, 4), 'WAVE');
  assert.equal(ascii(12, 4), 'fmt ');
  assert.equal(ascii(36, 4), 'data');
  assert.equal(view.getUint32(4, true), 36 + samples.length * 2);
  assert.equal(view.getUint16(20, true), 1);
  assert.equal(view.getUint16(22, true), 1);
  assert.equal(view.getUint32(24, true), 22050);
  assert.equal(view.getUint16(34, true), 16);
  assert.equal(view.getUint32(40, true), samples.length * 2);
  assert.equal(view.getInt16(44, true), 0);
  assert.equal(view.getInt16(46, true), Math.floor(0.5 * 0x7fff));
  assert.equal(view.getInt16(48, true), Math.floor(-0.5 * 0x8000));
});

test('the active context header is bounded and omits visibleBlockIds', () => {
  const header = buildContextHeader({
    activeScope: ' project-1 ',
    activeView: 'map',
    selected: { kind: 'schema', id: 'sch_user' },
    openDrawer: { kind: 'schema', id: 'sch_user' },
  });
  assert.equal(header.activeScope, 'project-1');
  assert.equal('visibleBlockIds' in header, false);

  const serialized = serializeContextHeader(header);
  const parsed = JSON.parse(serialized);
  assert.equal(parsed.activeView, 'map');
  assert.equal(parsed.selected.kind, 'schema');
  assert.equal(parsed.openDrawer.id, 'sch_user');
  assert.equal('visibleBlockIds' in parsed, false);
});

test('a long active context header clamps ids and stays valid compact JSON', () => {
  const header = buildContextHeader({
    activeScope: 'p'.repeat(400),
    activeView: 'raw',
    selected: { kind: 'function', id: 'f'.repeat(400) },
    openDrawer: { kind: 'assistant' },
  });
  const serialized = serializeContextHeader(header);
  const parsed = JSON.parse(serialized);
  assert.equal(parsed.activeScope.length, 160);
  assert.equal(parsed.selected.id.length, 120);
  assert.equal(parsed.openDrawer.kind, 'assistant');
  assert.equal('visibleBlockIds' in parsed, false);
  assert.equal(serialized.includes('\n'), false);
});

rmSync(outDir, { recursive: true, force: true });
console.log('UI_TEST_OK');

test('agent access defaults to full and keys by project', () => {
  assert.equal(normalizeAgentAccess(undefined), 'full');
  assert.equal(normalizeAgentAccess('something'), 'full');
  assert.equal(normalizeAgentAccess('limited'), 'limited');
  assert.equal(agentAccessKey('project-a'), 'fnscope-agent-access:project-a');
});

// --- Live Operator live status and assistant typography (agent-lifecycle-ui) ---

const LIVE_NOW = Date.parse('2026-12-13T18:00:00.000Z');

function agentEvent(seq, kind, payload, offsetMs = 0, callId = null) {
  return {
    seq,
    kind,
    callId,
    payload,
    createdAt: new Date(LIVE_NOW + offsetMs).toISOString(),
  };
}

function liveTurn(seq, events, status = 'streaming') {
  return { id: seq, role: 'assistant', content: '', seq, status, events };
}

test('the live ticker names the running task and action', () => {
  const events = [
    agentEvent(1, 'TasksUpdated', {
      tasks: [
        { id: 't1', title: 'Scan the repo', status: 'completed' },
        { id: 't2', title: 'Draft the schemas', status: 'in_progress' },
      ],
    }),
    agentEvent(2, 'ActionProposed', { tool: 'blueprint.upsertSchema' }, 1000, 'call-1'),
    agentEvent(3, 'ActionStarted', { label: 'Blueprint  listSchemas' }, 1100, 'call-1'),
  ];
  const status = deriveLiveStatus([liveTurn(4, events)], LIVE_NOW + 2000);
  assert.equal(status.scopeId, 's4');
  assert.equal(status.label, 'Tasks 1/2 \u00b7 Blueprint listSchemas');
  assert.equal(status.badge, 'Tasks 1/2');
  assert.equal(status.phase, 'working');
  assert.equal(status.done, 1);
  assert.equal(status.total, 2);
});

test('a live thought reports its elapsed seconds and first line', () => {
  const events = [
    agentEvent(1, 'ThoughtStarted', { step: 1 }, -9000),
    agentEvent(2, 'ThoughtDelta', { step: 1, text: 'Creating validation drafts\nsecond line' }, -8500),
  ];
  const status = deriveLiveStatus([liveTurn(2, events)], LIVE_NOW);
  assert.equal(status.label, 'Thought 9s \u00b7 Creating validation drafts');
  assert.equal(status.badge, 'Thought 9s');
});

test('a pending approval outranks the running work', () => {
  const events = [
    agentEvent(1, 'ActionProposed', { tool: 'terminal.run' }, 0, 'call-9'),
    agentEvent(
      2,
      'PermissionAsked',
      { action: 'terminal.run', preview: '$ pytest -q', resources: ['pytest -q'] },
      10,
      'call-9'
    ),
  ];
  const status = deriveLiveStatus([liveTurn(3, events)], LIVE_NOW + 1000);
  assert.equal(status.phase, 'approval');
  assert.equal(status.label, 'Waiting for approval \u00b7 pytest -q');
  assert.equal(status.badge, 'Approval');
});

test('a sealed turn reports Done then settles back to idle', () => {
  const events = [
    agentEvent(1, 'TasksUpdated', {
      tasks: [
        { id: 't1', title: 'One', status: 'completed' },
        { id: 't2', title: 'Two', status: 'completed' },
      ],
    }),
    agentEvent(2, 'ScopeSealed', { reason: 'final' }, 2000),
  ];
  const status = deriveLiveStatus([liveTurn(5, events, 'complete')], LIVE_NOW + 3000);
  assert.equal(status.phase, 'complete');
  assert.equal(status.label, 'Done \u00b7 2/2 tasks');
  assert.equal(status.badge, 'Done 2/2');
  assert.equal(liveStatusVisible(status, LIVE_NOW + 3000), true);
  assert.equal(
    liveStatusVisible(status, LIVE_NOW + 2000 + COMPLETION_HOLD_MS),
    false
  );
});

test('a stuck turn needs attention instead of a clean completion', () => {
  const events = [agentEvent(1, 'ScopeSealed', { reason: 'step_limit' }, 1000)];
  const status = deriveLiveStatus([liveTurn(6, events, 'interrupted')], LIVE_NOW + 2000);
  assert.equal(status.phase, 'issues');
  assert.equal(status.label, 'Stopped: Step limit');
  assert.equal(status.badge, 'Needs attention');
  const quota = deriveLiveStatus(
    [
      liveTurn(
        8,
        [
          agentEvent(1, 'ActionFailed', { error: 'quota exceeded' }, 900, 'engine'),
          agentEvent(2, 'ScopeSealed', { reason: 'error' }, 1000),
        ],
        'error'
      ),
    ],
    LIVE_NOW + 2000
  );
  assert.equal(quota.phase, 'issues');
  assert.match(quota.label, /quota exceeded/);
});

test('no live turn means no ticker at all', () => {
  assert.equal(deriveLiveStatus([], LIVE_NOW), null);
  assert.equal(
    deriveLiveStatus([{ id: 1, role: 'assistant', content: 'hi', seq: 1 }], LIVE_NOW),
    null
  );
});

test('the mini-peek gets the latest four resolved rows', () => {
  const events = [];
  for (let index = 1; index <= 6; index += 1) {
    events.push(agentEvent(index, 'ActionStarted', { label: `Step ${index}` }, index * 100, `call-${index}`));
  }
  const status = deriveLiveStatus([liveTurn(7, events)], LIVE_NOW + 1000);
  assert.equal(status.recent.length, 4);
  assert.deepEqual(
    status.recent.map((step) => step.label),
    ['Step 3', 'Step 4', 'Step 5', 'Step 6']
  );
});

test('assistant composer heights persist per surface and legacy card fields are dropped', () => {
  assert.equal(clampAssistantComposerHeight(0), 0);
  assert.equal(clampAssistantComposerHeight(-10), 0);
  assert.equal(clampAssistantComposerHeight(20), 64);
  assert.equal(clampAssistantComposerHeight(120), 120);
  assert.equal(clampAssistantComposerHeight(900), 360);
  const defaults = normalizeUiState({});
  assert.equal(defaults.assistantComposerHeight, 0);
  assert.equal(defaults.liveOperatorComposerHeight, 0);
  const saved = normalizeUiState({
    assistantComposerHeight: 134,
    liveOperatorComposerHeight: 180,
    liveOperatorCardPos: { x: 10, y: 20 },
    liveOperatorSize: { width: 520, height: 390 },
  });
  assert.equal(saved.assistantComposerHeight, 134);
  assert.equal(saved.liveOperatorComposerHeight, 180);
  assert.equal('liveOperatorCardPos' in saved, false);
  assert.equal('liveOperatorSize' in saved, false);
});

test('an empty assistant reply renders no bubble under a working scope', () => {
  assert.equal(showsReplyBubble(''), false);
  assert.equal(showsReplyBubble('   \n\t'), false);
  assert.equal(showsReplyBubble('Here is the result.'), true);
});

test('draft edge targets dedupe verbs and prefer a draft over a schema', () => {
  const order = draftOf({
    id: 'dfn_order',
    name: 'Order',
    edges: [
      { id: 'e1', fnId: 'dfn_order', targetSchemaId: 'sch_invoice', kind: 'writes' },
      { id: 'e2', fnId: 'dfn_order', targetSchemaId: 'sch_invoice', kind: 'reads', label: 'price' },
      { id: 'e3', fnId: 'dfn_order', targetSchemaId: 'sch_invoice', kind: 'reads' },
      { id: 'e4', fnId: 'dfn_order', targetSchemaId: 'dfn_audit', kind: 'calls' },
      { id: 'e5', fnId: 'dfn_order', targetSchemaId: 'missing', kind: 'reads' },
    ],
  });
  const invoice = { id: 'sch_invoice', name: 'Invoice', fields: [], relations: [] };
  const audit = draftOf({ id: 'dfn_audit', name: 'Audit' });
  const targets = resolveDraftEdgeTargets(order, [invoice], [order, audit]);

  assert.deepEqual(
    targets.map((target) => [target.kind, target.id, target.name]),
    [
      ['schema', 'sch_invoice', 'Invoice'],
      ['draft', 'dfn_audit', 'Audit'],
    ]
  );
  assert.deepEqual(targets[0].kinds, ['writes', 'reads']);
  assert.deepEqual(targets[0].labels, ['price']);
  assert.equal(targets[1].kinds[0], 'calls');
});

test('viewport capture data URLs split into JPEG MIME and base64 bytes', () => {
  assert.deepEqual(imageFromDataUrl('data:image/jpeg;base64,/9j/AAAA'), {
    mime: 'image/jpeg',
    data: '/9j/AAAA',
  });
  assert.equal(imageFromDataUrl('data:text/plain;base64,AAAA'), null);
  assert.equal(imageFromDataUrl('not-a-data-url'), null);
});

test('explicit peer draft edges round-trip and resolve for the canvas', () => {
  const validate = draftOf({ id: 'dfn_validate', name: 'validateGuestInput' });
  const create = draftOf({
    id: 'dfn_create',
    name: 'createReservation',
    edges: [
      {
        id: 'e1',
        fnId: 'dfn_create',
        targetKind: 'draft',
        targetId: 'dfn_validate',
        kind: 'calls',
      },
    ],
  });
  const normalized = normalizeDraftRecord(create);
  assert.ok(normalized);
  assert.equal(normalized.edges[0].targetKind, 'draft');
  assert.equal(normalized.edges[0].targetId, 'dfn_validate');
  const payload = buildDraftPayload(normalized);
  assert.equal(payload.edges[0].targetKind, 'draft');
  assert.equal(payload.edges[0].targetId, 'dfn_validate');
  assert.equal(payload.edges[0].targetDraftId, 'dfn_validate');
  assert.equal(payload.edges[0].targetSchemaId, undefined);

  const targets = resolveDraftEdgeTargets(normalized, [], [create, validate]);
  assert.deepEqual(targets.map((target) => [target.kind, target.id]), [['draft', 'dfn_validate']]);
  assert.deepEqual(incomingDrafts(validate, [create, validate]).map((target) => target.id), [
    'dfn_create',
  ]);
});

test('schema payload preserves sourceField foreign-key bindings', () => {
  const schema = normalizeSchemaRecord({
    id: 'sch_reservation',
    name: 'Reservation',
    fields: [],
    relations: [
      { id: 'rel_guest', kind: 'belongsTo', targetSchemaId: 'sch_guest', field: 'guestId' },
      { id: 'rel_room', kind: 'belongsTo', targetSchemaId: 'sch_room', sourceField: ' roomId ' },
    ],
  });
  assert.ok(schema);
  assert.equal(schema.relations[0].sourceField, 'guestId');
  assert.equal(schema.relations[1].sourceField, 'roomId');
  const payload = buildSchemaPayload(schema);
  assert.equal(payload.relations[0].sourceField, 'guestId');
  assert.equal(payload.relations[1].sourceField, 'roomId');
});

test('draft id wins when a legacy edge collides with a schema id', () => {
  const shared = 'same';
  const draft = draftOf({
    id: 'dfn_owner',
    edges: [{ id: 'e1', fnId: 'dfn_owner', targetSchemaId: shared, kind: 'calls' }],
  });
  const other = draftOf({ id: shared, name: 'Colliding draft' });
  const schema = { id: shared, name: 'Colliding schema', fields: [], relations: [] };
  const [target] = resolveDraftEdgeTargets(draft, [schema], [draft, other]);
  assert.equal(target.kind, 'draft');
  assert.equal(target.name, 'Colliding draft');
});

test('incoming drafts are derived from real edges and mark entry drafts', () => {
  const caller = draftOf({
    id: 'dfn_caller',
    name: 'Caller',
    edges: [{ id: 'e1', fnId: 'dfn_caller', targetSchemaId: 'dfn_target', kind: 'calls' }],
  });
  const target = draftOf({ id: 'dfn_target', name: 'Target' });
  const lonely = draftOf({ id: 'dfn_lonely', name: 'Lonely' });

  const callers = incomingDrafts(target, [caller, target, lonely]);
  assert.deepEqual(callers.map((entry) => entry.id), ['dfn_caller']);
  assert.deepEqual(callers[0].kinds, ['calls']);
  assert.equal(isEntryDraft(target, [caller, target, lonely]), false);
  assert.equal(isEntryDraft(lonely, [caller, target, lonely]), true);
  // A draft never calls itself into the caller list.
  assert.deepEqual(incomingDrafts(caller, [caller]), []);
});

test('draft findings include direct targets and findings on its own steps', () => {
  const draft = draftOf({
    id: 'dfn_order',
    steps: [{ id: 'stp_create', title: 'Create order' }],
  });
  const findings = [
    { id: 'f1', severity: 'warning', rule: 'draft.returns', targetId: 'dfn_order', targetKind: 'draft', message: 'no returns' },
    { id: 'f2', severity: 'error', rule: 'step.empty', targetId: 'stp_create', targetKind: 'step', message: 'empty step' },
    { id: 'f3', severity: 'info', rule: 'step.other', targetId: 'stp_else', targetKind: 'step', message: 'other draft' },
    { id: 'f4', severity: 'info', rule: 'schema.field', targetId: 'sch_x', targetKind: 'schema', message: 'schema' },
  ];
  assert.deepEqual(
    draftFindings(findings, draft).map((finding) => finding.id),
    ['f1', 'f2']
  );
});

test('input rows keep defaults and stable fallback keys', () => {
  const draft = draftOf({
    id: 'dfn_inputs',
    inputs: [
      { name: 'roomId', fieldType: 'string', required: true },
      { id: 'in_guests', name: 'guests', fieldType: 'integer', required: false, default: '2' },
    ],
  });
  const rows = inputsWithDefaults(draft);
  assert.equal(rows.length, 2);
  assert.equal(rows[0].id, 'roomId-0');
  assert.equal(rows[0].required, true);
  assert.equal(rows[0].default, '');
  assert.equal(rows[1].default, '2');
});

function schemaOf(overrides) {
  return {
    id: 'sch',
    name: 'Schema',
    fields: [],
    relations: [],
    ...overrides,
  };
}

test('blueprint columns separate validation, services and data', () => {
  assert.equal(blueprintColumnFor(draftOf({ name: 'validateBooking' }), true), 'entry');
  assert.equal(blueprintColumnFor(draftOf({ name: 'createReservation' }), false), 'service');
  assert.equal(blueprintColumnFor(draftOf({ name: 'transitionReservation' }), true), 'service');
  assert.equal(blueprintColumnFor(draftOf({ name: 'getBooking' }), false), 'entry');
  assert.equal(blueprintColumnFor(draftOf({ name: 'getBooking' }), true), 'service');
});

test('the swimlane layout puts entry, service and schema in three columns', () => {
  const validate = draftOf({
    id: 'dfn_validate',
    name: 'validateBooking',
    edges: [{ id: 'e1', fnId: 'dfn_validate', targetSchemaId: 'sch_room', kind: 'reads' }],
  });
  const create = draftOf({
    id: 'dfn_create',
    name: 'createReservation',
    edges: [
      { id: 'e2', fnId: 'dfn_create', targetSchemaId: 'sch_reservation', kind: 'writes' },
      { id: 'e3', fnId: 'dfn_create', targetSchemaId: 'sch_room', kind: 'reads' },
    ],
  });
  const cancel = draftOf({
    id: 'dfn_cancel',
    name: 'cancelReservation',
    edges: [{ id: 'e4', fnId: 'dfn_cancel', targetSchemaId: 'sch_reservation', kind: 'mutates' }],
  });
  const room = schemaOf({ id: 'sch_room', name: 'Room' });
  const reservation = schemaOf({ id: 'sch_reservation', name: 'Reservation' });
  const layout = layoutBlueprintSwimlanes([validate, create, cancel], [room, reservation]);

  assert.deepEqual(layout.entry, ['dfn_validate']);
  assert.deepEqual(new Set(layout.service), new Set(['dfn_create', 'dfn_cancel']));
  assert.equal(layout.columns.dfn_validate, 'entry');
  assert.equal(layout.columns.sch_room, 'schema');
  assert.equal(layout.draftPositions.dfn_validate.x, 24);
  assert.equal(layout.draftPositions.dfn_create.x, 24 + SWIMLANE_COLUMN_STEP);
  assert.equal(layout.schemaPositions.sch_room.x, 24 + SWIMLANE_COLUMN_STEP * 2);
  const serviceRows = layout.service.map((id) => layout.draftPositions[id].y);
  assert.equal(Math.abs(serviceRows[0] - serviceRows[1]), 136 + SWIMLANE_ROW_GAP);
  assert.ok(layout.width > SWIMLANE_COLUMN_STEP * 2);
});

test('a data-only scope starts its schema column on the left', () => {
  const room = schemaOf({ id: 'sch_room', name: 'Room' });
  const layout = layoutBlueprintSwimlanes([], [room]);
  assert.equal(layout.schemaPositions.sch_room.x, 24);
});

test('downstream ids follow draft calls and schema relations', () => {
  const validate = draftOf({
    id: 'dfn_validate',
    name: 'validateBooking',
    edges: [{ id: 'e1', fnId: 'dfn_validate', targetSchemaId: 'dfn_create', kind: 'calls' }],
  });
  const create = draftOf({
    id: 'dfn_create',
    name: 'createReservation',
    edges: [{ id: 'e2', fnId: 'dfn_create', targetSchemaId: 'sch_reservation', kind: 'writes' }],
  });
  const cancel = draftOf({
    id: 'dfn_cancel',
    name: 'cancelReservation',
    edges: [{ id: 'e3', fnId: 'dfn_cancel', targetSchemaId: 'sch_invoice', kind: 'writes' }],
  });
  const reservation = schemaOf({
    id: 'sch_reservation',
    name: 'Reservation',
    relations: [{ id: 'r1', kind: 'belongsTo', targetSchemaId: 'sch_room' }],
  });
  const room = schemaOf({ id: 'sch_room', name: 'Room' });
  const invoice = schemaOf({ id: 'sch_invoice', name: 'Invoice' });
  const drafts = [validate, create, cancel];
  const schemas = [reservation, room, invoice];

  assert.deepEqual(
    new Set(downstreamIds(['dfn_validate'], drafts, schemas)),
    new Set(['dfn_validate', 'dfn_create', 'sch_reservation', 'sch_room'])
  );
  assert.deepEqual(
    new Set(downstreamIds(['dfn_cancel'], drafts, schemas)),
    new Set(['dfn_cancel', 'sch_invoice'])
  );
});

test('isolation keeps the focus and its direct neighbours only', () => {
  const validate = draftOf({
    id: 'dfn_validate',
    name: 'validateBooking',
    edges: [{ id: 'e1', fnId: 'dfn_validate', targetSchemaId: 'dfn_create', kind: 'calls' }],
  });
  const create = draftOf({
    id: 'dfn_create',
    name: 'createReservation',
    edges: [{ id: 'e2', fnId: 'dfn_create', targetSchemaId: 'sch_reservation', kind: 'writes' }],
  });
  const reservation = schemaOf({
    id: 'sch_reservation',
    name: 'Reservation',
    relations: [{ id: 'r1', kind: 'belongsTo', targetSchemaId: 'sch_room' }],
  });
  const room = schemaOf({ id: 'sch_room', name: 'Room' });
  const isolated = isolationIds(['dfn_create'], [validate, create], [reservation, room]);

  assert.deepEqual(
    new Set(isolated),
    new Set(['dfn_create', 'dfn_validate', 'sch_reservation'])
  );
  assert.equal(isolated.has('sch_room'), false);
});

test('edge labels reveal only when an endpoint is focused or selected', () => {
  assert.equal(edgeLabelRevealed([], [], 'a', 'b'), false);
  assert.equal(edgeLabelRevealed(['a'], [], 'a', 'b'), true);
  assert.equal(edgeLabelRevealed([], ['b'], 'a', 'b'), true);
  assert.equal(edgeLabelRevealed(['c'], ['d'], 'a', 'b'), false);
});

test('edge verbs map to the four colour families', () => {
  assert.equal(blueprintEdgeTone('calls'), 'calls');
  assert.equal(blueprintEdgeTone('writes'), 'writes');
  assert.equal(blueprintEdgeTone('mutates'), 'writes');
  assert.equal(blueprintEdgeTone('reads'), 'reads');
  assert.equal(blueprintEdgeTone('belongsTo'), 'relation');
  assert.equal(blueprintEdgeClass('calls'), 'text-info');
  assert.equal(blueprintEdgeClass('writes'), 'text-warn');
  assert.equal(blueprintEdgeClass('reads'), 'text-ok');
  assert.equal(blueprintEdgeClass('relation'), 'text-muted');
});

test('panels default to docked with usable isolated bounds', () => {
  const panels = defaultPanelStates();
  assert.deepEqual(Object.keys(panels).sort(), ['assistant', 'inspector', 'terminal']);
  for (const panel of Object.values(panels)) {
    assert.equal(panel.mode, 'docked');
    assert.ok(panel.bounds.width >= PANEL_MIN_WIDTH);
    assert.ok(panel.bounds.height >= PANEL_MIN_HEIGHT);
  }
});

test('floating panel bounds stay inside the viewport and above the minimum', () => {
  const clamped = clampPanelBounds({ x: -40, y: 900, width: 100, height: 100 }, 900, 700);
  assert.equal(clamped.width, PANEL_MIN_WIDTH);
  assert.equal(clamped.height, PANEL_MIN_HEIGHT);
  assert.equal(clamped.x, 0);
  assert.equal(clamped.y, 700 - PANEL_MIN_HEIGHT);
  const tooBig = clampPanelBounds({ x: 50, y: 50, width: 2000, height: 2000 }, 900, 700);
  assert.equal(tooBig.width, 900);
  assert.equal(tooBig.height, 700);
  assert.equal(tooBig.x, 0);
  assert.equal(tooBig.y, 0);
});

test('panel state validation keeps one bad panel from poisoning the others', () => {
  const panels = normalizePanelStates({
    assistant: { mode: 'floating', bounds: { x: 10, y: 20, width: 400, height: 500 } },
    terminal: { mode: 'bogus', bounds: { x: 0, y: 0, width: 1, height: 1 } },
    inspector: 'nope',
  });
  assert.equal(panels.assistant.mode, 'floating');
  assert.deepEqual(panels.assistant.bounds, { x: 10, y: 20, width: 400, height: 500 });
  assert.equal(panels.terminal.mode, 'docked');
  assert.equal(panels.terminal.bounds.width, 780);
  assert.equal(panels.inspector.mode, 'docked');
});

test('workspace sync accepts a complete snapshot and drops a malformed one', () => {
  const valid = normalizeWorkspaceSnapshot({
    scopeId: 'default',
    selectedId: 'fn_a',
    draftSelectedIds: ['fn_a'],
    schemaSelectedIds: ['sch_b'],
    view: 'node',
    theme: 'graphite',
    openFile: 'src/app.ts',
    reveal: { fnId: 'fn_a', startLine: 9, endLine: 20 },
    stamp: 42,
  });
  assert.deepEqual(valid, {
    scopeId: 'default',
    selectedId: 'fn_a',
    draftSelectedIds: ['fn_a'],
    schemaSelectedIds: ['sch_b'],
    view: 'node',
    theme: 'graphite',
    openFile: 'src/app.ts',
    reveal: { fnId: 'fn_a', startLine: 9, endLine: 20 },
    stamp: 42,
  });
  assert.equal(normalizeWorkspaceSnapshot({ ...valid, draftSelectedIds: ['fn_a', 3] }), null);
  assert.equal(normalizeWorkspaceSnapshot({ ...valid, view: '' }), null);
  assert.deepEqual(normalizeWorkspaceMessage({ type: 'hello' }), { type: 'hello' });
  assert.deepEqual(normalizeWorkspaceMessage({ type: 'panel-closed', panel: 'terminal' }), {
    type: 'panel-closed',
    panel: 'terminal',
  });
  assert.deepEqual(
    normalizeWorkspaceMessage({ type: 'open-session', sessionId: ' fs_watcher ' }),
    { type: 'open-session', sessionId: 'fs_watcher' }
  );
  assert.equal(normalizeWorkspaceMessage({ type: 'open-session', sessionId: '' }), null);
  assert.equal(normalizeWorkspaceMessage({ type: 'open-session' }), null);
  assert.equal(normalizeWorkspaceMessage({ type: 'state', state: { view: 'node' } }), null);
  assert.equal(normalizeWorkspaceMessage({ type: 'unknown' }), null);
  assert.deepEqual(
    normalizeWorkspaceMessage({
      type: 'quote-range',
      range: { path: 'src/app.ts', startLine: 9, endLine: 20, text: 'const x = 1;' },
    }),
    {
      type: 'quote-range',
      range: {
        id: 'src/app.ts:9-20',
        path: 'src/app.ts',
        startLine: 9,
        endLine: 20,
        text: 'const x = 1;',
      },
    }
  );
  assert.equal(
    normalizeWorkspaceMessage({ type: 'quote-range', range: { path: '', text: 'x' } }),
    null
  );
});

test('ui state restores panels or falls back to the docked defaults', () => {
  const restored = normalizeUiState({
    panels: { terminal: { mode: 'window', bounds: { x: 2, y: 3, width: 600, height: 400 } } },
  });
  assert.equal(restored.panels.terminal.mode, 'window');
  assert.deepEqual(restored.panels.terminal.bounds, { x: 2, y: 3, width: 600, height: 400 });
  assert.equal(restored.panels.assistant.mode, 'docked');
  const fallback = normalizeUiState({});
  assert.equal(fallback.panels.assistant.mode, 'docked');
});

test('detached assistant merges hydration and live SSE turns instead of replacing them', () => {
  const event = (seq, kind = 'StepStarted', payload = { step: seq }) => ({
    seq,
    kind,
    payload,
    createdAt: '',
  });
  const delta = (step, text) => event(0, 'ThoughtDelta', { step, text });
  const existing = [
    { id: 1, role: 'user', content: 'optimistic ask' },
    {
      id: 2,
      role: 'assistant',
      content: 'partial',
      status: 'streaming',
      seq: 3,
      events: [event(3), delta(2, 'a ')],
    },
  ];
  let nextId = 10;
  const merged = mergeTurnsByIdentity(
    existing,
    [
      { id: 7, role: 'user', content: 'optimistic ask', seq: 2, status: 'complete' },
      {
        id: 8,
        role: 'assistant',
        content: 'final',
        status: 'complete',
        seq: 3,
        events: [event(3), event(4), delta(2, 'a '), delta(2, 'b')],
      },
    ],
    () => ++nextId
  );
  assert.equal(nextId, 10, 'reconciled turns keep their local ids');
  assert.deepEqual(merged.map((turn) => turn.id), [1, 2]);
  assert.equal(merged[0].seq, 2);
  assert.equal(merged[0].status, 'complete');
  assert.equal(merged[1].content, 'final');
  assert.equal(merged[1].status, 'complete');
  assert.deepEqual(merged[1].events.map((entry) => entry.seq || entry.kind), [3, 4, 'ThoughtDelta', 'ThoughtDelta']);
  assert.deepEqual(merged[1].events.slice(-2).map((entry) => entry.payload.text), ['a ', 'b']);

  // Hydration finished first, then an in-flight main-window snapshot arrives with
  // the still-unsequenced optimistic prompt + its assistant scope: pair it with
  // the archived prompt instead of appending a duplicate bubble below the work.
  const archivedUser = { id: 1, role: 'user', content: 'do you see the goal?', seq: 1, status: 'complete' };
  const archivedAssistant = { id: 2, role: 'assistant', content: 'Yes.', seq: 2, status: 'complete', events: [] };
  const paired = mergeTurnsByIdentity(
    [archivedUser, archivedAssistant],
    [
      { id: 12, role: 'user', content: 'do you see the goal?' },
      { id: 13, role: 'assistant', content: 'Yes.', seq: 2, status: 'complete', events: [] },
    ],
    () => ++nextId
  );
  assert.deepEqual(paired.map((turn) => [turn.role, turn.seq, turn.id]), [
    ['user', 1, 1],
    ['assistant', 2, 2],
  ]);

  // A genuinely repeated identical prompt without a following assistant seq is a
  // new turn and must stay visible (not collapsed into the archived one).
  const repeated = mergeTurnsByIdentity(
    [archivedUser, archivedAssistant],
    [
      { ...archivedUser },
      { ...archivedAssistant },
      { id: 14, role: 'user', content: 'do you see the goal?' },
    ],
    () => ++nextId
  );
  assert.equal(repeated.length, 3);
  assert.equal(repeated[2].role, 'user');
  assert.equal(repeated[2].seq, undefined);

  // A live-only SSE turn survives a later hydration add and inserts in seq order.
  const liveOnly = [{ id: 5, role: 'assistant', content: '', status: 'streaming', seq: 5, events: [event(5)] }];
  const hydrated = mergeTurnsByIdentity(
    liveOnly,
    [
      { id: 1, role: 'user', content: 'older', seq: 1, status: 'complete' },
      { id: 5, role: 'assistant', content: '', status: 'streaming', seq: 5, events: [event(5)] },
    ],
    () => ++nextId
  );
  assert.deepEqual(hydrated.map((turn) => turn.seq), [1, 5]);
  assert.equal(hydrated[1].id, 5);

  // Durable SSE frames update in place; live deltas never duplicate or linger past completion.
  const appended = appendLiveEvent([event(6)], event(6, 'Observation', { ok: true }));
  assert.equal(appended.length, 1);
  assert.equal(appended[0].kind, 'Observation');
  const live = mergeTurnEvents([event(6), delta(2, 'streamed')], [event(6), event(7), delta(2, 'streamed'), delta(2, ' body')]);
  assert.deepEqual(live.slice(0, 2).map((entry) => entry.seq), [6, 7]);
  assert.deepEqual(live.slice(2).map((entry) => entry.payload.text), ['streamed', ' body']);
  const settled = mergeTurnEvents(live, [event(8, 'ThoughtCompleted', { step: 2 })]);
  assert.equal(settled.filter((entry) => entry.kind === 'ThoughtDelta').length, 0);

  const liveEvents = new Map();
  seedLiveEvents(liveEvents, merged);
  assert.deepEqual([...liveEvents.keys()], ['s3']);
  assert.equal(liveEvents.get('s3').length, merged[1].events.length);

  const pending = mergePendingInputs(
    [{ id: 'b', seq: 2, delivery: 'queue', text: 'two', createdAt: '' }],
    [{ id: 'a', seq: 1, delivery: 'steer', text: 'one', createdAt: '' }]
  );
  assert.deepEqual(pending.map((item) => item.id), ['a', 'b']);
});

test('optimistic user prompt stays immediately above its assistant scope in every merge path', () => {
  const oldUser = { id: 1, role: 'user', content: 'older prompt', seq: 59, status: 'complete' };
  const oldAssistant = {
    id: 2,
    role: 'assistant',
    content: 'older answer',
    seq: 60,
    status: 'complete',
    events: [],
  };
  const optimistic = { id: 3, role: 'user', content: 'fresh prompt' };
  const liveScope = {
    id: 4,
    role: 'assistant',
    content: '',
    status: 'streaming',
    seq: 62,
    events: [{ seq: 1, kind: 'ScopeOpened', callId: null, payload: {}, createdAt: '' }],
  };

  // Archived assistant scope discovered before the user prompt gets its seq:
  // mergeArchivedTurns must append after the unsequenced optimistic prompt.
  const previous = [oldUser, oldAssistant, optimistic];
  let nextId = 20;
  const archived = mergeArchivedTurns(
    previous,
    [{ id: 62, role: 'assistant', content: '', seq: 62, status: 'streaming' }],
    () => ++nextId
  );
  assert.deepEqual(archived.map((turn) => [turn.role, turn.seq ?? null]), [
    ['user', 59],
    ['assistant', 60],
    ['user', null],
    ['assistant', 62],
  ]);

  // Scope-first SSE: the live assistant row arrives before the optimistic prompt.
  const scopeFirst = insertOptimisticUserTurn([oldUser, oldAssistant, liveScope], optimistic);
  assert.deepEqual(scopeFirst.map((turn) => [turn.role, turn.seq ?? null]), [
    ['user', 59],
    ['assistant', 60],
    ['user', null],
    ['assistant', 62],
  ]);

  // The ask response then numbers the prompt; numeric seq order keeps it above s62.
  const numbered = orderTurns(
    scopeFirst.map((turn) => (turn.id === 3 ? { ...turn, seq: 61 } : turn))
  );
  assert.deepEqual(numbered.map((turn) => [turn.role, turn.seq]), [
    ['user', 59],
    ['assistant', 60],
    ['user', 61],
    ['assistant', 62],
  ]);

  // Hydration/window sync reconciles the same rows and repairs an inverted pair.
  const inverted = [
    oldUser,
    oldAssistant,
    { ...liveScope, id: 9, status: 'complete', content: 'final' },
    { ...optimistic, id: 8, seq: 61, status: 'complete' },
  ];
  const synced = mergeTurnsByIdentity(
    inverted,
    [
      { ...optimistic, id: 1, seq: 61, status: 'complete' },
      { ...liveScope, id: 2, status: 'complete', content: 'final' },
    ],
    () => 99
  );
  assert.deepEqual(synced.map((turn) => [turn.role, turn.seq]), [
    ['user', 59],
    ['assistant', 60],
    ['user', 61],
    ['assistant', 62],
  ]);

  // Multiple turns keep numbered history intact while a new optimistic tail stays last.
  const multiple = orderTurns([
    oldAssistant,
    oldUser,
    { id: 5, role: 'user', content: 'second prompt', seq: 63, status: 'complete' },
    { id: 6, role: 'assistant', content: 'second answer', seq: 64, status: 'complete' },
    optimistic,
  ]);
  assert.deepEqual(multiple.map((turn) => [turn.role, turn.seq ?? null]), [
    ['user', 59],
    ['assistant', 60],
    ['user', 63],
    ['assistant', 64],
    ['user', null],
  ]);

  // Window snapshots normalize order at the channel boundary.
  const snapshot = normalizeAssistantSnapshot({
    scopeKey: 'project-1',
    sessionId: null,
    turns: [oldAssistant, oldUser],
    pending: [],
    busy: false,
    stamp: 1,
  });
  assert.deepEqual(snapshot.turns.map((turn) => turn.seq), [59, 60]);

  // Source assertions: provider and panel use the deterministic order helper.
  const read = (relative) => readFileSync(join(root, relative), 'utf8');
  const provider = read('src/assistant/AssistantProvider.tsx');
  const panel = read('src/assistant/AssistantPanel.tsx');
  const session = read('src/assistant/session.ts');
  const windowSync = read('src/assistant/windowSync.ts');
  assert.match(provider, /insertOptimisticUserTurn\(previous, optimisticUser\)/);
  assert.match(provider, /orderTurns\(\[\s*\.\.\.previous,/);
  assert.match(provider, /return orderTurns\(\[\.\.\.withUser, nextTurn\]\)/);
  assert.match(provider, /setTurns\(orderTurns\(hydrated\.turns\)\)/);
  assert.match(panel, /const orderedTurns = useMemo\(\(\) => orderTurns\(turns\), \[turns\]\)/);
  assert.match(panel, /\{orderedTurns\.map\(\(turn\) => renderTurn\(/);
  assert.match(session, /typeof existing\.seq === 'number' && existing\.seq > seq/);
  assert.ok(!session.includes('typeof existing.seq === \'number\' ? existing.seq > seq : true'));
  assert.match(windowSync, /turns: orderTurns\(turns\)/);
});

test('assistant window snapshot validation rejects malformed turns and accepts a handoff', () => {
  const snapshot = {
    scopeKey: 'project-1',
    sessionId: 'as1',
    turns: [
      {
        id: 1,
        role: 'user',
        content: 'hello',
        seq: 1,
        status: 'complete',
        events: [{ seq: 2, kind: 'StepStarted', callId: null, payload: { step: 1 }, createdAt: '' }],
      },
      {
        id: 2,
        role: 'assistant',
        content: 'working',
        seq: 2,
        status: 'streaming',
        context: {
          fnId: 'fn_a',
          name: 'fn_a',
          sourceIncluded: true,
          sourceTruncated: false,
          callers: 0,
          callees: 1,
          steps: 2,
          included: 1,
        },
        usage: { inputTokens: 1, outputTokens: 2, reasoningTokens: 0, cachedTokens: 0, totalTokens: 3 },
      },
    ],
    pending: [{ id: 'inb_1', seq: 3, delivery: 'queue', text: 'next', createdAt: '' }],
    busy: true,
    stamp: 12,
  };
  assert.equal(ASSISTANT_SYNC_CHANNEL, 'fnscope-assistant-sync');
  assert.deepEqual(normalizeAssistantSnapshot(snapshot), snapshot);
  assert.deepEqual(normalizeAssistantSyncMessage({ type: 'hello' }), { type: 'hello' });
  assert.deepEqual(normalizeAssistantSyncMessage({ type: 'state', state: snapshot }), {
    type: 'state',
    state: snapshot,
  });
  assert.deepEqual(normalizeAssistantSyncMessage({ type: 'state', state: snapshot, reply: true }), {
    type: 'state',
    state: snapshot,
    reply: true,
  });
  assert.equal(normalizeAssistantSnapshot({ ...snapshot, scopeKey: '' }), null);
  assert.equal(normalizeAssistantSnapshot({ ...snapshot, busy: 'yes' }), null);
  assert.equal(normalizeAssistantSnapshot({ ...snapshot, stamp: -1 }), null);
  assert.equal(
    normalizeAssistantSnapshot({
      ...snapshot,
      turns: [{ ...snapshot.turns[0], events: [{ seq: 'bad', kind: 'x', payload: {}, createdAt: '' }] }],
    }),
    null
  );
  assert.equal(
    normalizeAssistantSnapshot({
      ...snapshot,
      pending: [{ id: 'inb_1', seq: 3, delivery: 'later', text: 'next', createdAt: '' }],
    }),
    null
  );
  assert.equal(normalizeAssistantSyncMessage({ type: 'state', state: { ...snapshot, turns: 'bad' } }), null);
  assert.equal(normalizeAssistantSyncMessage({ type: 'unknown' }), null);
});

test('detached panels close natively and terminal keeps the PTY interactive', () => {
  const read = (relative) => readFileSync(join(root, relative), 'utf8');
  const app = read('src/App.tsx');
  const desktop = read('src/platform/desktop.ts');
  const header = read('src/assistant/AssistantHeader.tsx');
  const provider = read('src/assistant/AssistantProvider.tsx');
  const terminal = read('src/terminal/Terminal.tsx');
  const pty = read('src/terminal/PtyTerminal.tsx');
  const sessions = read('src/terminal/useTerminalSessions.ts');
  const state = read('src/state/uiState.ts');
  assert.match(desktop, /export async function closePanelWindow/);
  assert.match(desktop, /windowCommand\('close'\)/);
  assert.match(app, /closePanelWindow/);
  assert.ok((app.match(/void closePanelWindow\(\)/g) ?? []).length >= 4);
  assert.match(app, /PANEL_WINDOW === 'terminal'[\s\S]{0,80}terminalTab: 'pty'/);
  assert.match(app, /onFloat=\{PANEL_WINDOW \? undefined/);
  assert.match(app, /canPopOut=\{!PANEL_WINDOW && canPopOut\}/);
  assert.match(app, /autoFocus=\{PANEL_WINDOW === 'terminal'\}/);
  assert.match(
    app,
    /onMoveToBackground=\{\(\) => \{[\s\S]*?PANEL_WINDOW === 'assistant'[\s\S]*?closePanelWindow/
  );
  assert.match(header, /panelMode === 'docked' \?/);
  assert.equal(header.includes('hidden={panelMode'), false);
  assert.match(terminal, /autoFocus\?: boolean/);
  assert.match(terminal, /window\.addEventListener\('pagehide', onPageHide\)/);
  assert.match(terminal, /event\.key\.toLowerCase\(\) === 'c' && activeRun\.current/);
  assert.match(terminal, /focusOnActivate=\{autoFocus\}/);
  assert.match(terminal, /scopeId: scopeIdRef\.current \?\? undefined/);
  assert.match(terminal, /fetchTerminalScopeCwd\(scopeId\)/);
  assert.ok(!terminal.includes('terminal-suggestions'), 'Cards renders no overlay popup');
  assert.ok(!terminal.includes('role="combobox"'), 'Cards input is a plain terminal-style line');
  assert.match(app, /scopeId=\{boot\.status === 'ready' \? scope\?\.id \?\? null : undefined\}/);
  assert.match(pty, /window\.addEventListener\('focus', onFocus\)/);
  assert.match(sessions, /if \(getUiState\(\)\.terminalTab !== 'pty'\) setUiState\(\{ terminalTab: 'pty' \}\)/);
  assert.match(sessions, /setUiState\(\{ terminalTab: 'pty', terminalSessionId: plan\.sessionId \}\)/);
  assert.match(state, /if \(PANEL_WINDOW\) return; \/\/ Panel windows stay local/);
  assert.match(provider, /mergeTurnsByIdentity\(previous, hydrated\.turns/);
  assert.match(provider, /mergeTurnEvents\(existing\.events, list\)/);
  assert.match(provider, /appendLiveEvent\(/);
  assert.match(provider, /useAssistantWindowSync\(\{/);
  assert.match(provider, /panelWindow: PANEL_WINDOW === 'assistant'/);
});

test('detached panel windows keep one native header with desktop window controls', () => {
  const read = (relative) => readFileSync(join(root, relative), 'utf8');
  const repoFile = (relative) => readFileSync(join(root, '..', relative), 'utf8');
  const app = read('src/App.tsx');
  const desktop = read('src/platform/desktop.ts');
  const mainRs = repoFile('apps/desktop/src-tauri/src/main.rs');
  const permissions = repoFile('apps/desktop/src-tauri/permissions/app.toml');
  const assistantHeader = read('src/assistant/AssistantHeader.tsx');
  const terminal = read('src/terminal/Terminal.tsx');
  const editorHeader = read('src/components/FileEditorHeader.tsx');
  const workbenchHeader = read('src/apiworkbench/WorkbenchHeader.tsx');
  const invokeEmpty = read('src/invoke/InvokeEmpty.tsx');
  const invokeDrawer = read('src/invoke/InvokeDrawer.tsx');
  const schemaInspector = read('src/schemas/SchemaInspector.tsx');
  const draftInspector = read('src/drafts/DraftInspector.tsx');

  assert.equal(panelWindowTitle('inspector', 'Demo App'), 'fnscope \u00b7 Inspector \u00b7 Demo App');
  assert.equal(panelWindowTitle('terminal', ''), 'fnscope \u00b7 Terminal');
  assert.equal(panelWindowTitle('assistant'), 'fnscope \u00b7 Assistant');

  // Panel windows never mount the main shell chrome or a floating frame header.
  assert.match(app, /topBar=\{PANEL_WINDOW \? null : \(/);
  assert.match(app, /sidebar=\{PANEL_WINDOW \? null : \(/);
  assert.match(app, /canvas=\{PANEL_WINDOW \? null : \(/);
  assert.match(app, /provenance=\{PANEL_WINDOW \? null : \(/);
  assert.match(app, /panelWindowTitle\(panelId, scopeLabel\)/);
  assert.match(app, /!PANEL_WINDOW && assistantContent && panels\.assistant\.mode === 'floating'/);
  assert.match(app, /!PANEL_WINDOW && drawerContent && panels\.inspector\.mode === 'floating'/);
  assert.match(app, /!PANEL_WINDOW && terminalContent && panels\.terminal\.mode === 'floating'/);

  // Native windows use the async-safe Tauri webview plugin path so detached
  // content always loads; decorations stay on for OS minimize/maximize/close.
  assert.match(desktop, /plugin:webview\|create_webview_window/);
  assert.equal(desktop.includes("desktopInvoke('create_panel_window'"), false);
  assert.match(desktop, /resizable: true/);
  assert.match(desktop, /focus: true/);
  assert.match(mainRs, /fn create_panel_window\(/);
  assert.match(mainRs, /\.title\(title\)/);
  assert.match(mainRs, /\.decorations\(true\)/);
  assert.match(permissions, /"create_panel_window"/);

  // In-window close buttons are omitted; native OS close owns the window lifecycle.
  assert.match(
    assistantHeader,
    /panelMode === 'docked' \? \(\s*<>[\s\S]*?label="Close assistant"[\s\S]*?<\/>\s*\) : null/
  );
  assert.match(terminal, /!maximized && PANEL_WINDOW !== 'terminal' && !floatingFrame/);
  assert.match(terminal, /PANEL_WINDOW === 'terminal' \|\| floatingFrame \? null : \([\s\S]*?aria-label="Close terminal"[\s\S]*?\)\}/);
  assert.match(editorHeader, /const hideWindowChrome = PANEL_WINDOW === 'inspector' \|\| floatingFrame;/);
  assert.match(editorHeader, /hideWindowChrome \? null : \(\s*<IconButton label="Close file editor"/);
  assert.match(workbenchHeader, /API_WORKSPACE \? null : \(\s*<IconAction label="Close API workbench"/);
  assert.match(invokeEmpty, /const hideWindowChrome = PANEL_WINDOW === 'inspector' \|\| floatingFrame;/);
  assert.match(invokeEmpty, /hideWindowChrome \? null : <IconButton label="Close invoke sandbox"/);
  assert.match(invokeDrawer, /const hideWindowChrome = PANEL_WINDOW === 'inspector' \|\| floatingFrame;/);
  assert.match(invokeDrawer, /hideWindowChrome \? null : <IconButton label="Close invoke sandbox"/);
  assert.match(schemaInspector, /const hideWindowChrome = PANEL_WINDOW === 'inspector' \|\| floatingFrame;/);
  assert.match(schemaInspector, /hideWindowChrome \? null : <IconButton label="Close schema inspector"/);
  assert.match(draftInspector, /const hideWindowChrome = PANEL_WINDOW === 'inspector' \|\| floatingFrame;/);
  assert.match(draftInspector, /hideWindowChrome \? null : <IconButton label="Close draft inspector"/);
});

test('floating detachable panels own one desktop-style header and hide inner window controls', () => {
  const read = (relative) => readFileSync(join(root, relative), 'utf8');
  const frame = read('src/components/DetachablePanel.tsx');
  const chrome = read('src/components/panelWindowChrome.tsx');
  const assistantHeader = read('src/assistant/AssistantHeader.tsx');
  const terminal = read('src/terminal/Terminal.tsx');
  const editorHeader = read('src/components/FileEditorHeader.tsx');
  const invokeEmpty = read('src/invoke/InvokeEmpty.tsx');
  const invokeDrawer = read('src/invoke/InvokeDrawer.tsx');
  const schemaInspector = read('src/schemas/SchemaInspector.tsx');
  const draftInspector = read('src/drafts/DraftInspector.tsx');
  const workbenchHeader = read('src/apiworkbench/WorkbenchHeader.tsx');

  assert.match(chrome, /export function FloatingPanelFrameProvider/);
  assert.match(chrome, /export function useFloatingPanelFrame/);
  assert.match(frame, /import \{ FloatingPanelFrameProvider \} from '\.\/panelWindowChrome'/);
  assert.match(frame, /<FloatingPanelFrameProvider>\{children\}<\/FloatingPanelFrameProvider>/);
  assert.match(frame, /const \[maximized, setMaximized\] = useState\(false\)/);
  assert.match(frame, /function maximizedFrame\(\): PanelBounds/);
  assert.match(frame, /FLOATING_MAXIMIZE_MARGIN = 16/);
  assert.match(frame, /data-maximized=\{maximized \? 'true' : 'false'\}/);
  assert.match(frame, /data-panel-drag/);
  assert.match(frame, /data-panel-dock/);
  assert.match(frame, /data-panel-maximize/);
  assert.match(frame, /data-panel-popout/);
  assert.match(frame, /data-panel-close/);
  assert.match(frame, /data-panel-resize/);
  assert.match(frame, /onClick=\{\(\) => onModeChange\('docked'\)\}/);
  assert.match(frame, /aria-pressed=\{maximized\}/);
  assert.match(frame, /setMaximized\(\(current\) => !current\)/);
  assert.match(frame, /Maximize2/);
  assert.match(frame, /Minimize2/);
  assert.match(frame, /<Minus /);
  assert.match(frame, /onClose/);

  // Child toolbars stay, but their duplicate window-level controls disappear in floating frames.
  assert.match(assistantHeader, /panelMode === 'docked' \?/);
  assert.equal(assistantHeader.includes("panelMode !== 'window'"), false);
  assert.match(terminal, /useFloatingPanelFrame\(\)/);
  assert.match(terminal, /const floatingFrame = useFloatingPanelFrame\(\)/);
  assert.match(terminal, /PANEL_WINDOW === 'terminal' \|\| floatingFrame \? null/);
  assert.match(editorHeader, /useFloatingPanelFrame/);
  assert.match(editorHeader, /onToggleDetach && !hideWindowChrome/);
  assert.match(invokeDrawer, /onToggleExpanded && !hideWindowChrome/);
  assert.match(invokeEmpty, /hideWindowChrome \? null : <IconButton label="Close invoke sandbox"/);
  assert.match(schemaInspector, /hideWindowChrome \? null : <IconButton label="Close schema inspector"/);
  assert.match(draftInspector, /hideWindowChrome \? null : <IconButton label="Close draft inspector"/);

  // Detached native API workbench drops the duplicate brand block but keeps target/theme/tabs.
  assert.match(workbenchHeader, /API_WORKSPACE \? null : \(\s*<div className="flex min-w-0 items-center gap-2\.5" data-workbench-brand>/);
  assert.match(workbenchHeader, /data-base-url/);
  assert.match(workbenchHeader, /data-live-operator-toggle/);
  assert.match(workbenchHeader, /Switch to \$\{nextTheme\} palette/);
});

test('orphaned native panel windows recover to docked without touching live ones', () => {
  const saved = {
    assistant: { mode: 'window', bounds: { x: 10, y: 20, width: 420, height: 600 } },
    terminal: { mode: 'window', bounds: { x: 30, y: 40, width: 700, height: 320 } },
    inspector: { mode: 'floating', bounds: { x: 50, y: 60, width: 480, height: 640 } },
  };
  assert.equal(panelWindowLabel('assistant'), 'fnscope-panel-assistant');
  assert.equal(panelIdFromWindowLabel('fnscope-panel-terminal'), 'terminal');
  assert.equal(panelIdFromWindowLabel('main'), null);

  // Only terminal still has a live native window; assistant must dock back.
  const reconciled = reconcilePanelModes(saved, ['fnscope-panel-terminal']);
  assert.equal(reconciled.changed, true);
  assert.deepEqual(reconciled.recoveredIds, ['assistant']);
  assert.equal(reconciled.panels.assistant.mode, 'docked');
  assert.equal(reconciled.panels.terminal.mode, 'window');
  assert.equal(reconciled.panels.inspector.mode, 'floating');

  // Re-checking with no live windows recovers terminal too.
  const afterCrash = reconcilePanelModes(reconciled.panels, []);
  assert.equal(afterCrash.changed, true);
  assert.deepEqual(afterCrash.recoveredIds, ['terminal']);
  assert.equal(afterCrash.panels.terminal.mode, 'docked');
  assert.equal(afterCrash.panels.inspector.mode, 'floating');
  assert.equal(reconcilePanelModes(afterCrash.panels, []).changed, false);
});

test('provider profile helpers format hosts, mask keys and merge models cleanly', () => {
  assert.ok(PROVIDER_PRESETS.length >= 3);
  assert.equal(providerHostLabel('https://api.openai.com/v1'), 'api.openai.com');
  assert.equal(providerHostLabel('http://127.0.0.1:11434/v1'), '127.0.0.1:11434');
  assert.equal(providerHostLabel(''), 'No endpoint');
  assert.equal(
    profileKeyLabel({ apiKeySet: true, apiKeyHint: '…1234', loopback: false }),
    'Key …1234'
  );
  assert.equal(
    profileKeyLabel({ apiKeySet: false, apiKeyHint: null, loopback: true }),
    'Local · no key'
  );
  assert.equal(
    profileKeyLabel({ apiKeySet: false, apiKeyHint: null, loopback: false }),
    'No key'
  );
  assert.deepEqual(
    mergeProfileModels(['gpt-4o-mini', 'gpt-4o'], [' gpt-4o ', 'o3-mini', '']),
    ['gpt-4o-mini', 'gpt-4o', 'o3-mini']
  );
  const profiles = [
    { id: 'prof_a', name: 'A', baseUrl: 'http://127.0.0.1:11434/v1', apiKeySet: false, apiKeyHint: null, loopback: true, model: 'm1', thinking: '', models: [], active: false },
    { id: 'prof_b', name: 'B', baseUrl: 'https://api.openai.com/v1', apiKeySet: true, apiKeyHint: '…9999', loopback: false, model: 'gpt-4o', thinking: '', models: ['gpt-4o'], active: true },
  ];
  assert.equal(findActiveProfile(profiles, 'prof_a')?.id, 'prof_a');
  assert.equal(findActiveProfile(profiles, '')?.id, 'prof_b');
  assert.equal(findActiveProfile([], ''), null);
});

test('model picker filters, groups, and filters sources by engine', () => {
  const models = [
    {
      id: 'opencode/deepseek-v4.1-flash-free',
      label: 'DeepSeek V4.1 Flash 1214 Free',
      provider: 'OpenCode',
      source: 'opencode',
      free: true,
      vision: false,
      thinking: ['low', 'high', 'max'],
    },
    {
      id: 'opencode/big-pickle',
      label: 'Big Pickle',
      provider: 'OpenCode',
      source: 'opencode',
      free: true,
      vision: false,
      thinking: [],
    },
    {
      id: 'gpt-4o-mini',
      label: 'gpt-4o-mini',
      provider: 'api.openai.com',
      source: 'provider',
      free: false,
      vision: true,
      thinking: ['high', 'low'],
    },
  ];

  assert.equal(modelSourceOf(models[0]), 'opencode');
  assert.equal(modelSourceOf(models[2]), 'provider');
  assert.equal(modelSourceOf(undefined), 'provider');
  assert.equal(isExternalEngine('codex'), true);
  assert.equal(isExternalEngine('opencode'), false);
  assert.equal(isExternalEngine('builtin'), false);

  // OpenCode active: both OpenCode-native and provider models; Built-in: provider only.
  assert.equal(sourceModelsFor(models, 'opencode').length, 3);
  assert.deepEqual(
    sourceModelsFor(models, 'builtin').map((option) => option.id),
    ['gpt-4o-mini']
  );
  assert.deepEqual(sourceModelsFor(models, 'codex'), []);

  assert.deepEqual(
    filterModels(models, 'deepseek').map((option) => option.id),
    ['opencode/deepseek-v4.1-flash-free']
  );
  assert.deepEqual(
    filterModels(models, 'OPENCODE').map((option) => option.id),
    ['opencode/deepseek-v4.1-flash-free', 'opencode/big-pickle']
  );
  assert.equal(filterModels(models, '  ').length, 3);

  const groups = groupModels(models, ['opencode/big-pickle', 'missing', 'opencode/big-pickle']);
  assert.deepEqual(
    groups.map((group) => group.label),
    ['Recent', 'OpenCode', 'api.openai.com']
  );
  assert.deepEqual(
    groups[0].models.map((option) => option.id),
    ['opencode/big-pickle']
  );
  assert.equal(groups[1].models.length, 2);
  assert.equal(modelProviderLabel(models[0]), 'OpenCode');
  assert.equal(modelProviderLabel({ ...models[2], provider: '' }), 'Provider');
});

test('model selection keeps only advertised variants and tracks recent history', () => {
  const option = {
    id: 'opencode/deepseek-v4.1-flash-free',
    label: 'DeepSeek V4.1 Flash 1214 Free',
    provider: 'OpenCode',
    source: 'opencode',
    free: true,
    vision: false,
    thinking: ['low', 'high', 'max'],
  };
  assert.equal(variantLabel('high'), 'High');
  assert.equal(variantLabel(''), 'Default');
  assert.equal(variantLabel('default'), 'Default');
  assert.equal(activeVariantLabel('max'), 'Max');
  assert.equal(modelOptionLabel(option, option.id), 'DeepSeek V4.1 Flash 1214 Free');
  assert.equal(modelOptionLabel(undefined, 'gpt-4o-mini'), 'gpt-4o-mini');
  assert.deepEqual(selectionForModel(option, 'high'), {
    model: option.id,
    thinking: 'high',
    source: 'opencode',
  });
  assert.deepEqual(selectionForModel(option, 'xhigh'), {
    model: option.id,
    thinking: 'default',
    source: 'opencode',
  });
  assert.deepEqual(selectionForModel({ ...option, thinking: [] }, 'high'), {
    model: option.id,
    thinking: 'default',
    source: 'opencode',
  });

  let recent = recordRecentModel([], 'a');
  recent = recordRecentModel(recent, 'b');
  recent = recordRecentModel(recent, 'a');
  assert.deepEqual(recent, ['a', 'b']);
  recent = recordRecentModel(recent, 'c');
  recent = recordRecentModel(recent, 'd');
  recent = recordRecentModel(recent, 'e');
  recent = recordRecentModel(recent, 'f');
  assert.deepEqual(recent, ['f', 'e', 'd', 'c', 'a']);

  const store = new Map();
  const storage = {
    getItem: (key) => (store.has(key) ? store.get(key) : null),
    setItem: (key, value) => store.set(key, value),
  };
  writeRecentModels(['x', 'y'], storage);
  assert.deepEqual(readRecentModels(storage), ['x', 'y']);
  store.set('fnscope.recentModels', 'not-json');
  assert.deepEqual(readRecentModels(storage), []);
});

test('canvas gestures never start from a portal dialog or an interactive card', () => {
  // The Edit draft edge dialog lives on document.body but still bubbles through
  // the React tree; a pointerdown there must not capture the canvas pointer.
  assert.equal(
    canvasGestureFor({ insideCanvas: false, interactive: false, button: 0, space: false }),
    'none'
  );
  assert.equal(
    canvasGestureFor({ insideCanvas: true, interactive: true, button: 0, space: false }),
    'none'
  );
  assert.equal(
    canvasGestureFor({ insideCanvas: true, interactive: false, button: 0, space: false }),
    'marquee'
  );
  assert.equal(
    canvasGestureFor({ insideCanvas: true, interactive: false, button: 1, space: false }),
    'pan'
  );
  assert.equal(
    canvasGestureFor({ insideCanvas: true, interactive: false, button: 0, space: true }),
    'pan'
  );
  assert.equal(
    canvasGestureFor({ insideCanvas: true, interactive: false, button: 2, space: false }),
    'none'
  );
  // The hand tool pans anywhere on the canvas, cards included, but a control
  // (popover, toolbar, zoom) still owns its click.
  assert.equal(
    canvasGestureFor({
      insideCanvas: true,
      interactive: true,
      button: 0,
      space: false,
      tool: 'hand',
    }),
    'pan'
  );
  assert.equal(
    canvasGestureFor({
      insideCanvas: true,
      interactive: true,
      controls: true,
      button: 0,
      space: false,
      tool: 'hand',
    }),
    'none'
  );
  // Space is a spring-loaded hand: it pans over a card too.
  assert.equal(
    canvasGestureFor({ insideCanvas: true, interactive: true, button: 0, space: true }),
    'pan'
  );
  // The select tool keeps the marquee on empty canvas.
  assert.equal(
    canvasGestureFor({
      insideCanvas: true,
      interactive: false,
      button: 0,
      space: false,
      tool: 'select',
    }),
    'marquee'
  );
});

test('goal and skill text import accepts JSON and plain text', () => {
  assert.deepEqual(
    parseGoalText(
      '{"title":"Book rooms","intent":"Let guests reserve rooms","constraints":["no overbooking"]}'
    ),
    {
      title: 'Book rooms',
      intent: 'Let guests reserve rooms',
      constraints: ['no overbooking'],
    }
  );
  assert.deepEqual(parseGoalText('Book rooms\nLet guests reserve rooms\nKeep it local'), {
    title: 'Book rooms',
    intent: 'Let guests reserve rooms\nKeep it local',
    constraints: [],
  });
  assert.equal(parseGoalText('Single line goal').title, 'Single line goal');
  assert.deepEqual(
    parseSkillText(
      '{"name":"Layers","description":"bottom up","instructions":"Plan data first then drafts"}'
    ),
    { name: 'Layers', description: 'bottom up', instructions: 'Plan data first then drafts' }
  );
  assert.deepEqual(parseSkillText('Layers\nSchema first\nThen drafts'), {
    name: 'Layers',
    description: '',
    instructions: 'Schema first\nThen drafts',
  });
});

test('goal, skill and plan payloads normalize plan-by-patch data', () => {
  const list = normalizeGoalList({
    goals: [
      {
        id: 'goal_1',
        title: 'Book rooms',
        intent: 'Reserve rooms for guests',
        constraints: ['no double booking'],
        revision: 3,
      },
    ],
    state: { activeGoalId: 'goal_1', activeSkillId: 'skill_x' },
  });
  assert.equal(list.goals.length, 1);
  assert.equal(list.goals[0].revision, 3);
  assert.deepEqual(list.goals[0].constraints, ['no double booking']);
  assert.equal(list.state.activeSkillId, 'skill_x');

  const detail = normalizeGoalDetail({
    goal: list.goals[0],
    revisions: [
      { id: 'rev_2', revision: 2, title: 'Book rooms', intent: 'Wider', status: 'proposed', author: 'agent' },
    ],
    plans: [
      {
        id: 'plan_1',
        goalId: 'goal_1',
        goalRevision: 1,
        skillId: 'builtin-default',
        title: 'Reservations',
        patches: [
          { id: 'p1', title: 'Schema', schemaIds: ['schema_1'], status: 'done' },
          { id: 'p2', title: 'Draft', draftIds: ['draft_1'], dependsOn: ['p1'] },
        ],
      },
    ],
  });
  assert.equal(detail.revisions[0].status, 'proposed');
  const plan = detail.plans[0];
  assert.equal(plan.patches.length, 2);
  assert.equal(plan.patches[1].status, 'planned');
  assert.deepEqual(planProgress(plan), { done: 1, total: 2 });
  assert.deepEqual(plan.patches[0].goalRefs, []);
  const state = normalizeGoalState({ activeGoalId: 'goal_1', activeSkillId: 'builtin-default', activeStrategyId: 'surgical-change' });
  assert.equal(state.activeStrategyId, 'surgical-change');
  assert.equal(normalizeGoalState({}).activeStrategyId, 'feature-pipeline');
  const detailedAreas = normalizeGoalDetail({
    goal: list.goals[0],
    areas: [{ id: 'goal_area_1', title: 'Rooms', quote: 'Reserve rooms' }],
    plans: [{
      id: 'plan_1', goalId: 'goal_1', goalRevision: 3, title: 'Plan',
      patches: [{
        id: 'p1', title: 'Rooms', status: 'done',
        goalRefs: ['Reserve rooms', { quote: 'Reserve', areaId: 'goal_area_1' }],
      }],
    }],
  });
  assert.equal(detailedAreas.areas.length, 1);
  assert.deepEqual(detailedAreas.plans[0].patches[0].goalRefs, [
    { quote: 'Reserve rooms' },
    { quote: 'Reserve', areaId: 'goal_area_1' },
  ]);
  assert.deepEqual(
    planCoverage(detailedAreas.plans[0], detailedAreas.areas, 3),
    { covered: 1, total: 1, percent: 100, stale: false }
  );
  assert.equal(planCoverage(detailedAreas.plans[0], detailedAreas.areas, 4).stale, true);
  assert.equal(patchStatusLabel('in_progress'), 'in progress');

  const skills = normalizeSkillList({
    skills: [
      { id: 'builtin-default', name: 'fnscope default skill', instructions: 'Schema-by-schema', builtin: true },
      { id: 'skill_x', name: 'Custom', instructions: 'My method' },
    ],
    activeSkillId: 'skill_x',
  });
  assert.equal(skills.skills[0].builtin, true);
  assert.equal(skills.skills[1].builtin, false);
  assert.equal(skillName(skills.skills, 'skill_x'), 'Custom');
  assert.equal(skills.activeSkillId, 'skill_x');

  const older = { ...plan, id: 'plan_old', updatedAt: '2026-01-01T00:00:00Z' };
  const newer = { ...plan, id: 'plan_new', updatedAt: '2026-02-01T00:00:00Z' };
  assert.equal(latestPlan([newer, older])?.id, 'plan_new');
  assert.equal(normalizePlanList({ plans: [newer] }).length, 1);
  assert.equal(plainSummary('# Book rooms\n- Guests can **reserve** a room\n- Staff can mark it ready'), 'Book rooms Guests can reserve a room Staff can mark it ready');
  assert.equal(plainSummary('a'.repeat(20), 10).endsWith('…'), true);
  assert.equal(goalMarkdownBody('# Book rooms\n\nLet guests reserve a room.', 'Book rooms'), 'Let guests reserve a room.');
  assert.equal(goalMarkdownBody('Book rooms\n\nLet guests reserve a room.', 'Book rooms'), 'Let guests reserve a room.');
  assert.equal(goalMarkdownBody('Let guests reserve a room.', 'Book rooms'), 'Let guests reserve a room.');
  assert.equal(goalMarkdownBody('## Other heading\nBody', 'Book rooms'), '## Other heading\nBody');
});

test('goal review helpers locate GOAL.md and build pending revision previews', () => {
  assert.equal(isGoalFilePath('.agents/goals/GOAL.md'), true);
  assert.equal(isGoalFilePath(['.agents', 'goals', 'GOAL.md'].join(String.fromCharCode(92))), true);
  assert.equal(isGoalFilePath('./.agents/goals/GOAL.md'), true);
  assert.equal(isGoalFilePath('src/goal.md'), false);
  const revisions = [
    { id: 'rev_1', goalId: 'goal_1', revision: 1, title: 'Book rooms', intent: 'Let guests reserve rooms', constraints: [], status: 'approved', author: 'user', note: '', createdAt: '' },
    { id: 'rev_2', goalId: 'goal_1', revision: 2, title: 'Book rooms', intent: '## Scope\nLet guests reserve and pay', constraints: ['No overbooking'], status: 'proposed', author: 'agent', note: 'reformat', createdAt: '' },
    { id: 'rev_3', goalId: 'goal_1', revision: 3, title: 'Book rooms', intent: 'Rejected', constraints: [], status: 'rejected', author: 'agent', note: '', createdAt: '' },
  ];
  const pending = pendingGoalRevisions(revisions);
  assert.deepEqual(pending.map((row) => row.revision), [2]);
  const markdown = goalRevisionMarkdown(pending[0]);
  assert.match(markdown, /^# Book rooms\n/);
  assert.match(markdown, /## Scope/);
  assert.match(markdown, /## Constraints\n- No overbooking/);
});

test('GOAL.md inspector surfaces pending revision approval and reject controls', () => {
  const read = (relative) => readFileSync(join(root, relative), 'utf8');
  const inspector = read('src/goals/GoalInspector.tsx');
  const surface = read('src/files/FileEditorSurface.tsx');
  assert.match(inspector, /data-goal-inspector/);
  assert.match(inspector, /data-goal-approve=/);
  assert.match(inspector, /data-goal-reject=/);
  assert.match(inspector, /approveGoalRevision/);
  assert.match(inspector, /rejectGoalRevision/);
  assert.match(inspector, /pendingGoalRevisions/);
  assert.match(inspector, /goalRevisionMarkdown/);
  assert.match(inspector, /dirty/);
  assert.match(surface, /GoalInspector/);
  assert.match(surface, /isGoalFilePath\(openFile\)/);
});

test('type labels resolve to schemas or drafts through wrappers and unions', () => {
  const schemas = [
    { id: 'schema_reservation', name: 'reservation' },
    { id: 'schema_guest', name: 'GuestProfile' },
    { id: 'schema_room', name: 'room' },
  ];
  const drafts = [{ id: 'draft_check', name: 'checkAvailability' }];
  assert.equal(typeKey('create reservation'), 'createreservation');
  assert.deepEqual(typeCandidates('Promise<reservation[] | null>'), ['reservation', 'null']);
  assert.deepEqual(resolveTypeLink('reservation', schemas, drafts), {
    kind: 'schema',
    id: 'schema_reservation',
    label: 'reservation',
  });
  assert.equal(resolveTypeLink('reservation[]', schemas)?.id, 'schema_reservation');
  assert.equal(resolveTypeLink('Array<Promise<reservation>>', schemas)?.id, 'schema_reservation');
  assert.equal(resolveTypeLink('reservation | null', schemas)?.id, 'schema_reservation');
  assert.equal(resolveTypeLink('guest profile', schemas)?.id, 'schema_guest');
  assert.equal(resolveTypeLink('check availability', schemas, drafts)?.kind, 'draft');
  assert.equal(resolveTypeLink('checkAvailability[]', [], drafts)?.id, 'draft_check');
  assert.equal(resolveTypeLink('string', schemas, drafts), null);
  assert.equal(resolveTypeLink('{ roomId: string }', schemas, drafts), null);
  // Exact id match beats fuzzy name matching.
  assert.equal(
    resolveTypeLink('schema_room', [{ id: 'schema_room', name: 'Other' }, { id: 'x', name: 'schema_room' }])?.id,
    'schema_room'
  );
});

test('change feed merges graph events with ledger rows, labels badges and rolls up files', () => {
  const event = {
    revision: 12,
    source: 'watcher',
    changedPaths: ['src/orders.ts', 'src/cart.ts'],
    addedFnIds: ['fn_new'],
    modifiedFnIds: ['fn_mod'],
    removedFnIds: ['fn_gone'],
    movedFnIds: ['fn_moved'],
    formattedFnIds: ['fn_fmt'],
  };
  const marks = changeMarksFromEvent(event);
  assert.equal(marks.size, 5);
  const modified = marks.get('fn_mod');
  assert.equal(modified.kind, 'modified');
  assert.equal(modified.revision, 12);
  assert.equal(modified.source, 'watcher');
  assert.equal(modified.justUpdated, false);
  assert.deepEqual(modified.changedStepIds, []);

  const ledgerRow = {
    id: 'chg_1',
    eventId: 'evt_1',
    revision: 12,
    functionId: 'fn_mod',
    functionName: 'applyDiscount',
    filePath: 'src/orders.ts',
    changeKind: 'modified',
    addedLines: 18,
    removedLines: 2,
    diffText: '@@ -1 +1 @@',
    changedStepIds: ['step_2'],
    createdAt: '2026-12-19T10:00:00Z',
  };
  const row = changeMarkFromRow(ledgerRow);
  assert.equal(row.kind, 'modified');
  assert.equal(row.addedLines, 18);
  assert.deepEqual(row.changedStepIds, ['step_2']);

  const parsed = parseGraphChanged(
    JSON.stringify({
      revision: 4,
      source: 'editor',
      changed_paths: ['README.md'],
      added_fn_ids: ['fn_new'],
    })
  );
  assert.equal(parsed.changedPaths[0], 'README.md');
  assert.deepEqual(parsed.addedFnIds, ['fn_new']);
  assert.equal(parseGraphChanged('{bad json'), null);
  const ledgerMarks = marksFromChanges({
    events: [{ id: 'evt_1', source: 'agent' }],
    changes: [ledgerRow],
  });
  assert.equal(ledgerMarks.get('fn_mod').source, 'agent');

  // A fresh event pulses; a later ledger row fills lines/diff without losing it.
  const merged = mergeChangeMarks(marks, new Map([['fn_mod', row]]), true);
  assert.equal(merged.get('fn_mod').justUpdated, true);
  assert.equal(merged.get('fn_mod').addedLines, 18);
  assert.equal(merged.get('fn_mod').source, 'watcher');
  const refreshed = mergeChangeMarks(merged, new Map([['fn_mod', row]]), false);
  assert.equal(refreshed.get('fn_mod').justUpdated, true);
  assert.equal(refreshed.get('fn_mod').diffText, '@@ -1 +1 @@');
  // Marks outside the incoming batch survive, and the pulse can be cleared.
  assert.equal(refreshed.has('fn_new'), true);
  assert.equal(clearJustUpdated(refreshed).get('fn_mod').justUpdated, false);
  // An unknown ledger kind still yields a renderable mark.
  assert.equal(
    changeMarkFromRow({ ...row, changeKind: 'renamed' }).kind,
    'modified'
  );

  assert.equal(changeBadgeLabel(marks.get('fn_new')), 'New');
  assert.equal(changeBadgeLabel(merged.get('fn_mod')), 'Updated +18/-2');
  assert.equal(changeBadgeLabel({ ...row, addedLines: 0 }), 'Updated -2');
  assert.equal(changeBadgeLabel({ ...row, removedLines: 0 }), 'Updated +18');
  assert.equal(changeBadgeLabel({ ...row, addedLines: 0, removedLines: 0 }), 'Updated');
  assert.equal(changeBadgeLabel(marks.get('fn_moved')), 'Moved');
  assert.equal(changeBadgeLabel(marks.get('fn_fmt')), 'Formatted');
  assert.equal(changeBadgeLabel(marks.get('fn_gone')), 'Removed');

  assert.equal(changeBadgeTone(marks.get('fn_new')), 'ok');
  assert.equal(changeBadgeTone(marks.get('fn_mod')), 'accent');
  assert.equal(changeBadgeTone(marks.get('fn_moved')), 'accent');
  assert.equal(changeBadgeTone(marks.get('fn_fmt')), 'neutral');
  assert.equal(changeBadgeTone(marks.get('fn_gone')), 'neutral');

  assert.equal(changeSourceLabel('watcher'), 'File watcher');
  assert.equal(changeSourceLabel('agent'), 'Agent');
  assert.equal(changeSourceLabel('tool'), 'Tool');
  assert.equal(changeSourceLabel('shell'), 'Shell');
  assert.equal(changeSourceLabel('manual'), 'Manual');
  assert.equal(changeSourceLabel('custom'), 'custom');

  const rollup = fileChangeRollup(
    merged,
    new Map([
      ['fn_new', 'src/orders.ts'],
      ['fn_mod', 'src/orders.ts'],
      ['fn_fmt', 'src/cart.ts'],
      ['fn_moved', 'src/cart.ts'],
    ])
  );
  assert.deepEqual(rollup.get('src/orders.ts'), {
    added: 1,
    modified: 1,
    removed: 0,
    moved: 0,
    formatted: 0,
  });
  assert.deepEqual(rollup.get('src/cart.ts'), {
    added: 0,
    modified: 0,
    removed: 0,
    moved: 1,
    formatted: 1,
  });
  // A removed function is no longer in the graph, so its file is unknown.
  assert.deepEqual(rollup.get('unknown'), {
    added: 0,
    modified: 0,
    removed: 1,
    moved: 0,
    formatted: 0,
  });
});

test('the session viewer derives breadcrumbs, siblings, read-only and labels', () => {
  /** Minimal real-shaped session row; tests override only the fields under test. */
  const row = (overrides) => ({
    id: 'fs_main',
    projectScopeId: 'project-1',
    sessionKind: 'main',
    parentSessionId: null,
    parentActionId: null,
    ownerKey: null,
    engineId: 'opencode',
    externalSessionId: null,
    eventScopeId: 's4',
    label: 'Execution Scope',
    interactionMode: 'interactive',
    model: null,
    thinking: null,
    status: 'running',
    createdAt: '',
    updatedAt: '',
    ...overrides,
  });
  const rows = [
    row({}),
    row({
      id: 'fs_child_a',
      sessionKind: 'subagent',
      parentSessionId: 'fs_main',
      label: 'Scout',
      interactionMode: 'read_only',
      status: 'completed',
    }),
    row({
      id: 'fs_child_b',
      sessionKind: 'subagent',
      parentSessionId: 'fs_main',
      label: '',
    }),
    row({
      id: 'fs_watch',
      sessionKind: 'watcher',
      parentSessionId: null,
      ownerKey: 'watcher:w1',
      label: 'Nightly watcher',
    }),
  ];

  assert.equal(sessionBreadcrumb(rows, 'fs_main'), 'Orchestrator');
  assert.equal(sessionBreadcrumb(rows, 'fs_child_a'), 'Orchestrator \u203a Sub-agent: Scout');
  // An empty label falls back to the stable id.
  assert.equal(sessionBreadcrumb(rows, 'fs_child_b'), 'Orchestrator \u203a Sub-agent: fs_child_b');
  assert.equal(sessionBreadcrumb(rows, 'fs_watch'), 'Orchestrator \u203a Watcher: Nightly watcher');
  assert.equal(sessionBreadcrumb(rows, 'missing'), 'Orchestrator');

  // Same parent first; a parentless selection sees every non-main row.
  assert.deepEqual(
    sessionSiblings(rows, 'fs_child_a').map((entry) => entry.id),
    ['fs_child_b']
  );
  assert.deepEqual(
    sessionSiblings(rows, 'fs_watch').map((entry) => entry.id),
    ['fs_child_a', 'fs_child_b']
  );

  assert.equal(sessionIsReadOnly(rows[1]), true);
  assert.equal(sessionIsReadOnly(rows[0]), false);
  assert.equal(sessionIsReadOnly(undefined), false);

  assert.equal(sessionWatcherId(rows[3]), 'w1');
  assert.equal(sessionWatcherId(rows[0]), null);
  assert.equal(sessionWatcherId(undefined), null);
  assert.equal(
    sessionWatcherId(row({ sessionKind: 'watcher', ownerKey: ' Watcher: w2 ' })),
    'w2'
  );
  assert.equal(sessionWatcherId(row({ sessionKind: 'watcher', ownerKey: 'watcher:' })), null);

  assert.equal(sessionIsTerminal('completed'), true);
  assert.equal(sessionIsTerminal('failed'), true);
  assert.equal(sessionIsTerminal('cancelled'), true);
  assert.equal(sessionIsTerminal('running'), false);
  assert.equal(sessionIsTerminal('idle'), false);

  assert.equal(sessionKindLabel('main'), 'Orchestrator');
  assert.equal(sessionKindLabel('subagent'), 'Sub-agent');
  assert.equal(sessionKindLabel('watcher'), 'Watcher');
  assert.equal(sessionStatusLabel('running'), 'Running');
  assert.equal(sessionStatusLabel('idle'), 'Idle');
  assert.equal(sessionStatusLabel('completed'), 'Completed');
  assert.equal(sessionStatusLabel('failed'), 'Failed');
  assert.equal(sessionStatusLabel('cancelled'), 'Cancelled');
  assert.equal(sessionStatusLabel('suspended'), 'Suspended');
  assert.equal(sessionStatusLabel('paused'), 'paused');
  assert.ok(IDLE_POLL_MS >= 10000, 'idle surfaces back off instead of polling every second');
  assert.ok(LIVE_POLL_MS <= 2000, 'live countdowns and turns stay responsive');
  assert.equal(pollIntervalMs(false), IDLE_POLL_MS);
  assert.equal(pollIntervalMs(true), LIVE_POLL_MS);
  assert.equal(isActiveSessionStatus('running'), true);
  assert.equal(isActiveSessionStatus('queued'), true);
  assert.equal(isActiveSessionStatus('suspended'), false);
  assert.equal(isActiveSessionStatus('completed'), false);
});

test('watcher helpers label verdicts, summarize findings and stage prompts', () => {
  assert.equal(watcherVerdictLabel('continue'), 'Continue');
  assert.equal(watcherVerdictLabel('nudge'), 'Nudge');
  assert.equal(watcherVerdictLabel('halt'), 'Halt');
  assert.equal(watcherVerdictLabel('complete'), 'Complete');

  assert.equal(watcherVerdictTone('continue'), 'neutral');
  assert.equal(watcherVerdictTone('nudge'), 'accent');
  assert.equal(watcherVerdictTone('halt'), 'err');
  assert.equal(watcherVerdictTone('complete'), 'ok');

  assert.equal(watcherModeLabel('nudge'), 'Nudge');
  assert.equal(watcherModeLabel('auto_continue'), 'Auto-continue');
  assert.equal(watcherModeLabel('audit_only'), 'Audit only');

  const findings = [
    { key: 'a', severity: 'info', title: 'Notice', detail: 'note' },
    { key: 'b', severity: 'error', title: 'Dangling relation', detail: 'Order -> Missing' },
    { key: 'c', severity: 'warn', title: 'Empty schema', detail: 'Wallet has no fields' },
    { key: 'd', severity: 'error', title: 'Unknown target', detail: 'draft edge' },
  ];
  assert.deepEqual(findingSummary(findings), { errors: 2, warnings: 1, infos: 1 });
  assert.deepEqual(findingSummary([]), { errors: 0, warnings: 0, infos: 0 });

  // Only a watcher-authored next prompt is stageable; halt without nextPrompt stays put.
  const haltRun = {
    ok: true,
    verdict: 'halt',
    rationale: 'Two blocking issues',
    findings,
  };
  assert.equal(canStageWatcherRun(haltRun), false);
  assert.equal(stagedWatcherPrompt(haltRun), '');
  assert.equal(canStageWatcherRun(undefined), false);
  assert.equal(
    canStageWatcherRun({
      ok: true,
      verdict: 'complete',
      rationale: 'done',
      nextPrompt: '  should not stage  ',
      findings: [],
    }),
    false,
    'complete never stages even if a prompt slipped through'
  );
  const nudgeRun = {
    ok: true,
    verdict: 'nudge',
    rationale: 'Tighten the relation',
    nextPrompt: '  Fix the dangling relation first  ',
    findings: [],
  };
  assert.equal(canStageWatcherRun(nudgeRun), true);
  assert.equal(stagedWatcherPrompt(nudgeRun), 'Fix the dangling relation first');
  assert.equal(
    canStageWatcherRun({
      ok: true,
      verdict: 'continue',
      rationale: 'goal still open',
      nextPrompt: '   ',
      findings: [],
    }),
    false
  );

  const scopeFindings = [
    {
      watcherId: 'w1',
      key: 'k1',
      severity: 'error',
      title: 'Open error',
      detail: 'fix me',
      createdAt: '2026-12-25T00:00:00Z',
    },
    {
      watcherId: 'w2',
      key: 'k2',
      severity: 'warn',
      title: 'Other watcher',
      detail: '',
      createdAt: '2026-12-25T00:00:00Z',
    },
    {
      watcherId: ' ',
      key: 'k3',
      severity: 'info',
      title: 'Dropped',
      detail: '',
      createdAt: '',
    },
  ];
  const grouped = groupFindingsByWatcher(scopeFindings);
  assert.deepEqual(Object.keys(grouped).sort(), ['w1', 'w2']);
  assert.deepEqual(grouped.w1, [
    { key: 'k1', severity: 'error', title: 'Open error', detail: 'fix me' },
  ]);
  const stored = grouped.w1;
  assert.deepEqual(watcherDisplayFindings(undefined, stored), stored);
  assert.deepEqual(watcherDisplayFindings(undefined, undefined), []);
  assert.deepEqual(watcherDisplayFindings(haltRun, stored), findings);

  // The default allowlist is the canonical 20 read-only tools; mutating tools stay out.
  assert.equal(READ_ONLY_WATCHER_TOOLS.length, 20);
  assert.ok(READ_ONLY_WATCHER_TOOLS.includes('strategy.list'));
  assert.ok(READ_ONLY_WATCHER_TOOLS.includes('strategy.get'));
  assert.equal(READ_ONLY_WATCHER_TOOLS.includes('strategy.select'), false);
  assert.ok(READ_ONLY_WATCHER_TOOLS.includes('workspace.read_file'));
  assert.ok(READ_ONLY_WATCHER_TOOLS.includes('workspace.list_dir'));
  assert.equal(READ_ONLY_WATCHER_TOOLS.includes('workspace.listDir'), false);
  assert.ok(READ_ONLY_WATCHER_TOOLS.includes('blueprint.checkBlueprint'));
  assert.ok(READ_ONLY_WATCHER_TOOLS.includes('annotation.list'));
  assert.equal(READ_ONLY_WATCHER_TOOLS.includes('change.list'), false);
  assert.equal(READ_ONLY_WATCHER_TOOLS.includes('type.list'), false);
  assert.equal(new Set(READ_ONLY_WATCHER_TOOLS).size, READ_ONLY_WATCHER_TOOLS.length);
  assert.ok(MUTATING_WATCHER_TOOLS.includes('workspace.write_file'));
  assert.ok(MUTATING_WATCHER_TOOLS.includes('terminal.run'));
  assert.ok(MUTATING_WATCHER_TOOLS.includes('terminal.send'));
  assert.ok(MUTATING_WATCHER_TOOLS.includes('terminal.close'));
  assert.ok(MUTATING_WATCHER_TOOLS.includes('flow.run'));
  assert.ok(MUTATING_WATCHER_TOOLS.includes('task'));
  for (const tool of MUTATING_WATCHER_TOOLS) {
    assert.equal(
      READ_ONLY_WATCHER_TOOLS.includes(tool),
      false,
      `${tool} must not be in the read-only default`
    );
  }

  const parsedVerdict = parseWatcherVerdictMessage(
    JSON.stringify({
      verdict: 'nudge',
      rationale: 'Tighten the relation',
      nextPrompt: 'Fix the dangling relation first',
      findings: [
        { key: 'k1', severity: 'warning', title: 'Dangling relation', detail: 'Order -> Missing' },
        { severity: 'high', title: 'Blocking edge', detail: 'Unknown target' },
        { title: '' },
      ],
    })
  );
  assert.deepEqual(parsedVerdict, {
    verdict: 'nudge',
    rationale: 'Tighten the relation',
    nextPrompt: 'Fix the dangling relation first',
    findings: [
      { key: 'k1', severity: 'warn', title: 'Dangling relation', detail: 'Order -> Missing' },
      { key: 'llm-Blocking edge', severity: 'error', title: 'Blocking edge', detail: 'Unknown target' },
    ],
  });
  assert.equal(
    parseWatcherVerdictMessage(
      `Review complete.\n\`\`\`json\n{"verdict":"continue","rationale":"Still work"}\n\`\`\``
    )?.verdict,
    'continue'
  );
  assert.equal(
    parseWatcherVerdictMessage('Verdict: {"verdict":"halt","rationale":"Blocked"} done')?.verdict,
    'halt'
  );
  assert.equal(
    parseWatcherVerdictMessage('{"verdict":"complete","rationale":"Done","nextPrompt":"skip"}')
      ?.nextPrompt,
    ''
  );
  assert.equal(parseWatcherVerdictMessage('Everything looks fine, keep going!'), null);
  assert.equal(parseWatcherVerdictMessage('{"verdict":"unknown"}'), null);
  assert.equal(parseWatcherVerdictMessage('{"foo":"bar"}'), null);
});

test('watcher countdown, stop and origin helpers drive the presence strip', () => {
  assert.equal(watcherOriginId('watcher:wat_auto'), 'wat_auto');
  assert.equal(watcherOriginId('watcher: wat_auto '), 'wat_auto');
  assert.equal(watcherOriginId('Watcher:W1'), 'W1');
  assert.equal(watcherOriginId('watcher:'), null);
  assert.equal(watcherOriginId('human'), null);
  assert.equal(watcherOriginId(undefined), null);

  assert.equal(
    watcherOriginLabel('watcher:wat_auto', { wat_auto: ' Nightly ' }),
    'Watcher \u00b7 Nightly'
  );
  assert.equal(watcherOriginLabel('watcher:wat_auto', {}), 'Watcher wat_auto');
  assert.equal(watcherOriginLabel('watcher:wat_auto', { wat_auto: '   ' }), 'Watcher wat_auto');
  assert.equal(watcherOriginLabel(undefined), null);

  assert.equal(countdownClock(0), '0:00');
  assert.equal(countdownClock(5), '0:05');
  assert.equal(countdownClock(65), '1:05');
  assert.equal(countdownClock(0.2), '0:01');
  assert.equal(countdownClock(-5), '0:00');
  assert.equal(countdownClock(Number.NaN), '0:00');

  assert.equal(watcherCountdownPercent({ remainingSeconds: 15, totalSeconds: 30 }), 50);
  assert.equal(watcherCountdownPercent({ remainingSeconds: 60, totalSeconds: 30 }), 100);
  assert.equal(watcherCountdownPercent({ remainingSeconds: 0, totalSeconds: 30 }), 0);
  assert.equal(watcherCountdownPercent({ remainingSeconds: 5, totalSeconds: 0 }), 0);

  assert.equal(watcherStopLabel('halt'), 'Halted');
  assert.equal(watcherStopLabel('activity'), 'Paused by activity');
  assert.equal(watcherStopLabel('paused'), 'Paused');
  assert.equal(watcherStopLabel('cancelled'), 'Cancelled');
  assert.equal(watcherStopLabel('take_over'), 'Taken over');
  assert.equal(watcherStopLabel('human'), 'Human turn');
  assert.equal(watcherStopLabel('turn_limit'), 'Turn limit');
  assert.equal(watcherStopLabel('dispatch_failed'), 'Dispatch failed');
  assert.equal(watcherStopLabel('disabled'), 'Disabled');
  assert.equal(watcherStopLabel('deduped'), 'Deduped');
  assert.equal(watcherStopLabel('satisfied'), 'Already done');
  assert.equal(watcherStopLabel('stale'), 'Stale');
  assert.equal(watcherStopLabel('superseded'), 'Superseded');
  assert.equal(watcherStopLabel('claim_lost'), 'Claim lost');
  assert.equal(watcherStopLabel('expired'), 'Expired');
  assert.equal(watcherStopLabel('mystery'), 'Stopped');

  assert.equal(watcherStopTone('halt'), 'err');
  assert.equal(watcherStopTone('dispatch_failed'), 'err');
  assert.equal(watcherStopTone('turn_limit'), 'err');
  assert.equal(watcherStopTone('claim_lost'), 'err');
  assert.equal(watcherStopTone('activity'), 'warn');
  assert.equal(watcherStopTone('cancelled'), 'warn');
  assert.equal(watcherStopTone('deduped'), 'warn');
  assert.equal(watcherStopTone('stale'), 'warn');
  assert.equal(watcherStopTone('satisfied'), 'warn');

  const idle = watcherStickerSummary([{ enabled: true }, { enabled: false }]);
  assert.equal(idle.total, 2);
  assert.equal(idle.enabled, 1);
  assert.equal(idle.tone, 'ok');
  assert.equal(idle.active, false);
  assert.equal(idle.alert, false);
  const running = watcherStickerSummary([
    { enabled: true, countdown: { watcherId: 'w1', state: 'running', remainingSeconds: 5 } },
  ]);
  assert.equal(running.tone, 'active');
  assert.equal(running.active, true);
  const halted = watcherStickerSummary([
    { enabled: true, stop: { reason: 'halt', message: 'failed', at: '' } },
  ]);
  assert.equal(halted.tone, 'err');
  assert.equal(halted.alert, true);
  const warned = watcherStickerSummary([
    { enabled: true, stop: { reason: 'cancelled', message: 'stopped', at: '' } },
  ]);
  assert.equal(warned.tone, 'ok');
  assert.equal(warned.alert, false);
  const paused = watcherStickerSummary([
    { enabled: true, countdown: { watcherId: 'w1', state: 'paused', remainingSeconds: 5 } },
  ]);
  assert.equal(paused.tone, 'warn');
  assert.equal(paused.running, false);
  assert.equal(paused.paused, true);
  assert.equal(paused.active, false);
  const pausedAlert = watcherStickerSummary([
    { enabled: true, countdown: { watcherId: 'w1', state: 'paused', remainingSeconds: 5 } },
    { enabled: true, stop: { reason: 'halt', message: 'failed', at: '' } },
  ]);
  assert.equal(pausedAlert.tone, 'err');
  assert.equal(pausedAlert.alert, true);
  assert.equal(watcherStickerSummary([]).tone, 'idle');

  assert.equal(
    watcherRunNotice('Auditor', {
      ok: true,
      verdict: 'nudge',
      rationale: 'One warning worth a look.',
      findings: [],
    }),
    'Ran Auditor: Nudge \u2014 One warning worth a look.'
  );
  const failed = watcherRunNotice('Auditor', {
    ok: true,
    verdict: 'halt',
    rationale: "Watcher turn ended with `error`; halted for safety.",
    findings: [
      {
        key: 'failure',
        severity: 'error',
        title: 'Watcher turn did not finish cleanly',
        detail: 'All models exhausted: 1 route checked (1 rate-limited or on cooldown).',
      },
    ],
  });
  assert.ok(failed.includes('Watcher turn ended with `error`'));
  assert.ok(failed.includes('All models exhausted'));
  const alreadyExplained = watcherRunNotice('Auditor', {
    ok: true,
    verdict: 'halt',
    rationale: 'Provider said All models exhausted',
    findings: [
      { key: 'failure', severity: 'error', title: 'x', detail: 'All models exhausted' },
    ],
  });
  assert.equal(alreadyExplained, 'Ran Auditor: Halt \u2014 Provider said All models exhausted.');
});

test('watcher API drops malformed rows and keeps scope routes', async () => {
  const original = globalThis.fetch;
  const calls = [];
  const bodies = [];
  const payloads = [
    {
      watchers: [
        {
          id: 'w1',
          name: 'Auditor',
          enabled: true,
          engineId: 'builtin',
          mode: 'audit_only',
          allowedTools: [' goal.list ', 'goal.list', 3],
          countdownSeconds: 20,
          presenceAware: true,
          maxConsecutiveTurns: 2,
          instructions: 'audit',
          sessionPolicy: 'persistent',
          createdAt: '',
          updatedAt: '',
        },
        { id: '', name: 'broken' },
        'junk',
      ],
    },
    {
      watchers: [
        {
          profile: { id: 'w1', name: 'Auditor' },
          enabled: true,
          consecutiveTurns: 2,
          lastFinding: ' Empty schema ',
          countdown: {
            watcherId: 'w1',
            state: 'paused',
            remainingSeconds: 9,
            totalSeconds: 20,
            prompt: ' Keep going ',
          },
          stop: {
            reason: 'activity',
            message: ' Countdown paused: human activity. ',
            at: '2026-12-25T00:00:00Z',
          },
        },
        {
          profile: { id: 'w2', name: 'Malformed countdown' },
          enabled: false,
          countdown: { watcherId: 'w2', state: 'running', remainingSeconds: 1, totalSeconds: 10, prompt: '  ' },
          stop: { reason: ' ', message: 'missing reason' },
        },
        { profile: null, enabled: true },
      ],
    },
    {
      ok: true,
      verdict: 'weird',
      rationale: 'raw text',
      findings: [
        { key: 'k1', severity: 'fatal', title: 'T', detail: 'd' },
        { key: '', title: 'drop' },
      ],
    },
    {
      findings: [
        {
          watcherId: 'w1',
          key: 'k1',
          severity: 'error',
          title: 'Persisted finding',
          detail: 'still open',
          createdAt: '2026-12-25T00:00:00Z',
        },
        { watcherId: '', key: 'drop-no-watcher', severity: 'info', title: 'Drop' },
        { watcherId: 'w1', key: '', severity: 'info', title: 'Drop no key' },
      ],
    },
    { ok: true, paused: 2 },
    {
      ok: true,
      countdown: {
        watcherId: 'w1',
        state: 'paused',
        remainingSeconds: 9,
        totalSeconds: 20,
        prompt: 'Keep going',
      },
    },
    { ok: true, prompt: ' Keep going ' },
    {
      session: {
        id: 'as1',
        scopeId: 'project-1',
        createdAt: '',
        updatedAt: '',
        compactionMode: 'deterministic',
        tokenCeiling: 200000,
        focusSeq: 0,
        cultureNotes: '',
      },
      messages: [
        {
          id: 'am1',
          seq: 1,
          ref: 'm1',
          role: 'user',
          content: 'Keep going',
          status: 'complete',
          origin: ' watcher:w1 ',
          createdAt: '',
        },
        {
          id: 'am2',
          seq: 2,
          ref: 'm2',
          role: 'assistant',
          content: 'Auto continued.',
          status: 'complete',
          createdAt: '',
        },
      ],
    },
  ];
  globalThis.fetch = async (url, init) => {
    calls.push([String(url), init?.method ?? 'GET']);
    bodies.push(init?.body ? JSON.parse(String(init.body)) : undefined);
    const next = payloads.shift();
    return new Response(JSON.stringify(next), {
      status: 200,
      headers: { 'content-type': 'application/json' },
    });
  };
  try {
    const profiles = await fetchWatcherProfiles();
    assert.equal(profiles.length, 1);
    assert.equal(profiles[0].name, 'Auditor');
    assert.deepEqual(profiles[0].allowedTools, ['goal.list']);
    assert.equal(profiles[0].mode, 'audit_only');

    const rows = await fetchScopeWatchers({ id: 'project-1', compatibility: false });
    assert.equal(rows.length, 2);
    assert.equal(rows[0].profile.id, 'w1');
    assert.equal(rows[0].lastFinding, 'Empty schema');
    assert.equal(rows[0].consecutiveTurns, 2);
    assert.deepEqual(rows[0].countdown, {
      watcherId: 'w1',
      state: 'paused',
      remainingSeconds: 9,
      totalSeconds: 20,
      prompt: ' Keep going ',
    });
    assert.deepEqual(rows[0].stop, {
      reason: 'activity',
      message: 'Countdown paused: human activity.',
      at: '2026-12-25T00:00:00Z',
    });
    assert.equal(rows[1].profile.id, 'w2');
    assert.equal(rows[1].countdown, undefined, 'a prompt-less countdown is dropped');
    assert.equal(rows[1].stop, undefined, 'a reason-less stop notice is dropped');

    const run = await runScopeWatcher({ id: 'project-1', compatibility: false }, 'w1');
    assert.equal(run.verdict, 'halt', 'a malformed verdict falls back to halt');
    assert.equal(run.rationale, 'raw text');
    assert.deepEqual(
      run.findings.map((finding) => [finding.key, finding.severity]),
      [['k1', 'info']]
    );

    const findings = await fetchScopeFindings({ id: 'project-1', compatibility: false });
    assert.equal(findings.length, 1);
    assert.equal(findings[0].watcherId, 'w1');
    assert.equal(findings[0].key, 'k1');
    assert.equal(findings[0].severity, 'error');
    assert.equal(findings[0].title, 'Persisted finding');
    assert.equal(findings[0].createdAt, '2026-12-25T00:00:00Z');

    const paused = await postAssistantActivity(
      { id: 'project-1', compatibility: false },
      'typing'
    );
    assert.equal(paused, 2);
    const controlled = await controlScopeWatcherCountdown(
      { id: 'project-1', compatibility: false },
      'w1',
      'pause'
    );
    assert.equal(controlled.ok, true);
    assert.equal(controlled.countdown.state, 'paused');
    assert.equal(controlled.prompt, undefined);
    const taken = await controlScopeWatcherCountdown(
      { id: 'project-1', compatibility: false },
      'w1',
      'take_over'
    );
    assert.equal(taken.ok, true);
    assert.equal(taken.prompt, 'Keep going');
    assert.equal(taken.countdown, undefined);

    const session = await fetchAssistantSession({ id: 'project-1', compatibility: false });
    assert.equal(session.messages[0].origin, 'watcher:w1');
    assert.equal(session.messages[1].origin, undefined);

    assert.deepEqual(calls, [
      ['/api/watchers', 'GET'],
      ['/api/scopes/project-1/watchers', 'GET'],
      ['/api/scopes/project-1/watchers/w1/run', 'POST'],
      ['/api/scopes/project-1/findings', 'GET'],
      ['/api/scopes/project-1/assistant/activity', 'POST'],
      ['/api/scopes/project-1/watchers/w1/countdown', 'POST'],
      ['/api/scopes/project-1/watchers/w1/countdown', 'POST'],
      ['/api/scopes/project-1/assistant/session', 'GET'],
    ]);
    assert.deepEqual(
      bodies,
      [
        undefined,
        undefined,
        undefined,
        undefined,
        { kind: 'typing' },
        { action: 'pause' },
        { action: 'take_over' },
        undefined,
      ],
      'activity and countdown posts carry the exact server body'
    );
  } finally {
    globalThis.fetch = original;
  }
});

test('AI header subtitle and runtime descriptions stay dynamic', () => {
  assert.equal(
    aiHeaderSubtitle({
      runtime: 'Built-in',
      toolMode: 'Code',
      model: 'auto',
      host: 'localhost:3001',
    }),
    'Built-in · Code · auto · localhost:3001'
  );
  assert.equal(
    aiHeaderSubtitle({ runtime: '', toolMode: null, model: undefined, host: '' }),
    'Auto · MCP · no model · localhost'
  );
  assert.equal(runtimeHelp('builtin'), "Uses fnscope's local agent loop.");
  assert.match(runtimeHelp('auto'), /Picks OpenCode when it is installed/);
  assert.match(runtimeHelp('opencode'), /system-installed OpenCode sidecar/);
  assert.match(runtimeHelp('custom', 'My Engine'), /My Engine/);
});

test('model combobox helpers dedupe ids, strip prefixes and keep one row per id', () => {
  assert.equal(cleanModelLabel('Default > openai/gpt-4o'), 'openai/gpt-4o');
  assert.equal(cleanModelLabel('Default › gpt-4o'), 'gpt-4o');
  assert.equal(cleanModelLabel('gpt-4o'), 'gpt-4o');

  const models = [
    { id: 'gpt-4o', label: 'Default > GPT-4o', provider: 'OpenAI', source: 'provider', vision: true, thinking: [] },
    { id: 'gpt-4o', label: 'duplicate', provider: 'Other', source: 'provider', vision: false, thinking: [] },
    { id: ' ', label: 'blank', provider: '', source: 'provider', vision: false, thinking: [] },
    { id: 'claude', label: 'claude', provider: 'OpenCode', source: 'opencode', vision: true, thinking: ['low', 'high'] },
  ];
  assert.deepEqual(
    dedupeModelOptions(models).map((entry) => entry.id),
    ['gpt-4o', 'claude']
  );
  const rows = modelComboboxRows(models);
  assert.equal(rows.length, 2);
  assert.equal(rows[0].id, 'gpt-4o');
  assert.equal(rows[0].secondary, 'GPT-4o');
  assert.equal(rows[0].provider, 'OpenAI');
  assert.equal(rows[1].secondary, null);
  assert.equal(rows[1].provider, 'OpenCode');
  assert.equal(rows[1].source, 'opencode');

  // Single-select search keeps keyboard-independent filtering behavior intact.
  const filtered = filterModels(dedupeModelOptions(models), 'claude');
  assert.deepEqual(filtered.map((entry) => entry.id), ['claude']);
  assert.deepEqual(
    sourceModelsFor(dedupeModelOptions(models), 'builtin').map((entry) => entry.id),
    ['gpt-4o']
  );
});

test('reasoning effort advertises a flat default pill when no variants exist', () => {
  assert.equal(REASONING_NOT_ADVERTISED, 'Default · not advertised');
  assert.equal(reasoningIsDefaultOnly([]), true);
  assert.equal(reasoningIsDefaultOnly(['default']), true);
  assert.equal(reasoningIsDefaultOnly(['default', 'low', 'high']), false);
});

test('model tab draft dirty tracking catches every editable field', () => {
  const baseSettings = {
    baseUrl: 'http://localhost:11434/v1',
    model: 'gpt-4o',
    thinking: '',
    modelSource: 'provider',
    enrichScans: false,
    tokenCeiling: 50000,
    compactionMode: 'llm',
    agentRuntimePreference: 'builtin',
    toolMode: 'code',
  };
  const baseline = modelTabDraftFromSettings(baseSettings);
  assert.equal(modelTabDirty({ ...baseline }, baseline), false);
  assert.equal(MODEL_TAB_HEADER, 'Default engine, tool transport, and active model.');
  assert.equal(modelTabDirty({ ...baseline, toolMode: 'mcp' }, baseline), true);
  assert.equal(modelTabDirty({ ...baseline, agentRuntime: 'opencode' }, baseline), true);
  assert.equal(modelTabDirty({ ...baseline, model: 'qwen2.5-coder' }, baseline), true);
  assert.equal(modelTabDirty({ ...baseline, modelSource: 'opencode' }, baseline), true);
  assert.equal(modelTabDirty({ ...baseline, thinking: 'low' }, baseline), true);
  assert.equal(modelTabDirty({ ...baseline, tokenCeiling: 200000 }, baseline), true);
  assert.equal(modelTabDirty({ ...baseline, enrichScans: true }, baseline), true);

  const fallback = runtimeOptionsFor(null);
  assert.deepEqual(fallback.map((entry) => entry.id), ['auto', 'builtin', 'opencode']);
  const withEngines = runtimeOptionsFor({
    engines: [
      { id: 'builtin', name: 'Built-in' },
      { id: 'opencode', name: 'OpenCode' },
      { id: 'custom', name: 'Custom Engine' },
    ],
  });
  assert.deepEqual(
    withEngines.map((entry) => entry.label),
    ['Auto', 'Built-in', 'OpenCode', 'Custom Engine']
  );
});

test('provider profile drafts support presets, dirty tracking and collapsed model views', () => {
  const seed = emptyProviderDraft({
    baseUrl: 'http://localhost:11434/v1',
    model: 'qwen2.5-coder',
  });
  const openai = PROVIDER_PRESETS.find((preset) => preset.name === 'OpenAI');
  assert.ok(openai);
  const filled = applyProviderPreset(emptyProviderDraft(), openai);
  assert.equal(filled.name, 'OpenAI');
  assert.equal(filled.baseUrl, openai.baseUrl);
  assert.equal(filled.model, openai.defaultModel);
  assert.deepEqual(filled.models, [openai.defaultModel]);

  // Switching a draft to another provider's preset must drop the old provider's models.
  const openrouter = PROVIDER_PRESETS.find((preset) => preset.name === 'OpenRouter');
  assert.ok(openrouter);
  const switched = applyProviderPreset(
    { ...seed, name: 'Vercel', models: ['stale/vercel-model', 'qwen2.5-coder'] },
    openrouter
  );
  assert.equal(switched.name, 'OpenRouter');
  assert.equal(switched.baseUrl, openrouter.baseUrl);
  assert.equal(switched.model, openrouter.defaultModel);
  assert.deepEqual(switched.models, [openrouter.defaultModel]);

  // Base-URL edits clear old ids only when the endpoint actually changes.
  const sameUrl = applyProviderBaseUrl(switched, `${openrouter.baseUrl}/`);
  assert.deepEqual(sameUrl.models, [openrouter.defaultModel]);
  const newUrl = applyProviderBaseUrl(switched, 'https://api.example.test/v1');
  assert.equal(newUrl.model, '');
  assert.deepEqual(newUrl.models, []);

  // Fetched model lists replace the saved list and keep the current id only if returned.
  const fetchedKeep = applyFetchedModels(switched, ['openai/gpt-4o-mini', 'openai/gpt-4o']);
  assert.deepEqual(fetchedKeep.models, ['openai/gpt-4o-mini', 'openai/gpt-4o']);
  assert.equal(fetchedKeep.model, 'openai/gpt-4o-mini');
  const fetchedReplace = applyFetchedModels(
    { ...switched, model: 'stale/model', models: ['stale/model'] },
    ['openai/gpt-4o', 'openai/gpt-4o-mini']
  );
  assert.deepEqual(fetchedReplace.models, ['openai/gpt-4o', 'openai/gpt-4o-mini']);
  assert.equal(fetchedReplace.model, 'openai/gpt-4o');

  // Choosing Custom leaves a manually entered endpoint untouched.
  const manual = { ...filled, name: 'My Proxy', baseUrl: 'https://proxy.example/v1' };
  assert.equal(applyProviderPreset(manual, null), manual);
  assert.equal(matchedProviderPreset(openai.baseUrl.toUpperCase() + '/')?.id, openai.id);
  assert.equal(matchedProviderPreset('https://proxy.example/v1'), null);
  assert.equal(presetChipLabel('https://proxy.example/v1'), 'Custom');

  const savedProfile = {
    id: 'p1',
    name: 'Work',
    baseUrl: openai.baseUrl,
    apiKeySet: true,
    apiKeyHint: '1234',
    loopback: false,
    model: 'gpt-4o',
    thinking: '',
    models: ['gpt-4o-mini'],
    active: true,
  };
  const baseline = providerDraftFromProfile(savedProfile);
  assert.deepEqual(baseline.models, ['gpt-4o-mini', 'gpt-4o']);
  assert.equal(baseline.apiKey, '');
  assert.equal(providerDraftDirty(baseline, providerDraftFromProfile(savedProfile)), false);
  assert.equal(providerDraftDirty({ ...baseline, apiKey: 'sk-new' }, baseline), true);
  assert.equal(providerDraftDirty({ ...baseline, model: 'gpt-4o-mini' }, baseline), true);
  assert.equal(providerDraftDirty(emptyProviderDraft(), emptyProviderDraft()), false);
  assert.equal(providerDraftDirty(seed, emptyProviderDraft()), true);
  assert.deepEqual(providerDraftPayload({ ...baseline, model: '  gpt-4o  ' }).model, 'gpt-4o');

  const many = Array.from({ length: 30 }, (_, index) => `model-${index}`);
  const collapsed = profileModelView(many, '', false);
  assert.equal(collapsed.total, 30);
  assert.equal(collapsed.items.length, 12);
  assert.equal(collapsed.hidden, 18);
  assert.equal(collapsed.collapsible, true);
  assert.equal(collapsed.searchable, true);
  assert.equal(profileModelView(many, '', true).items.length, 30);
  const searched = profileModelView(many, 'model-2', false);
  assert.deepEqual(searched.items, ['model-2', 'model-20', 'model-21', 'model-22', 'model-23', 'model-24', 'model-25', 'model-26', 'model-27', 'model-28', 'model-29']);
  assert.equal(profileModelView(many.slice(0, 4), '', false).collapsible, false);
});

test('watcher namespace pills compute live counts and toggle read-only groups only', () => {
  const groups = watcherToolGroups();
  const byName = Object.fromEntries(groups.map((group) => [group.namespace, group]));
  assert.equal(byName.goal.count, READ_ONLY_WATCHER_TOOLS.filter((tool) => tool.startsWith('goal.')).length);
  assert.equal(byName.blueprint.count, READ_ONLY_WATCHER_TOOLS.filter((tool) => tool.startsWith('blueprint.')).length);
  assert.ok(byName.workspace.count >= 1);
  assert.equal(byName.terminal, undefined, 'mutating namespaces are never listed');
  assert.ok(groups.every((group) => group.label === `${group.namespace}.*`));
  assert.equal(
    groups.reduce((sum, group) => sum + group.count, 0),
    READ_ONLY_WATCHER_TOOLS.length
  );

  const all = [...READ_ONLY_WATCHER_TOOLS];
  assert.equal(countAllowedWatcherTools(all), READ_ONLY_WATCHER_TOOLS.length);
  assert.equal(watcherNamespaceAllowed(all, 'goal'), true);
  const noGoal = toggleWatcherNamespace(all, 'goal');
  assert.equal(noGoal.some((tool) => tool.startsWith('goal.')), false);
  assert.equal(watcherNamespaceAllowed(noGoal, 'goal'), false);
  assert.equal(countAllowedWatcherTools(noGoal), all.length - byName.goal.count);
  const back = toggleWatcherNamespace(noGoal, 'goal');
  assert.deepEqual(back, all);

  const oneOff = toggleWatcherTool(all, 'goal.list');
  assert.equal(watcherNamespaceAllowed(oneOff, 'goal'), false);
  assert.equal(countAllowedWatcherTools(oneOff), all.length - 1);
  // Mutating tools and unknown names never enter the allowlist.
  assert.deepEqual(toggleWatcherTool(all, 'workspace.write_file'), all);
  assert.deepEqual(sanitizeWatcherTools(['workspace.write_file', 'goal.list', 'goal.list', '']), ['goal.list']);
  assert.deepEqual(
    toggleWatcherNamespace([], 'goal'),
    READ_ONLY_WATCHER_TOOLS.filter((tool) => tool.startsWith('goal.'))
  );
  // Sanitizing reorders into the registry's canonical order.
  assert.deepEqual(sanitizeWatcherTools(all, ['goal.list', 'goal.get']), ['goal.get', 'goal.list']);
});

test('watcher mode segmented control dims schedule fields for audit only', () => {
  assert.deepEqual(WATCHER_MODES, ['audit_only', 'nudge', 'auto_continue']);
  assert.equal(watcherModeDimsSchedule('audit_only'), true);
  assert.equal(watcherModeDimsSchedule('nudge'), false);
  assert.equal(watcherModeDimsSchedule('auto_continue'), false);
  assert.equal(wholeNumber('12', 20, 0), 12);
  assert.equal(wholeNumber('', 20, 0), 20);
  assert.equal(wholeNumber('-4', 20, 0), 0);
  assert.equal(wholeNumber('0', 1, 1), 1);
});

test('watcher editor dirty state tracks real edits and ignores whitespace/order noise', () => {
  const profile = {
    id: 'w1',
    name: 'Auditor',
    enabled: true,
    builtin: true,
    mode: 'nudge',
    allowedTools: ['goal.list', 'goal.get'],
    countdownSeconds: 20,
    presenceAware: false,
    maxConsecutiveTurns: 1,
    instructions: 'Audit changes',
    sessionPolicy: 'persistent',
    engineId: 'builtin',
    model: null,
    thinking: null,
    createdAt: '',
    updatedAt: '',
  };
  const base = watcherDraftFromProfile(profile);
  assert.equal(watcherDraftDirty({ ...base }, base), false);
  assert.equal(watcherDraftDirty({ ...base, allowedTools: ['goal.get', 'goal.list'] }, base), false);
  assert.equal(watcherDraftDirty({ ...base, name: ' Auditor ' }, base), false);
  assert.equal(watcherDraftDirty({ ...base, mode: 'audit_only' }, base), true);
  assert.equal(watcherDraftDirty({ ...base, instructions: 'Changed' }, base), true);
  assert.equal(watcherDraftDirty({ ...base, presenceAware: true }, base), true);
  assert.equal(watcherDraftDirty({ ...base, countdownSeconds: '30' }, base), true);
  assert.equal(watcherDraftDirty({ ...base, allowedTools: ['goal.list'] }, base), true);
  assert.equal(watcherDraftDirty({ ...base, engineId: '' }, base), true);
  assert.equal(watcherDraftDirty({ ...base, model: 'qwen2.5-coder' }, base), true);

  const fresh = emptyWatcherDraft();
  assert.deepEqual(fresh.allowedTools, READ_ONLY_WATCHER_TOOLS);
  assert.equal(fresh.mode, 'nudge');
  assert.equal(fresh.engineId, 'builtin');
  const payload = watcherDraftPayload({
    ...fresh,
    name: '  New  ',
    countdownSeconds: '0',
    maxConsecutiveTurns: '0',
    allowedTools: ['goal.list', 'workspace.write_file'],
    model: '  ',
    thinking: 'high',
  });
  assert.equal(payload.name, 'New');
  assert.equal(payload.countdownSeconds, 0);
  assert.equal(payload.maxConsecutiveTurns, 1);
  assert.deepEqual(payload.allowedTools, ['goal.list']);
  assert.equal(payload.model, '');
  assert.equal(payload.thinking, 'high');
  const inherited = watcherDraftPayload({ ...fresh, name: 'Inherited', model: '', thinking: '  ' });
  assert.equal(inherited.model, '');
  assert.equal(inherited.thinking, '', 'empty overrides are sent so edits can clear them');
});

test('composer model rows strip a redundant Free suffix while keeping raw search text', () => {
  const freeOption = {
    id: 'opencode/deepseek-v4.1-flash-free',
    label: 'DeepSeek V4.1 Flash 1214 Free',
    provider: 'OpenCode',
    source: 'opencode',
    free: true,
    vision: false,
    thinking: ['low', 'high'],
  };
  assert.equal(composerModelTitle(freeOption), 'DeepSeek V4.1 Flash 1214');
  assert.equal(
    composerModelTitle({ ...freeOption, free: false }),
    'DeepSeek V4.1 Flash 1214 Free'
  );
  assert.equal(composerModelTitle({ id: 'gpt-4o', label: 'gpt-4o', free: false }), 'gpt-4o');

  const row = composerModelRow(freeOption);
  assert.deepEqual(row, {
    id: freeOption.id,
    title: 'DeepSeek V4.1 Flash 1214',
    showId: true,
    free: true,
  });
  const sameId = composerModelRow({
    id: 'gpt-4o',
    label: 'gpt-4o',
    provider: 'OpenAI',
    source: 'provider',
    free: false,
    vision: true,
    thinking: [],
  });
  assert.deepEqual(sameId, { id: 'gpt-4o', title: 'gpt-4o', showId: false, free: false });

  // Search still indexes the raw id/label, so typing free finds the de-duped row.
  assert.deepEqual(
    filterModels([freeOption], 'free').map((option) => option.id),
    [freeOption.id]
  );
});

test('composer profile tabs only expose models that belong to the active profile', () => {
  const catalog = [
    {
      id: 'opencode/deepseek-v4.1-flash-free',
      label: 'DeepSeek V4.1 Flash 1214 Free',
      provider: 'OpenCode',
      source: 'opencode',
      free: true,
      vision: false,
      thinking: ['low', 'high'],
    },
    {
      id: 'gpt-4o-mini',
      label: 'GPT-4o mini',
      provider: 'api.openai.com',
      source: 'provider',
      free: false,
      vision: true,
      thinking: ['low', 'high'],
    },
  ];
  const profile = {
    id: 'p1',
    name: 'OpenAI Work',
    model: 'gpt-4o-mini',
    models: ['gpt-4o-mini', 'gpt-4o'],
  };

  const own = profileModelOptions(profile, catalog);
  assert.deepEqual(own.map((option) => option.id), ['gpt-4o-mini', 'gpt-4o']);
  assert.equal(own[0].provider, 'OpenAI Work');
  assert.equal(own[1].label, 'gpt-4o');
  assert.equal(own.some((option) => option.id.startsWith('opencode/')), false);

  const picked = composerPickerModels({
    models: catalog,
    engineId: 'opencode',
    profile,
    selectedModel: 'opencode/deepseek-v4.1-flash-free',
  });
  assert.deepEqual(picked.map((option) => option.id), ['gpt-4o-mini', 'gpt-4o']);

  // Offline / no live provider catalog: saved profile models remain selectable.
  const offlinePicked = composerPickerModels({
    models: catalog.filter((option) => option.source === 'opencode'),
    engineId: 'opencode',
    profile,
    selectedModel: 'gpt-4o-mini',
  });
  assert.deepEqual(offlinePicked.map((option) => option.id), ['gpt-4o-mini', 'gpt-4o']);

  // Active OpenRouter profile shows its live catalog models, not stale saved Vercel ids.
  const openRouter = {
    id: 'p_or',
    name: 'OpenRouter',
    model: 'deepseek/deepseek-v3',
    models: ['stale/vercel-model', 'deepseek/deepseek-v3'],
  };
  const liveOpenRouterCatalog = [
    catalog[0],
    {
      id: 'deepseek/deepseek-v3',
      label: 'DeepSeek V3',
      provider: 'openrouter.ai',
      source: 'provider',
      free: false,
      vision: false,
      thinking: ['low', 'high'],
    },
    {
      id: 'openai/gpt-4o',
      label: 'gpt-4o',
      provider: 'openrouter.ai',
      source: 'provider',
      free: false,
      vision: true,
      thinking: ['low'],
    },
    {
      id: 'stale/vercel-model',
      label: 'stale/vercel-model',
      provider: 'OpenRouter',
      source: 'provider',
      free: false,
      vision: false,
      thinking: [],
    },
  ];
  const activeOpenRouter = composerPickerModels({
    models: liveOpenRouterCatalog,
    engineId: 'opencode',
    profile: openRouter,
    selectedModel: 'deepseek/deepseek-v3',
    profileActive: true,
  });
  assert.deepEqual(
    activeOpenRouter.map((option) => option.id),
    ['deepseek/deepseek-v3', 'openai/gpt-4o']
  );
  assert.equal(activeOpenRouter.every((option) => option.provider === 'OpenRouter'), true);
  assert.deepEqual(activeOpenRouter[0].thinking, ['low', 'high']);

  // Pending (not-yet-active) profile tab previews only its saved models.
  const pendingOpenRouter = composerPickerModels({
    models: liveOpenRouterCatalog,
    engineId: 'opencode',
    profile: { ...openRouter, models: ['deepseek/deepseek-v3'] },
    selectedModel: 'deepseek/deepseek-v3',
    profileActive: false,
  });
  assert.deepEqual(pendingOpenRouter.map((option) => option.id), ['deepseek/deepseek-v3']);

  // No profile: engine source filtering still removes unrelated models.
  const native = composerPickerModels({
    models: catalog,
    engineId: 'opencode',
    selectedModel: 'gpt-4o-mini',
  });
  assert.deepEqual(native.map((option) => option.id), [
    'opencode/deepseek-v4.1-flash-free',
    'gpt-4o-mini',
  ]);
  const builtinOnly = composerPickerModels({
    models: catalog,
    engineId: 'builtin',
    profile: null,
    selectedModel: 'gpt-4o-mini',
  });
  assert.deepEqual(builtinOnly.map((option) => option.id), ['gpt-4o-mini']);

  // A selected model missing from the provider catalog still stays visible when asked.
  const missing = composerPickerModels({
    models: catalog,
    engineId: 'builtin',
    selectedModel: 'qwen2.5-coder',
  });
  assert.equal(missing[0].id, 'qwen2.5-coder');
  assert.deepEqual(
    composerPickerModels({
      models: catalog,
      engineId: 'builtin',
      selectedModel: 'qwen2.5-coder',
      includeSelected: false,
    }).map((option) => option.id),
    ['gpt-4o-mini']
  );

  // The group heading follows the active profile name, never an unrelated provider.
  const profileGroups = composerModelGroups(own, 'OpenAI Work');
  assert.equal(profileGroups.length, 1);
  assert.equal(profileGroups[0].label, 'OpenAI Work');
  assert.equal(composerModelGroups([], 'OpenAI Work').length, 0);

  // Without profiles, groups use sentence-case provider labels from real metadata.
  const plainGroups = composerModelGroups(catalog, null);
  assert.deepEqual(plainGroups.map((group) => group.label), ['OpenCode', 'api.openai.com']);
  assert.equal(plainGroups.some((group) => group.label === 'OPENCODE'), false);
});

test('composer runtime tab exposes OpenCode models independent of saved profiles', () => {
  const catalog = [
    {
      id: 'opencode/deepseek-v4.1-flash-free',
      label: 'DeepSeek V4.1 Flash 1214 Free',
      provider: 'OpenCode',
      source: 'opencode',
      free: true,
      vision: false,
      thinking: ['low', 'high'],
    },
    {
      id: 'opencode/deepseek-v4.1-flash-free',
      label: 'Duplicate opencode row',
      provider: 'OpenCode',
      source: 'opencode',
      free: true,
      vision: false,
      thinking: [],
    },
    {
      id: 'gpt-4o-mini',
      label: 'GPT-4o mini',
      provider: 'api.openai.com',
      source: 'provider',
      free: false,
      vision: true,
      thinking: ['low', 'high'],
    },
  ];

  // OpenCode runtime returns only OpenCode-native rows, deduped; provider rows stay out.
  const runtime = runtimeModelOptions(catalog, 'opencode');
  assert.deepEqual(runtime.map((option) => option.id), ['opencode/deepseek-v4.1-flash-free']);
  assert.equal(runtime.every((option) => option.source === 'opencode'), true);

  // Built-in and external engines never expose OpenCode-native runtime rows.
  assert.deepEqual(runtimeModelOptions(catalog, 'builtin'), []);
  assert.deepEqual(runtimeModelOptions(catalog, 'codex'), []);

  // A selected OpenCode id missing from the catalog still appears as an OpenCode row.
  const selected = runtimeModelOptions(catalog, 'opencode', 'opencode/new-model');
  assert.equal(selected[0].id, 'opencode/new-model');
  assert.equal(selected[0].source, 'opencode');
  assert.equal(selected[0].provider, 'OpenCode');
  assert.deepEqual(
    runtimeModelOptions(catalog, 'opencode', 'opencode/new-model', false).map(
      (option) => option.id
    ),
    ['opencode/deepseek-v4.1-flash-free']
  );

  // Runtime rows group by real provider labels, not the selected profile's name.
  const runtimeGroups = composerModelGroups(runtime, null);
  assert.deepEqual(runtimeGroups.map((group) => group.label), ['OpenCode']);
  assert.equal(runtimeGroups.some((group) => group.label === 'OPENCODE'), false);

  // composerPickerModels synthesized fallback preserves the saved OpenCode source.
  const fallback = composerPickerModels({
    models: [],
    engineId: 'opencode',
    selectedModel: 'opencode/offline-model',
    selectedSource: 'opencode',
  });
  assert.equal(fallback[0].id, 'opencode/offline-model');
  assert.equal(fallback[0].source, 'opencode');
  assert.equal(fallback[0].provider, 'OpenCode');
  const providerFallback = composerPickerModels({
    models: [],
    engineId: 'opencode',
    selectedModel: 'offline-provider-model',
  });
  assert.equal(providerFallback[0].source, 'provider');
  assert.equal(providerFallback[0].provider, 'Current');
});

test('composer trigger, keyboard wrap and popover placement stay consistent', () => {
  const option = {
    id: 'opencode/hy4.1-flash-free',
    label: 'Hy4.1 Flash Free',
    provider: 'OpenCode',
    source: 'opencode',
    free: true,
    vision: false,
    thinking: ['low', 'high'],
  };
  assert.deepEqual(composerTriggerText(option, option.id, 'default'), {
    title: 'Hy4.1 Flash',
    reasoning: 'Default',
    full: 'Hy4.1 Flash · Default',
  });
  assert.deepEqual(composerTriggerText(option, option.id, 'high'), {
    title: 'Hy4.1 Flash',
    reasoning: 'High',
    full: 'Hy4.1 Flash · High',
  });
  assert.deepEqual(composerTriggerText(undefined, 'gpt-4o', ''), {
    title: 'gpt-4o',
    reasoning: 'Default',
    full: 'gpt-4o · Default',
  });

  assert.equal(stepComposerIndex(0, -1, 3), 2);
  assert.equal(stepComposerIndex(2, 1, 3), 0);
  assert.equal(stepComposerIndex(1, 1, 1), 0);
  assert.equal(stepComposerIndex(0, 1, 0), 0);

  const above = composerPopoverLayout(
    { left: 100, top: 500, bottom: 600, width: 400 },
    { width: 1000, height: 800 }
  );
  assert.equal(above.above, true);
  assert.equal(above.left, 100);
  assert.equal(above.width, 336);
  assert.equal(above.bottom, 306);
  assert.equal(above.maxHeight, 460);

  const clamped = composerPopoverLayout(
    { left: 800, top: 500, bottom: 600, width: 400 },
    { width: 1000, height: 800 }
  );
  assert.equal(clamped.left, 1000 - clamped.width - 8);
  assert.equal(clamped.left + clamped.width <= 1000, true);

  const narrow = composerPopoverLayout(
    { left: 10, top: 500, bottom: 600, width: 400 },
    { width: 320, height: 640 }
  );
  assert.equal(narrow.width, 304);
  assert.equal(narrow.left >= 8, true);
  assert.equal(narrow.left + narrow.width <= 312, true);

  const below = composerPopoverLayout(
    { left: 100, top: 40, bottom: 140, width: 400 },
    { width: 1000, height: 800 }
  );
  assert.equal(below.above, false);
  assert.equal(below.top, 146);
  assert.equal(below.maxHeight <= 646, true);
});

test('composer model popover markup is single-column, opaque and shared by both surfaces', () => {
  const read = (relative) => readFileSync(join(root, relative), 'utf8');
  const browser = read('src/ai/ModelBrowser.tsx');
  const control = read('src/ai/ComposerModelControl.tsx');
  const composer = read('src/assistant/AssistantComposer.tsx');
  const panel = read('src/assistant/AssistantPanel.tsx');
  const hud = read('src/assistant/LiveOperatorHud.tsx');
  const app = read('src/App.tsx');
  const dialog = read('src/ai/AiSettingsDialog.tsx');
  const settingsUi = read('src/ai/settingsUi.tsx');

  // Flat popover shell: one opaque column, portal fixed placement, no split pane.
  assert.match(control, /createPortal/);
  assert.match(control, /data-composer-model-popover/);
  assert.match(control, /bg-panel/);
  assert.match(control, /border border-line/);
  assert.match(control, /zIndex: 80/);
  assert.match(control, /aria-haspopup="listbox"/);
  assert.match(control, /envModelOverride/);
  assert.match(control, /onOpenSettings/);
  assert.match(control, /composerPickerModels/);
  assert.match(control, /findActiveProfile/);
  assert.match(browser, /profileActive:\s*isActiveProfile/);
  assert.match(browser, /runtimeModelOptions/);
  assert.match(browser, /showRuntimeTab = profiles\.length > 0 && runtimeRows\.length > 0/);
  assert.match(browser, /useState\(modelSource === 'opencode'\)/);
  assert.match(browser, /aria-selected=\{runtimeActive\}/);
  assert.match(browser, /<span>OpenCode<\/span>/);
  assert.match(browser, /composerModelGroups\(filtered, runtimeActive \? null : tabProfile\?\.name \?\? null\)/);
  assert.match(browser, /setRuntimeTab\(true\)/);
  assert.match(browser, /available\.find\(\(option\) => option\.id === selectedModel\)/);
  assert.equal(browser.includes('type="checkbox"'), false);
  assert.equal(browser.includes('Default >'), false);
  assert.equal(browser.includes('w-[148px]'), false);
  assert.equal(browser.includes('border-l '), false);
  assert.equal(browser.includes('bg-surface'), false);
  assert.match(browser, /data-composer-model-picker/);
  assert.match(browser, /bg-panel/);

  // Underline profile tabs + gear button, hairline search row and single scroller.
  assert.match(browser, /role="tablist"/);
  assert.match(browser, /role="tab"/);
  assert.match(browser, /aria-selected=\{isActive\}/);
  assert.match(browser, /aria-label="Open AI Settings"/);
  assert.match(browser, /placeholder="Search models\.\.\."/);
  assert.match(browser, /role="listbox"/);
  assert.match(browser, /role="option"/);
  assert.match(browser, /overflow-y-auto/);
  assert.match(browser, /REASONING_NOT_ADVERTISED/);
  assert.match(browser, /semantic="radio"/);
  assert.match(browser, /onKeyDown=\{handleSearchKeyDown\}/);
  assert.match(browser, /event\.key === 'ArrowDown'/);
  assert.match(browser, /event\.key === 'ArrowUp'/);
  assert.match(browser, /event\.key === 'Escape'/);
  assert.match(browser, /composerModelRow/);
  assert.match(settingsUi, /role=\{semantic === 'radio' \? 'radiogroup' : 'group'\}/);

  // Shared composer wiring for the drawer and HUD, plus mutual exclusion with @ and /.
  assert.match(composer, /import ComposerModelControl from '\.\.\/ai\/ComposerModelControl'/);
  assert.match(composer, /<ComposerModelControl/);
  assert.match(composer, /onOpenSettings/);
  assert.match(composer, /if \(picker \|\| modelMenuOpen\) return;/);
  assert.match(composer, /setModelMenuOpen\(false\)/);
  assert.match(composer, /opencodeModelEnvOverride/);
  assert.equal(panel.includes("from '../ai/ModelBrowser'"), false);
  assert.match(panel, /onOpenSettings=\{onOpenSettings\}/);
  assert.match(hud, /onOpenSettings=\{onOpenSettings\}/);
  assert.match(hud, /<AssistantComposer/);
  assert.match(app, /onOpenSettings=\{openAiSettings\}/);
  assert.match(app, /initialTab=\{aiSettingsTab\}/);
  assert.match(dialog, /\}, \[open, initialTab\]\);/);

  // AI Settings labels an OpenCode selection honestly and keeps its source on the combobox.
  const combobox = read('src/ai/ModelCombobox.tsx');
  assert.match(
    dialog,
    /provider: modelSource === 'opencode' \? 'OpenCode' : activeProfile\?\.name \|\| 'Current'/
  );
  assert.match(dialog, /selectedThinking=\{thinking\} selectedSource=\{modelSource\}/);
  assert.match(combobox, /selectedSource = ''/);
  assert.match(combobox, /const selectedOpenCode = selectedSource === 'opencode'/);
  assert.match(combobox, /source: selectedOpenCode \? 'opencode' : 'provider'/);
});

test('watcher workspace selection prefers opener, sticker target and first profile', () => {
  const profile = (id) => ({ id, name: id });
  const row = (id, patch = {}) => ({
    profile: profile(id),
    enabled: false,
    consecutiveTurns: 0,
    ...patch,
  });
  const profiles = [profile('first'), profile('target'), profile('opened')];
  assert.equal(initialWatcherSelection(profiles, [], ' opened '), 'opened');
  assert.equal(
    initialWatcherSelection(profiles, [row('target', { enabled: true })], 'missing'),
    'target'
  );
  assert.equal(initialWatcherSelection(profiles, [row('target')], null), 'target');
  assert.equal(initialWatcherSelection(profiles, [], null), 'first');
  assert.equal(initialWatcherSelection([], [], null), null);
  assert.equal(watcherErrorMessage(new Error('boom')), 'boom');
  assert.equal(watcherErrorMessage('plain'), 'plain');
});

test('watcher sticker target and transcript badges prefer active work', () => {
  const row = (id, patch = {}) => ({
    profile: { id, name: id },
    enabled: false,
    consecutiveTurns: 0,
    ...patch,
  });

  assert.equal(watcherStickerTargetId([]), null);
  assert.equal(
    watcherStickerTargetId([row('disabled'), row('enabled', { enabled: true })]),
    'enabled'
  );
  assert.equal(
    watcherStickerTargetId([
      row('enabled', { enabled: true }),
      row('stopped', { stop: { reason: 'halt', message: 'failed', at: '' } }),
    ]),
    'stopped'
  );
  assert.equal(
    watcherStickerTargetId([
      row('stopped', { stop: { reason: 'halt', message: 'failed', at: '' } }),
      row('paused', {
        countdown: { watcherId: 'paused', state: 'paused', remainingSeconds: 5, totalSeconds: 10 },
      }),
      row('running', {
        countdown: { watcherId: 'running', state: 'running', remainingSeconds: 5, totalSeconds: 10 },
      }),
    ]),
    'running'
  );
  assert.equal(
    watcherStickerTargetId([
      row('stopped', { stop: { reason: 'halt', message: 'failed', at: '' } }),
      row('paused', {
        countdown: { watcherId: 'paused', state: 'paused', remainingSeconds: 5, totalSeconds: 10 },
      }),
    ]),
    'paused'
  );
  assert.equal(watcherStickerTargetId([row('first'), row('second')]), 'first');

  assert.equal(watcherMessageStatusLabel('streaming'), 'Streaming');
  assert.equal(watcherMessageStatusLabel('awaiting_confirmation'), 'Awaiting confirmation');
  assert.equal(watcherMessageStatusLabel('interrupted'), 'Interrupted');
  assert.equal(watcherMessageStatusLabel('complete'), 'Complete');

  assert.equal(watcherMessageStatusTone('streaming'), 'accent');
  assert.equal(watcherMessageStatusTone('awaiting_confirmation'), 'warn');
  assert.equal(watcherMessageStatusTone('interrupted'), 'err');
  assert.equal(watcherMessageStatusTone('complete'), 'neutral');
});

test('watcher engine choices surface every runtime and disable unavailable ones', () => {
  const engines = {
    active: 'opencode',
    engines: [
      { id: 'builtin', name: 'Built-in', available: true, active: false, reason: null },
      { id: 'opencode', name: 'OpenCode', available: true, active: true, reason: null },
      { id: 'claude', name: 'Claude', available: false, active: false, reason: ' Not installed ' },
    ],
  };
  const choices = watcherEngineChoices(engines, '');
  assert.deepEqual(
    choices.map((choice) => [choice.id, choice.label, choice.disabled]),
    [
      ['builtin', 'Built-in', false],
      ['', 'Active engine (OpenCode)', false],
      ['opencode', 'OpenCode', false],
      ['claude', 'Claude', true],
    ]
  );
  assert.equal(choices[3].note, 'Not installed');

  const selected = watcherEngineChoices(engines, 'claude');
  assert.equal(selected.length, 4, 'a listed unavailable choice is not duplicated');
  assert.equal(selected[3].disabled, true);

  const ghost = watcherEngineChoices(engines, 'ghost');
  const ghostChoice = ghost[ghost.length - 1];
  assert.equal(ghostChoice.id, 'ghost');
  assert.equal(ghostChoice.label, 'ghost');
  assert.equal(ghostChoice.disabled, true);
  assert.equal(ghostChoice.note, 'Not available on this machine');

  const fallback = watcherEngineChoices(null, '');
  assert.deepEqual(
    fallback.map((choice) => [choice.id, choice.label]),
    [
      ['builtin', 'Built-in'],
      ['', 'Active engine'],
    ]
  );
  const unavailableActive = watcherEngineChoices(
    {
      active: 'broken',
      engines: [
        { id: 'broken', name: 'Broken', available: false, active: true, reason: ' Offline ' },
      ],
    },
    'broken'
  );
  assert.equal(unavailableActive[1].label, 'Active engine (Broken)');
  assert.equal(unavailableActive[2].note, 'Offline');
  assert.equal(unavailableActive[2].disabled, true);
});

test('sticker placement keeps edge geometry outside and inline geometry inside panels', () => {
  const inline = stickerPlacementLayout({ inline: true, panelOpen: true, panelWidth: 320 });
  assert.equal(inline.placement, 'inline');
  assert.match(inline.rootClass, /flex-row-reverse/);
  assert.match(inline.panelClass, /absolute left-0 top-full/);
  assert.match(inline.buttonClass, /rounded-r-md/);
  assert.equal(inline.style, undefined);
  assert.equal(inline.draggable, false);

  const docked = stickerPlacementLayout({
    inline: false,
    panelOpen: true,
    panelWidth: 320,
    defaultTop: 96,
  });
  assert.equal(docked.placement, 'edge');
  assert.deepEqual(docked.style, { top: 96, right: 320 });
  assert.equal(docked.panelClass, 'mr-1');
  assert.equal(docked.rootClass.includes('right-0'), false);
  assert.match(docked.buttonClass, /rounded-l-md/);
  assert.equal(docked.draggable, true);

  const closed = stickerPlacementLayout({
    inline: false,
    panelOpen: false,
    panelWidth: 320,
    defaultTop: 132,
    position: { top: 240 },
  });
  assert.equal(closed.placement, 'edge');
  assert.deepEqual(closed.style, { top: 240 });
  assert.match(closed.rootClass, /right-0/);
  assert.match(closed.buttonClass, /rounded-l-md/);
  assert.equal(closed.draggable, true);

  const movedOpen = stickerPlacementLayout({
    inline: false,
    panelOpen: true,
    panelWidth: 320,
    defaultTop: 132,
    position: { top: 240 },
  });
  // Panel-open stickers stay locked to the panel's left edge even after a drag.
  assert.deepEqual(movedOpen.style, { top: 240, right: 320 });

  assert.deepEqual(normalizeStickerPosition(null), { top: null });
  assert.deepEqual(normalizeStickerPosition({ top: 12.6, openRight: 'bad' }), {
    top: 13,
  });
  assert.equal(clampStickerTop(-20, 800), 8);
  assert.equal(clampStickerTop(900, 800), 764);

  const cleared = stickerPlacementLayout({
    inline: false,
    panelOpen: false,
    panelWidth: 320,
    defaultTop: 132,
    rightClearance: 566,
  });
  assert.deepEqual(cleared.style, { top: 132, right: 566 });
  assert.equal(cleared.rootClass.includes('right-0'), false);
  assert.equal(clampStickerClearance(-5, 1000), 0);
  assert.equal(clampStickerClearance(2000, 1000), 952);

  const drag = readFileSync(join(root, 'src/assistant/stickerDrag.ts'), 'utf8');
  assert.equal(drag.includes('openRight'), false);
  assert.match(drag, /startY/);
  assert.equal(drag.includes('startRight'), false);
});

test('assistant click-away, HUD tasks dropdown and docked stickers are wired', () => {
  const read = (relative) => readFileSync(join(root, relative), 'utf8');
  const panel = read('src/assistant/AssistantPanel.tsx');
  const hook = read('src/assistant/useAssistantClickAway.ts');
  const hud = read('src/assistant/LiveOperatorHud.tsx');
  const reply = read('src/assistant/LiveOperatorReply.tsx');
  const parts = read('src/assistant/LiveOperatorParts.tsx');
  // Full assistant closes on an outside pointerdown but ignores its own dock,
  // toggle, HUD, stickers and dialogs.
  assert.match(panel, /useAssistantClickAway\(open, onClose\)/);
  assert.match(hook, /#fnscope-assistant-dock/);
  assert.match(hook, /aria-controls="fnscope-assistant-dock"/);
  assert.match(hook, /\[data-live-operator\]/);
  assert.match(hook, /\[data-tasks-sticker\]/);
  assert.match(hook, /\[data-watcher-sticker\]/);
  assert.match(hook, /window\.addEventListener\('pointerdown', onPointerDown, true\)/);
  // Scrolling to a highlighted reply must stay inside the transcript list, never scroll the dock.
  assert.equal(panel.includes('scrollIntoView('), false);
  assert.match(panel, /scrollElementIntoViewInList\(listRef\.current, node\)/);
  const scroll = read('src/assistant/scroll.ts');
  assert.match(scroll, /export function scrollElementIntoViewInList/);
  const css = read('src/input.css');
  assert.match(css, /overflow: clip/);
  // Tasks open as a dropdown in the reply footer, not as a tall peek above the composer.
  assert.match(reply, /data-live-tasks-toggle/);
  assert.match(reply, /data-live-tasks-dropdown/);
  assert.match(reply, /<PeekTask/);
  assert.match(hud, /hidePeekForReply/);
  assert.match(hud, /tasksOpen=\{peekOpen\}/);
  assert.match(hud, /onToggleTasks=\{\(\) => setPeekOpen\(\(open\) => !open\)\}/);
  assert.match(parts, /export function HudPeekCard/);
  assert.match(hud, /<HudPeekCard ticker=\{ticker\}/);
});

test('file management helpers and explorer actions create rename delete across windows', () => {
  assert.equal(normalizeManagedPath('.\\src\\app.ts'), 'src/app.ts');
  assert.equal(parentDirectory('src/lib/a.ts'), 'src/lib');
  assert.equal(parentDirectory('README.md'), '');
  assert.equal(fileName('src/lib/a.ts'), 'a.ts');
  assert.equal(suggestNewFilePath('src/app.ts'), 'src/new-file.ts');
  assert.equal(suggestNewFilePath(null), 'new-file.ts');

  assert.deepEqual(checkFilePathInput('src/app.ts'), { ok: true, path: 'src/app.ts' });
  assert.deepEqual(checkFilePathInput('./src/a.ts'), { ok: true, path: 'src/a.ts' });
  assert.deepEqual(checkFilePathInput('src\\a.ts'), { ok: true, path: 'src/a.ts' });
  assert.equal(checkFilePathInput('').ok, false);
  assert.equal(checkFilePathInput('../escape.ts').ok, false);
  assert.equal(checkFilePathInput('src/../app.ts').ok, false);
  assert.equal(checkFilePathInput('/absolute.ts').ok, false);
  assert.equal(checkFilePathInput('C:\\work\\app.ts').ok, false); // culture-allow: absolute path: test input for absolute file path rejection
  assert.equal(checkFilePathInput('src/dir/').ok, false);
  assert.equal(checkFilePathInput('src//a.ts').ok, false);
  assert.equal(checkFilePathInput('src/a\0.ts').ok, false);
  assert.equal(validateNewFilePath('src/a.ts', ['src/a.ts']).ok, false);
  assert.equal(validateNewFilePath('src/b.ts', ['src/a.ts']).ok, true);
  assert.equal(validateRenameTarget('src/b.ts', 'src/a.ts', ['src/a.ts']).ok, true);
  assert.equal(validateRenameTarget('./src/a.ts', 'src/a.ts', ['src/a.ts']).ok, false);
  assert.equal(validateRenameTarget('src/c.ts', 'src/a.ts', ['src/a.ts', 'src/c.ts']).ok, false);
  assert.equal(renamedOpenFile('src/a.ts', 'src/a.ts', 'src/b.ts'), 'src/b.ts');
  assert.equal(renamedOpenFile('src/other.ts', 'src/a.ts', 'src/b.ts'), 'src/other.ts');
  assert.equal(renamedOpenFile(null, 'src/a.ts', 'src/b.ts'), null);
  assert.equal(shouldCloseOpenFile('src/a.ts', './src/a.ts'), true);
  assert.equal(shouldCloseOpenFile('src/other.ts', 'src/a.ts'), false);
  assert.equal(shouldCloseOpenFile(null, 'src/a.ts'), false);
  assert.equal(joinExplorerPath('src', 'sdk'), 'src/sdk');
  assert.equal(joinExplorerPath('src', 'nested/notes.txt'), 'src/nested/notes.txt');
  assert.equal(joinExplorerPath('', 'README'), 'README');
  assert.equal(validateNewDirectoryPath('src/new', ['README.md'], ['src']).ok, true);
  assert.equal(validateNewDirectoryPath('src/new', [], ['src/new']).ok, false);
  assert.equal(validateNewDirectoryPath('src/new', ['src/new/file.ts'], []).ok, false);
  assert.equal(detectLanguageSuggestion('sdk', '')?.extension, undefined);
  assert.equal(detectLanguageSuggestion('sdk', 'const x: string = "a";')?.path, 'sdk.ts');
  assert.equal(detectLanguageSuggestion('tool', 'def run():\n    return 1\n')?.path, 'tool.py');
  assert.equal(detectLanguageSuggestion('app.ts', 'const x = 1;'), null);

  assert.deepEqual(normalizeWorkspaceMessage({ type: 'file-renamed', from: ' src/a.ts ', to: 'src/b.ts' }), {
    type: 'file-renamed',
    from: 'src/a.ts',
    to: 'src/b.ts',
  });
  assert.equal(normalizeWorkspaceMessage({ type: 'file-renamed', from: '', to: 'src/b.ts' }), null);
  assert.deepEqual(normalizeWorkspaceMessage({ type: 'file-removed', path: 'src/a.ts' }), {
    type: 'file-removed',
    path: 'src/a.ts',
  });
  assert.equal(normalizeWorkspaceMessage({ type: 'file-removed', path: ' ' }), null);

  const read = (relative) => readFileSync(join(root, relative), 'utf8');
  const serverFile = (relative) => readFileSync(join(root, '..', relative), 'utf8');
  const routing = serverFile('crates/fnscope-server/src/routing.rs');
  const mutations = serverFile('crates/fnscope-server/src/routes/file_mutation_routes.rs');
  const fileApi = read('src/files/fileApi.ts');
  const api = read('src/api.ts');
  const workspace = read('src/files/useFileWorkspace.ts');
  const explorer = read('src/explorer/Explorer.tsx');
  const tree = read('src/explorer/ModuleTree.tsx');
  const inline = read('src/explorer/FileInlineInput.tsx');
  const contextMenu = read('src/explorer/ExplorerContextMenu.tsx');
  const panel = read('src/files/FileWorkspacePanel.tsx');
  const surface = read('src/files/FileEditorSurface.tsx');
  const app = read('src/App.tsx');
  const sync = read('src/state/panelSync.ts');
  const syncHook = read('src/state/useWorkspaceSync.ts');
  const editor = read('src/components/FileEditor.tsx');

  assert.match(routing, /\.post\(create_scope_file\)/);
  assert.match(routing, /\/folders", post\(create_scope_folder\)/);
  assert.match(routing, /\.patch\(rename_scope_file\)/);
  assert.match(routing, /\.delete\(delete_scope_file\)/);
  assert.match(mutations, /create_scope_file/);
  assert.match(mutations, /create_scope_folder/);
  assert.match(mutations, /rename_scope_file/);
  assert.match(mutations, /delete_scope_file/);
  assert.match(mutations, /folder already exists/);
  assert.match(mutations, /SAVE_LOCK/);
  assert.match(mutations, /ensure_parent/);
  assert.match(mutations, /StatusCode::CONFLICT/);
  assert.match(mutations, /rescan_file/);
  assert.match(fileApi, /export async function createScopeFile/);
  assert.match(fileApi, /export async function createScopeFolder/);
  assert.match(fileApi, /export async function renameScopeFile/);
  assert.match(fileApi, /export async function deleteScopeFile/);
  assert.match(fileApi, /\/folders/);
  assert.match(fileApi, /method: 'POST'/);
  assert.match(fileApi, /method: 'PATCH'/);
  assert.match(fileApi, /method: 'DELETE'/);
  assert.match(api, /createScopeFile, createScopeFolder, renameScopeFile, deleteScopeFile/);
  assert.match(workspace, /const createFile = useCallback/);
  assert.match(workspace, /const createFolder = useCallback/);
  assert.match(workspace, /const renameFile = useCallback/);
  assert.match(workspace, /const deleteFile = useCallback/);
  assert.match(workspace, /fnscope:workspace-changed/);
  assert.match(workspace, /type: 'file-renamed'/);
  assert.match(workspace, /type: 'file-removed'/);
  assert.match(workspace, /applyOpenFileRename/);
  assert.match(workspace, /applyOpenFileRemoval/);
  assert.match(workspace, /shouldCloseOpenFile/);
  assert.equal(explorer.includes('data-file-new'), false);
  assert.equal(explorer.includes('data-folder-new'), false);
  assert.equal(explorer.includes('>New file<'), false);
  assert.equal(explorer.includes('>New folder<'), false);
  assert.match(explorer, /<FileInlineInput/);
  assert.match(explorer, /inlineFolder=\{inline\?\.folder \?\? null\}/);
  assert.match(tree, /inlineInput && inlineKey === node\.path/);
  assert.match(tree, /inlineKey === ''/);
  assert.match(tree, /buildExplorerFileTree/);
  assert.match(tree, /readExplorerTreeState/);
  assert.match(tree, /writeExplorerExpansion/);
  assert.match(explorer, /readExplorerTreeState/);
  assert.match(explorer, /writeExplorerScroll/);
  assert.match(tree, /selectedId === lastSelected\.current/);
  const functions = read('src/explorer/FunctionList.tsx');
  assert.match(functions, /const wasSelected = useRef\(selected\)/);
  assert.match(functions, /selected && !wasSelected\.current/);
  assert.match(functions, /\{indent \? \(\s*signature\(fn\)/);
  assert.match(functions, /import \{ signature \} from '\.\.\/views\/helpers'/);
  assert.match(inline, /focus:outline-none/);
  assert.equal(inline.includes('focus:ring-accent'), false);
  assert.equal(inline.includes('border-accent/50'), false);
  const treeState = read('src/explorer/explorerTreeState.ts');
  assert.match(treeState, /initialized: boolean/);
  assert.match(tree, /if \(initial\.initialized\) return new Set\(initial\.files\)/);
  assert.match(tree, /if \(initial\.initialized\) return new Set\(initial\.folders\)/);
  assert.match(tree, /map\(\(fn\) => normalizePath\(fn\.filePath\)\)\.filter\(Boolean\)/);
  assert.match(panel, /showModeSwitch=\{false\}/);
  assert.match(read('src/explorer/ExplorerHeader.tsx'), /showModeSwitch \?/);
  assert.match(explorer, /<ExplorerSearchResults/);
  assert.match(explorer, /<ExplorerContextMenu/);
  assert.match(explorer, /<ExplorerDeleteDialog/);
  assert.match(read('src/explorer/ExplorerDeleteDialog.tsx'), /<ConfirmDialog/);
  assert.match(explorer, /onCreateFile/);
  assert.match(explorer, /onCreateFolder/);
  assert.match(explorer, /onRenameFile/);
  assert.match(explorer, /onDeleteFile/);
  assert.match(explorer, /title="This folder is empty"/);
  assert.match(explorer, /New file/);
  assert.match(explorer, /New folder/);
  assert.match(explorer, /inlineInput=\{inlineNode\}/);
  assert.match(explorer, /onClick=\{\(\) => openCreate\('file'\)\}/);
  assert.match(app, /workspaceFiles\.length > 0 \|\| workspaceDirectories\.length > 0/);
  assert.equal(explorer.includes('FileActionDialog'), false);
  assert.match(tree, /data-file-rename=/);
  assert.match(tree, /data-file-delete=/);
  assert.match(tree, /data-folder-row=/);
  assert.match(inline, /data-explorer-inline-input/);
  assert.match(inline, /data-file-inline-field/);
  assert.match(inline, /data-file-inline-error/);
  assert.match(inline, /onBlur=\{commitOnBlur\}/);
  assert.match(inline, /const commitOnBlur = \(\) => \{/);
  assert.match(inline, /mode === 'rename' && trimmed === initial\.trim\(\)/);
  assert.equal(inline.includes('NEW FILE'), false);
  assert.match(inline, /validateNewFilePath/);
  assert.match(inline, /validateNewDirectoryPath/);
  assert.match(inline, /validateRenameTarget/);
  assert.match(contextMenu, /data-explorer-context-menu/);
  assert.match(contextMenu, /New File/);
  assert.match(contextMenu, /New Folder/);
  assert.match(contextMenu, /Copy Path/);
  assert.match(contextMenu, /Expand All/);
  assert.match(panel, /onCreateFile=\{onCreateFile\}/);
  assert.match(panel, /onRenameFile=\{onRenameFile\}/);
  assert.match(panel, /onDeleteFile=\{onDeleteFile\}/);
  assert.match(surface, /onCreateFile=\{onCreateFile\}/);
  assert.match(surface, /onRenameFile=\{onRenameFile\}/);
  assert.match(surface, /onDeleteFile=\{onDeleteFile\}/);
  assert.ok((app.match(/onCreateFile=\{createFile\}/g) ?? []).length >= 2);
  assert.ok((app.match(/onRenameFile=\{renameFile\}/g) ?? []).length >= 2);
  assert.ok((app.match(/onDeleteFile=\{deleteFile\}/g) ?? []).length >= 2);
  assert.match(sync, /type: 'file-renamed'; from: string; to: string/);
  assert.match(sync, /type: 'file-removed'; path: string/);
  assert.match(syncHook, /fnscope:file-renamed/);
  assert.match(syncHook, /fnscope:file-removed/);
  assert.match(editor, /event\.key\.toLowerCase\(\) === 's'/);
  assert.match(editor, /performSave\(/);
});

test('file mutations hold their paths so editors skip stale reloads', () => {
  assert.equal(isFilePathHeld('src/a.ts'), false);
  const release = holdFilePaths(['./src/a.ts']);
  assert.equal(isFilePathHeld('src/a.ts'), true);
  const nested = holdFilePaths(['src/a.ts']);
  release();
  assert.equal(isFilePathHeld('src/a.ts'), true);
  nested();
  assert.equal(isFilePathHeld('src/a.ts'), false);

  const read = (relative) => readFileSync(join(root, relative), 'utf8');
  const workspace = read('src/files/useFileWorkspace.ts');
  const editor = read('src/components/FileEditor.tsx');
  const shortcuts = read('src/state/shortcuts.ts');
  assert.match(workspace, /holdFilePaths\(\[path, newPath\]\)/);
  assert.match(workspace, /holdFilePaths\(\[path\]\)/);
  assert.match(workspace, /finally \{\s*release\(\);/);
  assert.match(editor, /isFilePathHeld\(path\)/);
  assert.match(shortcuts, /Clear the Commands terminal log/);
  assert.equal(shortcuts.includes('Cards terminal log'), false);
});

test('markdown preview toggler renders inside markdown file editors', () => {
  assert.equal(isMarkdownPath('README.md'), true);
  assert.equal(isMarkdownPath('docs/PLAN.MARKDOWN'), true);
  assert.equal(isMarkdownPath('src/main.ts'), false);
  const editor = readFileSync(join(root, 'src/components/FileEditor.tsx'), 'utf8');
  const header = readFileSync(join(root, 'src/components/FileEditorHeader.tsx'), 'utf8');
  const preview = readFileSync(join(root, 'src/components/FileMarkdownPreview.tsx'), 'utf8');
  assert.match(header, /data-file-markdown-toggle/);
  assert.match(header, /aria-pressed=\{markdownPreview\}/);
  assert.match(header, /markdownPreview \? 'Edit' : 'Preview'/);
  assert.match(editor, /isMarkdownPath\(path\)/);
  assert.match(editor, /<FileMarkdownPreview path=\{path\} markdown=\{previewText\}/);
  assert.match(editor, /<FileEditorHeader/);
  assert.match(preview, /ReactMarkdown remarkPlugins=\{\[remarkGfm\]\}/);
  assert.match(preview, /data-file-markdown-preview=\{path\}/);
});

test('function rows single-click scope and double-click open the highlighted file range', () => {
  const read = (relative) => readFileSync(join(root, relative), 'utf8');
  const row = read('src/explorer/FunctionList.tsx');
  assert.match(row, /onClick=\{\(\) => onSelect\(fn\.id\)\}/);
  assert.match(row, /onDoubleClick=\{\(\) => onOpen\?\.\(fn\.id\)\}/);
  assert.equal(row.includes('onDoubleClick={() => onSelect'), false);
  const tree = read('src/explorer/ModuleTree.tsx');
  assert.match(tree, /onClick=\{\(\) => onOpenFile\?\.\(node\.path\)\}/);
  assert.match(tree, /onOpen={onOpenFunction}/);
  const explorer = read('src/explorer/Explorer.tsx');
  const results = read('src/explorer/ExplorerSearchResults.tsx');
  assert.match(explorer, /<ExplorerSearchResults/);
  assert.match(results, /onOpen=\{onOpenFunction\}/);
  const app = read('src/App.tsx');
  assert.match(app, /const openFunctionInEditor = useCallback/);
  assert.match(app, /openFileAt\(fn\.filePath, revealForFunction\(fn\)\)/);
  assert.match(app, /onOpenFunction=\{openFunctionInEditor\}/);
  const surface = read('src/files/FileEditorSurface.tsx');
  assert.match(surface, /reveal=\{reveal\}/);
  const fn = {
    id: 'fn_get',
    line: 9,
    sourceCode: 'function getAccessRequests() {\n  return [];\n}',
    steps: [],
  };
  assert.deepEqual(functionLineRange(fn), { startLine: 9, endLine: 11 });
  assert.deepEqual(revealForFunction(fn), {
    fnId: 'fn_get',
    startLine: 9,
    endLine: 11,
  });
  assert.deepEqual(
    functionLineRange({ line: 4, sourceCode: '', steps: [{ line: 5, endLine: 8 }] }),
    { startLine: 4, endLine: 8 }
  );

  const editor = read('src/components/FileEditor.tsx');
  const decorations = read('src/components/fileEditorDecorations.ts');
  const support = read('src/components/fileEditorSupport.ts');
  assert.match(editor, /revealEditorRange\(view, reveal\)/);
  assert.match(decorations, /cm-fn-highlight-line/);
  assert.match(decorations, /setFunctionHighlight/);
  assert.match(decorations, /scrollIntoView/);
  assert.match(support, /functionHighlightExtension\(\)/);
  assert.match(support, /backgroundColor: 'rgb\(var\(--warn\) \/ 0\.10\)'/);
  assert.match(app, /fn=\{selectedFn \?\? null\}/);
});

test('detached editor selection stays locked without stale rollback', () => {
  assert.equal(shouldAcceptWorkspaceStamp(200, 100), false);
  assert.equal(shouldAcceptWorkspaceStamp(100, 200), true);
  assert.equal(shouldAcceptWorkspaceStamp(200, 200), true);
  assert.equal(nextWorkspaceStamp(100, 50), 101);
  assert.equal(nextWorkspaceStamp(100, 500), 500);
  const read = (relative) => readFileSync(join(root, relative), 'utf8');
  const app = read('src/App.tsx');
  const bridge = read('src/state/useWorkspacePanelBridge.ts');
  const hook = read('src/state/useWorkspaceSync.ts');
  const sync = read('src/state/panelSync.ts');
  assert.match(app, /useWorkspacePanelBridge\(\{/);
  assert.match(app, /reveal: editorReveal/);
  assert.match(app, /const current = selectedIdRef\.current;/);
  assert.match(bridge, /state\.selectedId !== selectedIdRef\.current/);
  assert.match(bridge, /onOpenRemoteFile\(state\.openFile, state\.reveal\)/);
  assert.match(hook, /shouldAcceptWorkspaceStamp\(stampRef\.current, message\.state\.stamp\)/);
  assert.match(hook, /reply: true/);
  assert.match(hook, /syncedRef = useRef\(!panelWindow\)/);
  assert.match(hook, /message\.type === 'quote-range'/);
  assert.equal(hook.includes('if (!PANEL_WINDOW) return;'), false);
  assert.match(sync, /openFile: string \| null/);
  assert.match(sync, /reveal: EditorReveal \| null/);
  assert.match(sync, /stamp: number/);
  assert.match(sync, /shouldAcceptWorkspaceStamp/);
  const workspace = read('src/files/useFileWorkspace.ts');
  assert.match(workspace, /syncFileTarget/);
  assert.match(workspace, /setEditorReveal\(reveal/);
});

test('fold gutter arrows replace line numbers in place on hover', () => {
  const read = (relative) => readFileSync(join(root, relative), 'utf8');
  const gutter = read('src/components/fileEditorGutter.ts');
  const support = read('src/components/fileEditorSupport.ts');
  assert.match(gutter, /class: 'cm-fn-line-gutter'/);
  assert.match(gutter, /cm-fn-line-number/);
  assert.match(gutter, /cm-fn-fold-arrow/);
  assert.match(gutter, /get elementClass\(\): string/);
  assert.match(gutter, /codeFolding\(\)/);
  assert.match(support, /gridArea: '1 \/ 1'/);
  assert.match(support, /\.cm-fn-line-gutter:hover \.cm-fn-foldable \.cm-fn-fold-arrow/);
  assert.match(support, /\.cm-fn-folded \.cm-fn-fold-arrow/);
  assert.match(support, /fontVariantNumeric: 'tabular-nums'/);
  assert.equal(support.includes('lineNumbers()'), false);
  assert.equal(support.includes('foldGutter()'), false);
  assert.equal(gutter.includes('"cm-foldGutter"'), false);
});

test('highlighted editor ranges quote into shared assistant and live operator context', () => {
  const content = 'a\nb\nc\nd';
  const quote = quoteRangeFromSelection('doc.ts', content, 2, 6);
  assert.deepEqual(quote, {
    id: 'doc.ts:2-3',
    path: 'doc.ts',
    startLine: 2,
    endLine: 3,
    text: 'b\nc\n',
  });
  assert.deepEqual(quoteRangeFromSelection('doc.ts', content, 0, 1), {
    id: 'doc.ts:1-1',
    path: 'doc.ts',
    startLine: 1,
    endLine: 1,
    text: 'a',
  });
  assert.equal(quoteRangeFromSelection('doc.ts', content, 2, 2), null);
  assert.equal(normalizeQuotedRange(null), null);
  assert.equal(normalizeQuotedRange({ path: '', text: 'x', startLine: 1, endLine: 1 }), null);
  const updated = mergeQuotedRange([quote], { ...quote, text: 'b\nc' });
  assert.equal(updated.length, 1);
  assert.equal(updated[0].text, 'b\nc');
  assert.equal(quotedRangeLabel(quote), 'doc.ts:2-3');
  assert.match(quotedRangesPrompt([quote]), /Quoted file ranges attached by the user:/);
  assert.match(quotedRangesPrompt([quote]), /b\nc\n/);
  assert.deepEqual(toQuotedRanges([quote]), [
    { id: 'doc.ts:2-3', path: 'doc.ts', startLine: 2, endLine: 3, text: 'b\nc\n' },
  ]);
  const commented = { ...quote, comment: '  explain this branch  ' };
  assert.equal(normalizeQuotedRange(commented)?.comment, 'explain this branch');
  assert.match(quotedRangesPrompt([commented]), /User comment: explain this branch/);
  assert.deepEqual(toQuotedRanges([commented]), [
    {
      id: 'doc.ts:2-3',
      path: 'doc.ts',
      startLine: 2,
      endLine: 3,
      text: 'b\nc\n',
      comment: 'explain this branch',
    },
  ]);
  assert.equal('comment' in toQuotedRanges([quote])[0], false);
  assert.deepEqual(toQuotedRanges([]), []);
  assert.equal(removeQuotedRange(updated, quote.id).length, 0);
  let many = [];
  for (let index = 0; index < QUOTED_RANGE_LIMIT + 2; index += 1) {
    many = mergeQuotedRange(many, {
      id: `doc.ts:${index + 1}-${index + 1}`,
      path: 'doc.ts',
      startLine: index + 1,
      endLine: index + 1,
      text: `line ${index + 1}`,
    });
  }
  assert.equal(many.length, QUOTED_RANGE_LIMIT);

  const read = (relative) => readFileSync(join(root, relative), 'utf8');
  const editor = read('src/components/FileEditor.tsx');
  const action = read('src/components/FileEditorQuoteAction.tsx');
  const support = read('src/components/fileEditorSupport.ts');
  const provider = read('src/assistant/AssistantProvider.tsx');
  const chips = read('src/assistant/ComposerContextChips.tsx');
  const composer = read('src/assistant/AssistantComposer.tsx');
  const hud = read('src/assistant/LiveOperatorHud.tsx');
  const app = read('src/App.tsx');
  assert.match(editor, /assistant\.addQuotedRange\(\{ \.\.\.quoteRange, comment \}\)/);
  assert.match(editor, /quoteRangeFromSelection\(/);
  assert.match(action, /data-quote-to-assistant/);
  assert.match(action, /data-quote-comment/);
  assert.match(action, /Add comment/);
  assert.match(action, /Quote to Assistant/);
  assert.match(chips, /range\.comment/);
  assert.match(chips, /data-quoted-range-comment/);
  assert.match(support, /key: 'Mod-Shift-l'/);
  assert.match(provider, /quotedRanges,/);
  assert.match(provider, /toQuotedRanges\(activeQuotes\)/);
  assert.match(provider, /quotedRanges: requestQuotes/);
  assert.equal(provider.includes('quotedRangesPrompt('), false);
  // Fresh per-message state: include clears on send/selection/explicit target
  // and agentFocus clears when the selected function moves.
  assert.match(provider, /focusStaleForSelection\(current, fn\?\.id\)/);
  assert.match(provider, /assistantFocusText\(activeMentions, agentFocus, screenSnapshot\)/);
  assert.ok((provider.match(/setInclude\(\[\]\)/g) ?? []).length >= 4);
  assert.match(provider, /setInclude\(\(current\) => \(current\.length \? current : activeInclude\)\)/);
  assert.match(provider, /broadcastWorkspaceMessage\(\{ type: 'quote-range'/);
  assert.match(provider, /fnscope:quote-range/);
  assert.match(provider, /onRevealQuote\?\.\(\)/);
  assert.match(provider, /onRevealQuote/);
  assert.match(chips, /data-quoted-range-chip=\{range\.id\}/);
  assert.match(composer, /<ComposerContextChips/);
  assert.match(hud, /<AssistantComposer/);
  assert.equal(quoteRevealTarget(true), 'operator');
  assert.equal(quoteRevealTarget(false), 'assistant');
  const revealHook = read('src/state/useQuoteRevealTarget.ts');
  assert.match(revealHook, /quoteRevealTarget\(liveOperatorEnabled\)/);
  assert.match(revealHook, /if \(assistantOpen\) setAssistantOpen\(false\)/);
  assert.match(revealHook, /dispatchEvent\(new CustomEvent\(LIVE_OPERATOR_OPEN_EVENT\)\)/);
  assert.match(revealHook, /ensureAssistantReachable\(\)/);
  assert.match(app, /useQuoteRevealTarget\(\{/);
  assert.match(app, /onRevealQuote=\{revealQuoteTarget\}/);
  assert.match(hud, /window\.addEventListener\(LIVE_OPERATOR_OPEN_EVENT, onOpen\)/);
  assert.match(hud, /setExpanded\(true\)/);
  assert.equal(LIVE_OPERATOR_OPEN_EVENT, 'fnscope:open-live-operator');
});

test('edge stickers clear an open file-editor drawer', () => {
  const read = (relative) => readFileSync(join(root, relative), 'utf8');
  const app = read('src/App.tsx');
  const hook = read('src/assistant/useDrawerClearance.ts');
  assert.match(app, /useDrawerClearance\(Boolean\(openFile && drawerOpen\)\)/);
  assert.match(app, /<TasksStickerDock[\s\S]*?rightClearance=\{stickerClearance\}/);
  assert.match(app, /<WatcherStickerDock[\s\S]*?rightClearance=\{stickerClearance\}/);
  assert.match(hook, /STICKER_DRAWER_GAP/);
  assert.match(hook, /ws-drawer\[data-open="true"\]/);
  assert.match(hook, /ResizeObserver/);
  assert.match(hook, /data-expanded/);
});

test('watcher session and chat API validate payloads and trim requests', async () => {
  const original = globalThis.fetch;
  const calls = [];
  const bodies = [];
  const payloads = [
    { watcherId: ' w1 ', session: null, messages: [], agentSession: null },
    {
      ok: true,
      watcherId: 'w1',
      session: {
        id: 'as1',
        scopeId: 'project-1',
        createdAt: '',
        updatedAt: '',
        compactionMode: 'deterministic',
        tokenCeiling: 200000,
        focusSeq: 0,
        cultureNotes: '',
      },
      messages: [
        {
          id: 'm2',
          seq: 2,
          ref: 'r2',
          role: 'assistant',
          content: 'later',
          status: 'streaming',
          createdAt: '',
        },
        { id: '', seq: 9, role: 'user', status: 'complete' },
        {
          id: 'm1',
          seq: 1,
          ref: 'r1',
          role: 'user',
          content: ' earlier ',
          status: 'complete',
          origin: ' human ',
          createdAt: '',
        },
      ],
      agentSession: {
        id: 'ags1',
        projectScopeId: 'project-1',
        sessionKind: 'watcher',
        parentSessionId: null,
        parentActionId: null,
        ownerKey: 'watcher:w1',
        engineId: 'opencode',
        externalSessionId: null,
        eventScopeId: 'project-1',
        label: 'Watcher',
        interactionMode: 'read_only',
        model: null,
        thinking: null,
        status: 'idle',
        createdAt: '',
        updatedAt: '',
      },
    },
    { watcherId: 'w1', session: {}, messages: [] },
    { watcherId: 'w1', messages: [] },
  ];
  globalThis.fetch = async (url, init) => {
    calls.push([String(url), init?.method ?? 'GET']);
    bodies.push(init?.body ? JSON.parse(String(init.body)) : undefined);
    const next = payloads.shift();
    return new Response(JSON.stringify(next), {
      status: 200,
      headers: { 'content-type': 'application/json' },
    });
  };
  try {
    const scope = { id: 'project-1', compatibility: false };

    const empty = await fetchWatcherSession(scope, ' w1 ');
    assert.equal(empty.watcherId, 'w1');
    assert.equal(empty.session, null);
    assert.equal(empty.agentSession, null);
    assert.deepEqual(empty.messages, []);

    const chat = await sendWatcherChat(scope, ' w1 ', '  hello  ');
    assert.equal(chat.ok, true);
    assert.equal(chat.session.id, 'as1');
    assert.equal(chat.agentSession.ownerKey, 'watcher:w1');
    assert.deepEqual(
      chat.messages.map((message) => message.seq),
      [1, 2]
    );
    assert.equal(chat.messages[0].content, ' earlier ');
    assert.equal(chat.messages[0].origin, 'human');
    assert.equal(chat.messages[1].status, 'streaming');

    assert.deepEqual(calls, [
      ['/api/scopes/project-1/watchers/w1/session', 'GET'],
      ['/api/scopes/project-1/watchers/w1/chat', 'POST'],
    ]);
    assert.deepEqual(bodies, [undefined, { message: 'hello' }]);

    await assert.rejects(() => fetchWatcherSession(scope, 'w1'), /malformed watcher session/);
    await assert.rejects(() => sendWatcherChat(scope, 'w1', 'again'), /watcher chat response/);

    await assert.rejects(() => fetchWatcherSession(scope, '  '), /watcher id is required/);
    await assert.rejects(() => sendWatcherChat(scope, 'w1', '   '), /watcher message is required/);
    const compat = await fetchWatcherSession({ id: 'project-1', compatibility: true }, 'w1');
    assert.deepEqual(compat, {
      watcherId: 'w1',
      session: null,
      messages: [],
      agentSession: null,
    });
    await assert.rejects(
      () => sendWatcherChat({ id: 'project-1', compatibility: true }, 'w1', 'hi'),
      /compatibility mode/
    );
    assert.equal(calls.length, 4);
  } finally {
    globalThis.fetch = original;
  }
});

test('agent session events can target an earlier archived turn scope', async () => {
  const original = globalThis.fetch;
  const urls = [];
  globalThis.fetch = async (url) => {
    urls.push(String(url));
    return new Response(
      JSON.stringify({
        scopeId: 's2',
        projected: false,
        events: [{ seq: 1, kind: 'Observation', payload: { note: 'older' }, createdAt: '' }],
      }),
      { status: 200, headers: { 'content-type': 'application/json' } }
    );
  };
  try {
    const scope = { id: 'project-1', compatibility: false };
    const latest = await fetchAgentSessionEvents(scope, 'fs_watch');
    assert.equal(latest.events[0].payload.note, 'older');
    const older = await fetchAgentSessionEvents(scope, 'fs_watch', undefined, {
      scopeId: ' s2 ',
    });
    assert.equal(older.scopeId, 's2');
    assert.deepEqual(urls, [
      '/api/scopes/project-1/sessions/fs_watch/events',
      '/api/scopes/project-1/sessions/fs_watch/events?scopeId=s2',
    ]);
  } finally {
    globalThis.fetch = original;
  }
});

test('watcher workspace dialog, editor and sticker placement follow the locked contract', () => {
  const read = (relative) => readFileSync(join(root, relative), 'utf8');
  const app = read('src/App.tsx');
  const panel = read('src/assistant/AssistantPanel.tsx');
  const watcherSource = (names) =>
    names.map((name) => read(`src/watchers/${name}`)).join('\n');
  const watcherDialogFile = read('src/watchers/WatchersDialog.tsx');
  const dialog = watcherSource([
    'WatchersDialog.tsx',
    'WatcherSidebar.tsx',
    'WatcherSessionTab.tsx',
    'WatcherMessage.tsx',
    'WatcherFindings.tsx',
    'useWatcherWorkspace.ts',
    'useWatcherSession.ts',
    'workspace.ts',
  ]);
  const editor = watcherSource([
    'WatcherProfileEditor.tsx',
    'WatcherToolsField.tsx',
    'useWatcherProfileEditor.ts',
  ]);
  const settings = read('src/ai/AiSettingsDialog.tsx');
  const aiIndex = read('src/ai/index.ts');
  const watchersIndex = read('src/watchers/index.ts');
  const sticker = read('src/watchers/WatcherSticker.tsx');
  const watcherDock = read('src/watchers/WatcherStickerDock.tsx');
  const tasks = read('src/assistant/TasksSticker.tsx');
  const tasksDock = read('src/assistant/TasksStickerDock.tsx');
  const syncHook = read('src/state/useWorkspaceSync.ts');

  // The workspace dialog owns transcript/chat/findings/control routes and keeps panes mounted.
  assert.match(
    watcherDialogFile,
    /import \{ watcherDisplayFindings, watcherModeLabel \} from '\.\/rules'/
  );
  assert.match(watcherDialogFile, /import Badge from '\.\.\/components\/Badge'/);
  assert.match(
    watcherDialogFile,
    /import \{ Eye, Loader2, Play, Plus, RotateCcw, X \} from 'lucide-react'/
  );
  assert.match(watcherDialogFile, /^\s*openSessionId,$/m);
  assert.match(dialog, /fetchWatcherSession\(scope, selectedId/);
  assert.match(dialog, /sendWatcherChat\(scope, selectedId/);
  assert.match(dialog, /fetchScopeWatchers\(scope/);
  assert.match(dialog, /fetchScopeFindings\(scope/);
  assert.match(dialog, /resetScopeWatcher\(scope/);
  assert.match(dialog, /runScopeWatcher\(scope/);
  assert.match(dialog, /data-watcher-dialog/);
  assert.match(dialog, /data-watcher-transcript/);
  assert.match(dialog, /data-watcher-chat/);
  assert.match(dialog, /formatGeneratedAt\(message\.createdAt\)/);
  assert.match(dialog, /<time dateTime=\{message\.createdAt\}/);
  assert.match(dialog, /fnscope:open-session/);
  assert.match(dialog, /hidden=\{tab !== 'session'\}/);
  assert.match(dialog, /hidden=\{!creating && tab !== 'profile'\}/);
  assert.match(dialog, /const sessionTabActive = !creating && tab === 'session'/);
  assert.match(dialog, /const profileTabActive = creating \|\| tab === 'profile'/);
  assert.match(dialog, /active \? 'flex' : 'hidden'/);
  assert.match(dialog, /profileTabActive \? 'flex' : 'hidden'/);
  assert.match(dialog, /<WatcherProfileEditor/);
  assert.match(dialog, /assistantModel=\{aiSettings\?\.model \?\? ''\}/);
  assert.match(dialog, /assistantThinking=\{aiSettings\?\.thinking \?\? ''\}/);
  assert.match(dialog, /postAssistantActivity\(scope, 'typing'\)/);
  assert.match(dialog, /chatTypingPingAt\.current < 1500/);
  assert.match(dialog, /parseWatcherVerdictMessage\(message\.content\)/);
  assert.match(dialog, /data-watcher-verdict-card=\{verdictCard\.verdict\}/);
  assert.match(dialog, /data-watcher-verdict-fallback/);
  assert.match(dialog, /watcherVerdictLabel\('halt'\)/);
  assert.match(dialog, /broadcastWorkspaceMessage\(\{ type: 'open-session', sessionId: openSessionId \}\)/);
  assert.equal(dialog.includes('WatcherSettings'), false);

  // The editor exposes every engine choice and drops the stale built-in-only gate.
  assert.match(editor, /watcherEngineChoices\(engines, draft\.engineId\)/);
  assert.match(
    editor,
    /Watcher turns stay read-only on the selected engine and fail closed\./
  );
  assert.match(editor, /MUTATING_WATCHER_TOOLS\.map/);
  assert.match(editor, /data-watcher-locked-tool=\{tool\}/);
  assert.equal(editor.includes('D-75'), false);
  assert.equal(editor.includes('Only Built-in'), false);

  // AI Settings only shortcuts into the manager instead of owning a duplicate pane.
  assert.match(settings, /onOpenWatchers\?: \(watcherId\?: string\) => void/);
  assert.match(settings, /onOpenWatchers\(\)/);
  assert.match(settings, /Open Watchers/);
  assert.equal(settings.includes('WatcherSettings'), false);
  assert.equal(aiIndex.includes('WatchersDialog'), false);
  assert.match(watchersIndex, /export \{ default as WatchersDialog \} from '\.\/WatchersDialog'/);
  assert.match(
    watchersIndex,
    /export \{ default as WatcherStickerDock \} from '\.\/WatcherStickerDock'/
  );

  // App owns dialog state and renders floating/pop-out stickers inside the assistant surface.
  assert.match(app, /import \{ WatchersDialog, WatcherStickerDock \} from '\.\/watchers'/);
  assert.match(app, /const \[watchersOpen, setWatchersOpen\] = useState\(false\)/);
  assert.match(app, /<WatchersDialog/);
  assert.match(app, /onOpenWatchers=\{openWatchersDialog\}/);
  assert.match(app, /stickers=\{inlineAssistantStickers\}/);
  assert.match(app, /!PANEL_WINDOW && scope && panels\.assistant\.mode === 'docked'/);
  assert.match(app, /PANEL_WINDOW === 'assistant'/);
  assert.match(syncHook, /message\.type === 'open-session'/);
  assert.match(syncHook, /fnscope:open-session/);
  assert.match(syncHook, /sessionId: message\.sessionId/);

  // The panel carries inline stickers and listens for open-session requests.
  assert.match(panel, /stickers\?: React\.ReactNode/);
  assert.match(
    panel,
    /className="relative flex h-full w-full flex-col overflow-hidden bg-surface"/
  );
  assert.match(panel, /\{stickers\}/);
  assert.match(panel, /window\.addEventListener\('fnscope:open-session', onOpenSession\)/);
  assert.match(panel, /fetchWatcherSession\(scope, watcherId/);
  assert.match(panel, /hydrateWatcherTurns\(payload\)/);
  assert.match(panel, /scopeId: `s\$\{seq\}`/);
  assert.match(panel, /data-watcher-session-transcript/);
  assert.match(panel, /sessionIsTerminal\(viewingSession\.status\)/);

  // Both compact stickers share placement geometry and docks forward inline mode.
  const drag = read('src/assistant/stickerDrag.ts');
  assert.match(sticker, /useStickerDrag/);
  assert.match(sticker, /summary\.alert/);
  assert.match(sticker, /summary\.running/);
  assert.match(sticker, /summary\.paused/);
  assert.match(sticker, /countdown paused/);
  assert.equal(sticker.includes('summary.active'), false);
  assert.match(sticker, /data-watcher-sticker-placement=\{layout\.placement\}/);
  assert.match(sticker, /data-watcher-sticker-target=\{watcherStickerTargetId\(rows\) \?\? ''\}/);
  assert.equal(sticker.includes('onOpenAssistant'), false);
  assert.equal(sticker.includes('WatcherSettings'), false);
  assert.match(watcherDock, /<WatcherSticker/);
  assert.match(watcherDock, /inline=\{inline\}/);
  assert.match(tasks, /useStickerDrag/);
  assert.match(tasks, /data-tasks-sticker-placement=\{layout\.placement\}/);
  assert.match(tasksDock, /<TasksSticker/);
  assert.match(tasksDock, /inline=\{inline\}/);
  assert.match(drag, /stickerPlacementLayout/);
  assert.match(drag, /fnscope-sticker-position:/);
  assert.match(drag, /onClickCapture/);
  assert.ok(
    sticker.indexOf('useStickerDrag') < sticker.indexOf('if (!rows.length) return null'),
    'the watcher sticker hook must run before its empty-row return'
  );
  assert.ok(
    tasks.indexOf('useStickerDrag') < tasks.indexOf('if (!tasks.length) return null'),
    'the tasks sticker hook must run before its empty-list return'
  );
});

// --- assistant UI upgrade: pure stream formatting, header, inspection, modal ---

const streamFormat = await bundle('src/assistant/streamFormat.ts', 'stream-format');
const groupSummary = await bundle('src/assistant/groupSummary.ts', 'group-summary');
const assistantHeader = await bundle('src/assistant/header.ts', 'assistant-header');
const blueprintInspect = await bundle('src/blueprints/blueprintInspect.ts', 'blueprint-inspect');

test('assistant stream verbs drop Run, align durations and keep flags dim', () => {
  assert.deepEqual(streamFormat.normalizeToolVerb('Run  read'), {
    verb: 'Read',
    target: '',
    flags: [],
    raw: 'Run  read',
  });
  assert.equal(streamFormat.normalizeToolVerb('Run  edit').verb, 'Edit');
  assert.equal(streamFormat.normalizeToolVerb('Run  write').verb, 'Write');
  assert.equal(streamFormat.normalizeToolVerb('Run  grep').verb, 'Grep');
  const read = streamFormat.normalizeToolVerb('Read  src/a.ts offset=10 limit=20');
  assert.equal(read.verb, 'Read');
  assert.equal(read.target, 'src/a.ts');
  assert.deepEqual(read.flags, ['offset=10', 'limit=20']);
  const shell = streamFormat.normalizeToolVerb('Shell  npm test 2>&1 | Select-Object -Last 40');
  assert.equal(shell.verb, 'Shell');
  assert.equal(shell.target, 'npm test 2>&1 | Select-Object -Last 40');
  assert.deepEqual(shell.flags, []);
  assert.equal(streamFormat.normalizeToolVerb('Blueprint  upsertSchema Wallet').target, 'upsertSchema Wallet');

  assert.equal(streamFormat.formatDuration(undefined), '');
  assert.equal(streamFormat.formatDuration(0), '');
  assert.equal(streamFormat.formatDuration(420), '0.4s');
  assert.equal(streamFormat.formatDuration(4200), '4.2s');
  assert.equal(streamFormat.formatDuration(29000), '29s');
  assert.equal(streamFormat.shouldShowThoughtDuration(1000), false);
  assert.equal(streamFormat.shouldShowThoughtDuration(1500), false);
  assert.equal(streamFormat.shouldShowThoughtDuration(1501), true);
  assert.equal(streamFormat.shouldShowThoughtDuration(1000, true), true);
});

test('file badges, unified diffs and token segments stay deterministic', () => {
  assert.equal(streamFormat.fileTypeBadge('ui/src/app.tsx'), 'TSX');
  assert.equal(streamFormat.fileTypeBadge('crates/x/src/lib.rs'), 'RS');
  assert.equal(streamFormat.fileTypeBadge('docs/README.md'), 'MD');
  assert.equal(streamFormat.fileTypeBadge('ui/src/main.ts'), 'TS');
  assert.deepEqual(streamFormat.splitFilePath('src/assistant/watcher.ts'), {
    dir: 'src/assistant/',
    name: 'watcher.ts',
  });
  assert.equal(
    streamFormat.isNewFileChange({ path: 'a.ts', added: 3, removed: 0, diff: '+a\n+b' }),
    false
  );
  assert.equal(
    streamFormat.isNewFileChange({ path: 'a.ts', added: 3, removed: 0, diff: '+a', created: true }),
    true
  );

  const paired = streamFormat.tokenSegments('const dotTone = summary.tone === err', 'const dotTone = summary.alert');
  assert.equal(paired.removed.map((part) => part.text).join(''), 'const dotTone = summary.tone === err');
  assert.equal(paired.added.map((part) => part.text).join(''), 'const dotTone = summary.alert');
  assert.ok(paired.removed.some((part) => !part.changed && part.text.includes('summary')));
  assert.ok(paired.added.some((part) => part.changed && part.text.includes('alert')));

  const rows = streamFormat.parseUnifiedDiff(
    '@@ -26,4 +26,4 @@\n const layout = x;\n-const dotTone = summary.tone === err\n+const dotTone = summary.alert\n ? bg-err\n'
  );
  assert.equal(rows[0].type, 'hunk');
  assert.equal(rows[1].type, 'context');
  assert.equal(rows[1].oldLine, 26);
  assert.equal(rows[1].newLine, 26);
  const del = rows.find((row) => row.type === 'del');
  const add = rows.find((row) => row.type === 'add');
  assert.equal(del.oldLine, 27);
  assert.equal(add.newLine, 27);
  assert.equal(del.segments.map((part) => part.text).join(''), del.text);
  assert.equal(add.segments.map((part) => part.text).join(''), add.text);
  assert.ok(add.segments.some((part) => part.changed));
  assert.ok(add.segments.some((part) => !part.changed));
});

test('search, shell failure and test-runner output parse into structured rows', () => {
  const searchStep = {
    id: 's1',
    kind: 'Observation',
    label: 'Grep  export function appendAudit',
    state: 'done',
    output: JSON.stringify({
      pattern: 'export function appendAudit',
      scope: 'src',
      glob: '*.ts',
      matches: [
        { path: 'src/a.ts', line: 12, text: 'export function appendAudit() {}' },
        { path: 'src/b.ts', line: 4, text: 'export function appendAuditAgain() {}' },
      ],
      count: 2,
    }),
  };
  const run = streamFormat.parseSearchRun(searchStep);
  assert.equal(run.pattern, 'export function appendAudit');
  assert.equal(run.scope, 'src');
  assert.equal(run.glob, '*.ts');
  assert.equal(run.count, 2);
  assert.equal(run.matches.length, 2);
  assert.equal(run.matches[0].line, 12);

  const shellSearch = streamFormat.parseSearchRun({
    id: 's2',
    kind: 'Observation',
    label: 'Shell  Select-String -Path ui/src/a.ts -Pattern "foo"',
    state: 'failed',
    output: JSON.stringify({ shellId: '', command: 'Select-String -Path ui/src/a.ts -Pattern "foo"', output: 'ui/src/a.ts:9:const foo = 1;', exitCode: 1 }),
  });
  assert.equal(shellSearch, null, 'shell rows remain shell blocks, not grep rows');

  const failedView = streamFormat.parseShellRun({
    id: 's3',
    kind: 'Observation',
    label: 'Shell  Select-String -Path ui/src/test-lib.mjs -Pattern "["',
    state: 'failed',
    output: JSON.stringify({
      shellId: '',
      command: 'Select-String -Path ui/src/test-lib.mjs -Pattern "["',
      output: 'Invalid regex syntax near column 14',
      exitCode: 1,
    }),
  });
  assert.equal(failedView.failed, true);
  assert.equal(failedView.exitCode, 1);
  assert.equal(failedView.errorLine, 'Invalid regex syntax near column 14');
  assert.equal(streamFormat.isTestCommand('npm test 2>&1 | Select-Object -Last 40'), true);
  assert.equal(streamFormat.isTestCommand('node --test test/cancellation.test.ts'), true);
  assert.equal(streamFormat.isTestCommand('ls -la'), false);

  const output = [
    'node.exe : npm error',
    'At line:1 char:1',
    '+ npm test 2>&1 | Select-Object -Last 40',
    '+ ~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~',
    '    + CategoryInfo          : NotSpecified: (...) [], RemoteException',
    '    + FullyQualifiedErrorId : NativeCommandError',
    '',
    '✔ rbacService permissions and threshold checks (268.4ms)',
    '✔ approvalOverrideService request and decision workflow (16ms)',
    '✔ auditLogService immutable logging and sanitization (14ms)',
    '✔ idempotencyService replay and conflict prevention (12ms)',
    '✖ eventCancellation queues org notification (41ms)',
    '  expected: notified = true',
    '  received: notified = false',
    'ℹ tests 5',
    'ℹ pass 4',
    'ℹ fail 1',
  ].join('\n');
  const model = streamFormat.parseTestOutput(output);
  assert.equal(model.recognized, true);
  assert.equal(model.passed, 4);
  assert.equal(model.failed, 1);
  assert.equal(model.rows.length, 5);
  assert.ok(model.wrappers.length >= 5);
  assert.ok(model.wrappers.some((line) => line.includes('NativeCommandError')));
  const failedRow = model.rows.find((row) => row.status === 'failed');
  assert.equal(failedRow.name, 'eventCancellation queues org notification');
  assert.equal(failedRow.durationMs, 41);
  assert.equal(failedRow.expected, 'notified = true');
  assert.equal(failedRow.received, 'notified = false');
  assert.equal(streamFormat.testValueSegments(failedRow.received).some((part) => part.tone === 'err' && part.text === 'false'), true);
});

test('group summaries count commands, searches, failures and edited files', () => {
  const steps = [
    { id: 'a', kind: 'Observation', label: 'Shell  npm test', state: 'done', durationMs: 4200, shell: { id: '', command: 'npm test', output: 'ok', exitCode: 0 } },
    { id: 'b', kind: 'Observation', label: 'Shell  Select-String "["', state: 'failed', durationMs: 300, shell: { id: '', command: 'Select-String "["', output: 'bad regex', exitCode: 1 } },
    { id: 'c', kind: 'Observation', label: 'Grep  foo', state: 'done', durationMs: 400, output: JSON.stringify({ pattern: 'foo', scope: 'src', matches: [], count: 3 }) },
    { id: 'd', kind: 'Observation', label: 'Read  src/a.ts', state: 'done', durationMs: 100 },
    { id: 'e', kind: 'Observation', label: 'Edit  src/a.ts', state: 'done', durationMs: 200, file: { path: 'src/a.ts', added: 2, removed: 1, diff: '@@ -1 +1 @@\n-a\n+b' } },
    { id: 'f', kind: 'Observation', label: 'Write  src/new.ts', state: 'done', durationMs: 100, file: { path: 'src/new.ts', added: 3, removed: 0, diff: '+a', created: true } },
  ];
  const summary = groupSummary.summarizeGroup(steps);
  assert.equal(
    summary.text,
    'Edited 1 file · Wrote 1 file · Ran 2 commands · 1 search · Read 1 file · 1 failed'
  );
  assert.equal(summary.parts.find((part) => part.tone === 'err').text, '1 failed');
  assert.equal(summary.durationMs, 5300);

  const codeSummary = groupSummary.summarizeGroup([
    { id: 't', kind: 'ThoughtCompleted', label: 'Thought', state: 'done', durationMs: 50 },
    { id: 'r1', kind: 'Observation', label: 'Code run', tool: 'code.run', state: 'done', durationMs: 93 },
    { id: 'r2', kind: 'Observation', label: 'Code run', tool: 'code.run', state: 'done', durationMs: 66 },
    { id: 'q', kind: 'Observation', label: 'Question asked', tool: 'question.ask', state: 'done', durationMs: 10 },
  ]);
  assert.equal(codeSummary.text, 'Ran 2 code runs · Used 1 tool');
  const thoughtsOnly = groupSummary.summarizeGroup([
    { id: 't', kind: 'ThoughtCompleted', label: 'Thought', state: 'done', durationMs: 50 },
  ]);
  assert.equal(thoughtsOnly.text, '1 thought');
  const streamSource = readFileSync(join(root, 'src/assistant/AssistantStream.tsx'), 'utf8');
  assert.match(streamSource, /data-scope-group=\{label\} className="sticky top-0 z-10/);
});

test('assistant header helpers build the pill, strip copy and relative times', () => {
  assert.equal(
    assistantHeader.sessionPillSummary({ engineName: 'OpenCode', modeLabel: 'Both', sessionCount: 5 }),
    'OpenCode · Both · 5'
  );
  assert.equal(
    assistantHeader.sessionPillSummary({ engineName: 'OpenCode', modeLabel: 'MCP', sessionCount: 0 }),
    'OpenCode · MCP'
  );
  assert.deepEqual(assistantHeader.assistantHeaderLabel('applyToFranchise', 'Hospitality'), {
    target: 'applyToFranchise()',
    project: 'Hospitality',
    full: 'applyToFranchise() · Hospitality',
  });
  assert.deepEqual(assistantHeader.assistantHeaderLabel(null, 'Hospitality'), {
    target: 'Hospitality',
    project: '',
    full: 'Hospitality',
  });
  assert.equal(assistantHeader.engineVersionLabel('1.19.5'), 'v1.19.5');
  assert.equal(assistantHeader.engineVersionLabel('v1.19.5'), 'v1.19.5');

  const base = { inspection: null, inspecting: false, error: null, steps: 16, callers: 0 };
  const notRun = assistantHeader.blueprintStripSummary(base);
  assert.equal(notRun.status, 'Not run');
  assert.equal(notRun.metric, '16 steps · 0 callers');
  assert.equal(notRun.label, 'Blueprint · Not run · 16 steps · 0 callers');
  assert.equal(assistantHeader.blueprintStripSummary({ ...base, inspecting: true }).status, 'Inspecting…');
  assert.equal(
    assistantHeader.blueprintStripSummary({
      ...base,
      inspection: { issues: [], checked: { schemas: 0, drafts: 0, edges: 0, rules: 5 }, unreviewedChanges: 0, activeAnnotations: 0 },
    }).status,
    'Ready'
  );
  const withIssue = assistantHeader.blueprintStripSummary({
    ...base,
    inspection: {
      issues: [{ id: 'x', rule: 'schema-empty', severity: 'error', title: 'Empty schema', detail: 'd', targetKind: 'schema', targetId: 's', autoFixable: false }],
      checked: { schemas: 1, drafts: 0, edges: 0, rules: 5 },
      unreviewedChanges: 0,
      activeAnnotations: 0,
    },
  });
  assert.equal(withIssue.status, '1 issue');
  assert.equal(withIssue.tone, 'err');

  const now = Date.parse('2026-12-27T12:00:00Z');
  assert.equal(assistantHeader.relativeSessionTime('2026-12-27T10:00:00Z', now), '2h ago');
  assert.equal(assistantHeader.relativeSessionTime('2026-12-26T12:00:00Z', now), '1d ago');
  assert.equal(assistantHeader.relativeSessionTime('', now), '');
  assert.deepEqual(assistantHeader.ASSISTANT_TOOL_MODES, ['mcp', 'both', 'cli', 'code']);
});

test('blueprint inspection normalizer drops unknown rules and partitions auto-fix and review', () => {
  const inspection = blueprintInspect.normalizeBlueprintInspection({
    issues: [
      {
        id: 'draft-edge-dangling:dfn_load:fse_bad',
        rule: 'draft-edge-dangling',
        severity: 'error',
        title: 'Dangling draft edge',
        detail: 'Edge reads targets sch_gone.',
        targetKind: 'draft',
        targetId: 'dfn_load',
        targetName: 'loadWallet',
        anchor: { afterStep: 'stp_1' },
        autoFixable: true,
        patch: { resource: 'draft', id: 'dfn_load', body: { id: 'dfn_load', edges: [] } },
      },
      {
        id: 'schema-empty:sch_empty',
        rule: 'schema-empty',
        severity: 'warning',
        title: 'Empty schema',
        detail: 'AuditEvent has no fields.',
        targetKind: 'schema',
        targetId: 'sch_empty',
        targetName: 'AuditEvent',
        autoFixable: false,
      },
      {
        id: 'invented:bucket',
        rule: 'invented-bucket',
        severity: 'error',
        title: 'Nope',
        detail: 'Nope',
        targetKind: 'schema',
        targetId: 'x',
        autoFixable: false,
      },
      {
        id: 'bad-patch',
        rule: 'annotations-active',
        severity: 'info',
        title: 'Active annotations',
        detail: '1 active annotation.',
        targetKind: 'project',
        targetId: 'scope_demo',
        autoFixable: true,
        patch: { resource: 'table', id: 'x', body: {} },
      },
    ],
    checked: { schemas: 2, drafts: 1, edges: 1, rules: 5 },
    unreviewedChanges: 0,
    activeAnnotations: 1,
  });
  assert.deepEqual(
    inspection.issues.map((issue) => issue.id),
    ['draft-edge-dangling:dfn_load:fse_bad', 'schema-empty:sch_empty', 'bad-patch']
  );
  assert.equal(inspection.issues[0].anchor.afterStep, 'stp_1');
  assert.equal(inspection.issues[2].autoFixable, false, 'missing valid patch clears autoFixable');

  const counts = blueprintInspect.inspectionCounts(inspection.issues);
  assert.equal(counts.total, 3);
  assert.equal(counts.errors, 1);
  assert.equal(counts.warnings, 1);
  assert.equal(counts.info, 1);
  assert.equal(counts.autoFixable, 1);
  assert.equal(counts.needReview, 2);
  const split = blueprintInspect.partitionInspectionIssues(inspection.issues);
  assert.deepEqual(split.autoFixable.map((issue) => issue.id), ['draft-edge-dangling:dfn_load:fse_bad']);
  assert.deepEqual(split.needReview.map((issue) => issue.id), ['schema-empty:sch_empty', 'bad-patch']);
  assert.equal(blueprintInspect.filterInspectionIssues(inspection.issues, 'warning').length, 1);
  assert.equal(blueprintInspect.issueTargetLabel(inspection.issues[0]), 'loadWallet (dfn_load)');
  assert.equal(blueprintInspect.issueTargetLabel(inspection.issues[1]), 'AuditEvent (sch_empty)');
});

test('blueprint inspect API posts scope routes and normalizes fix/annotation payloads', async () => {
  const api = await bundle('src/api.ts', 'blueprint-inspect-api');
  const original = globalThis.fetch;
  const calls = [];
  globalThis.fetch = async (url, init) => {
    calls.push({ url, method: init?.method, body: init?.body ? JSON.parse(init.body) : null });
    if (String(url).endsWith('/blueprint/inspect')) {
      return { ok: true, status: 200, json: async () => ({ issues: [], checked: { schemas: 1, drafts: 0, edges: 0, rules: 5 }, unreviewedChanges: 0, activeAnnotations: 0 }) };
    }
    if (String(url).endsWith('/inspect/fix')) {
      return { ok: true, status: 200, json: async () => ({ inspection: { issues: [], checked: { schemas: 1, drafts: 0, edges: 0, rules: 5 }, unreviewedChanges: 0, activeAnnotations: 0 }, applied: ['a'], skipped: [] }) };
    }
    return {
      ok: true,
      status: 200,
      json: async () => ({
        inspection: { issues: [], checked: { schemas: 1, drafts: 0, edges: 0, rules: 5 }, unreviewedChanges: 0, activeAnnotations: 1 },
        annotations: [{ id: 'annotation_1', targetKind: 'draft', targetId: 'dfn_load', title: 'Dangling draft edge', body: 'Issue key: a', status: 'open', author: 'agent', authorKind: 'agent', anchor: { afterStep: 'stp_1' } }],
        skipped: [],
      }),
    };
  };
  try {
    const scope = { id: 'scope_demo', compatibility: false };
    const inspection = await api.fetchBlueprintInspect(scope);
    assert.equal(inspection.checked.rules, 5);
    const fixed = await api.applyBlueprintInspectFixes(scope, ['a', 'b']);
    assert.deepEqual(fixed.applied, ['a']);
    const annotated = await api.createBlueprintInspectAnnotations(scope, ['a']);
    assert.equal(annotated.annotations[0].authorKind, 'agent');
    assert.equal(annotated.annotations[0].anchor.afterStep, 'stp_1');
    assert.deepEqual(
      calls.map((call) => `${call.method} ${call.url}`),
      [
        'POST /api/scopes/scope_demo/blueprint/inspect',
        'POST /api/scopes/scope_demo/blueprint/inspect/fix',
        'POST /api/scopes/scope_demo/blueprint/inspect/annotations',
      ]
    );
    assert.deepEqual(calls[1].body, { issueIds: ['a', 'b'] });
    let failed = false;
    try {
      await api.fetchBlueprintInspect({ id: 'legacy', compatibility: true });
    } catch {
      failed = true;
    }
    assert.equal(failed, true);
  } finally {
    globalThis.fetch = original;
  }
});

test('side rail helpers show enabled watchers only and hint scroll direction', async () => {
  const { watcherRailSummary, scrollEdges } = await bundle(
    'src/assistant/sideRail.ts',
    'side-rail'
  );
  const rows = [
    { id: 'a', enabled: true },
    { id: 'b', enabled: false },
    { id: 'c', enabled: true, name: 'enabled runner' },
    { id: 'd', enabled: false },
  ];
  const summary = watcherRailSummary(rows);
  assert.deepEqual(summary.visible.map((row) => row.id), ['a', 'c']);
  assert.equal(summary.enabledCount, 2);
  assert.equal(summary.disabledCount, 2);
  assert.equal(summary.total, 4);
  const none = watcherRailSummary([{ id: 'x', enabled: false }]);
  assert.deepEqual(none.visible, []);
  assert.equal(none.enabledCount, 0);
  assert.equal(none.disabledCount, 1);
  assert.equal(none.total, 1);
  const empty = watcherRailSummary([]);
  assert.equal(empty.total, 0);
  assert.equal(empty.enabledCount, 0);
  assert.equal(empty.disabledCount, 0);

  assert.deepEqual(scrollEdges(0, 100, 100), { up: false, down: false });
  assert.deepEqual(scrollEdges(0, 100, 300), { up: false, down: true });
  assert.deepEqual(scrollEdges(100, 100, 300), { up: true, down: true });
  assert.deepEqual(scrollEdges(200, 100, 300), { up: true, down: false });
  assert.deepEqual(scrollEdges(0.5, 100, 101), { up: false, down: false });
  assert.deepEqual(scrollEdges(200.5, 100, 300), { up: true, down: false });
});

test('workspace explorer and assistant rail resizers clamp widths and wire drag/keyboard', async () => {
  const { clampResizableWidth } = await bundle(
    'src/components/resizableWidth.ts',
    'resizable-width'
  );
  const bounds = { min: 200, max: 520, reserve: 200 };
  assert.equal(clampResizableWidth(250, bounds, 1200), 250);
  assert.equal(clampResizableWidth(80, bounds, 1200), 200);
  assert.equal(clampResizableWidth(900, bounds, 1200), 520);
  assert.equal(clampResizableWidth(480, bounds, 600), 400);
  assert.equal(clampResizableWidth(480, bounds, 300), 200);
  assert.equal(clampResizableWidth(Number.NaN, bounds, 1200), 200);
  const railBounds = { min: 200, max: 420, reserve: 280 };
  assert.equal(clampResizableWidth(236, railBounds, 1440), 236);
  assert.equal(clampResizableWidth(600, railBounds, 1440), 420);

  const read = (relative) => readFileSync(join(root, relative), 'utf8');
  const panel = read('src/files/FileWorkspacePanel.tsx');
  const rail = read('src/assistant/AssistantSideRail.tsx');
  const railResizer = read('src/assistant/AssistantRailResizer.tsx');
  const separator = read('src/components/ResizableSeparator.tsx');
  const hook = read('src/components/useResizableWidth.ts');
  const css = read('src/input.css');

  assert.match(panel, /data-detached-file-workspace/);
  assert.match(panel, /aria-label="Explorer"/);
  assert.match(panel, /data-file-workspace-resizer/);
  assert.match(panel, /useResizableWidth\(/);
  assert.match(panel, /EXPLORER_DEFAULT_WIDTH = 250/);
  assert.match(panel, /EXPLORER_MIN_WIDTH = 200/);
  assert.match(panel, /EXPLORER_MAX_WIDTH = 520/);
  assert.match(panel, /maxWidth: 'calc\(100% - 200px\)'/);
  assert.match(panel, /explorerWidth\.handlers/);

  assert.match(rail, /data-assistant-rail/);
  assert.match(rail, /aria-label="Assistant side rail"/);
  assert.match(rail, /w-\[236px\]/);
  assert.match(rail, /data-rail-tasks/);
  assert.match(rail, /data-rail-subagents/);
  assert.match(rail, /data-rail-watchers/);
  assert.match(rail, /data-rail-blueprint/);
  assert.match(rail, /useAssistantRailWidth\(/);
  assert.match(rail, /AssistantRailResizer/);
  assert.match(rail, /railWidth\.width/);

  assert.match(railResizer, /data-assistant-rail-resizer/);
  assert.match(railResizer, /ASSISTANT_RAIL_DEFAULT_WIDTH = 236/);
  assert.match(railResizer, /ASSISTANT_RAIL_MIN_WIDTH = 200/);
  assert.match(railResizer, /ASSISTANT_RAIL_MAX_WIDTH = 420/);
  assert.match(railResizer, /fnscope\.assistantSideRailWidth/);

  assert.match(separator, /role="separator"/);
  assert.match(separator, /aria-orientation="vertical"/);
  assert.match(separator, /tabIndex=\{0\}/);
  assert.match(separator, /aria-valuemin=\{min\}/);
  assert.match(separator, /aria-valuemax=\{max\}/);
  assert.match(separator, /group-hover:bg-accent/);
  assert.match(separator, /group-focus-visible:bg-accent/);

  assert.match(hook, /setPointerCapture\?\.\(event\.pointerId\)/);
  assert.match(hook, /releasePointerCapture\(event\.pointerId\)/);
  assert.match(hook, /event\.key !== 'ArrowLeft' && event\.key !== 'ArrowRight'/);
  assert.match(hook, /onDoubleClick/);
  assert.match(hook, /window\.localStorage\.setItem/);
  assert.match(hook, /try \{/);
  assert.match(hook, /catch \{/);

  assert.match(css, /\.ws-sidebar-resizer \{/);
  assert.match(css, /\.ws-assistant-resizer \{/);
  assert.match(css, /\.ws-drawer-resizer \{/);
  assert.match(css, /\.ws-sidebar-resizer:active::after/);
  assert.match(css, /\.ws-drawer-resizer:active \+ \.ws-drawer/);
});

test('assistant UI upgrade source keeps the header popover, modal guards and responsive column', () => {
  const read = (relative) => readFileSync(join(root, relative), 'utf8');
  const panel = read('src/assistant/AssistantPanel.tsx');
  const header = read('src/assistant/AssistantHeader.tsx');
  const modal = read('src/assistant/BlueprintIssuesModal.tsx');
  const rail = read('src/assistant/AssistantSideRail.tsx');
  const stream = `${read('src/assistant/AssistantStream.tsx')}\n${read('src/assistant/StreamFileCards.tsx')}`;
  const strip = read('src/assistant/LiveStatusStrip.tsx');
  const css = read('src/input.css');
  const app = read('src/App.tsx');

  assert.match(header, /data-session-pill/);
  assert.match(header, /data-assistant-title/);
  assert.equal(header.includes('Assistant options'), false, 'no duplicate ⋯ popover trigger');
  assert.equal(header.includes('MoreHorizontal'), false);
  assert.equal(header.includes('<button\n          type="button"\n          data-assistant-title'), false);
  assert.match(header, /rounded-lg border px-2\.5 text-\[11\.5px\]/);
  assert.match(header, /rounded-lg border border-line-strong bg-panel shadow-2xl/);
  assert.equal(header.includes('rounded-full border px-2.5'), false);
  assert.match(header, /data-session-popover/);
  assert.match(header, /data-tool-mode-switch/);
  assert.match(header, /ASSISTANT_TOOL_MODES\.map/);
  assert.match(header, /toolModeEnvOverrideNote\(true\)/);
  assert.match(header, /data-blueprint-inspect/);
  assert.match(header, /data-blueprint-strip/);
  assert.match(header, /Open trace &amp; logs/);
  assert.match(header, /Viewing/, 'selected session reads as viewing, not running');
  assert.match(header, /data-session-export-menu/);
  assert.match(header, /Clear/);
  assert.match(header, /Dock/);
  assert.match(header, /Settings/);
  assert.match(header, /w-\[336px\] max-w-\[calc\(100%-1rem\)\]/);

  assert.match(modal, /useFocusTrap\(dialogRef, open, requestClose/);
  assert.match(modal, /if \(!busy\) onClose\(\)/);
  assert.match(modal, /aria-modal="true"/);
  assert.match(modal, /data-blueprint-modal/);
  assert.match(modal, /data-blueprint-summary/);
  assert.match(modal, /data-blueprint-recheck/);
  assert.match(modal, /data-blueprint-filter/);
  assert.match(modal, /data-select-all-autofix/);
  assert.match(modal, /data-blueprint-section="auto-fixable"/);
  assert.match(modal, /data-blueprint-section="needs-review"/);
  assert.match(modal, /data-blueprint-apply-fixes/);
  assert.match(modal, /data-blueprint-create-annotations/);
  assert.match(modal, /data-blueprint-annotate/);
  assert.match(modal, /data-blueprint-dismiss/);

  assert.match(panel, /AssistantHeader/);
  assert.match(panel, /AssistantScopeStream/);
  assert.match(panel, /AssistantSideRail/);
  assert.match(panel, /BlueprintIssuesModal/);
  assert.match(panel, /LiveStatusStrip/);
  assert.match(panel, /assistant-col/);
  assert.match(panel, /data-jump-bottom/);
  assert.match(panel, /data-jump-alert/);
  assert.match(panel, /Jump to latest/);
  assert.match(panel, /PendingQuestionsPanel/);
  assert.match(panel, /SuspendedTurnsCard/);
  assert.match(panel, /WaitStrip/);
  assert.match(stream, /OrchestratorToolCard/);
  const cards = read('src/assistant/OrchestratorCards.tsx');
  const dock = read('src/assistant/QuestionDock.tsx');
  assert.match(dock, /data-pending-questions/);
  assert.match(dock, /data-question-option/);
  assert.match(dock, /data-question-progress/);
  assert.match(dock, /data-question-option/);
  assert.match(dock, /answersForRequest\(/);
  assert.match(cards, /data-suspended-turns/);
  assert.match(cards, /data-orchestrator-card/);
  assert.match(cards, /data-wait-strip/);
  assert.match(panel, /RAIL_BREAKPOINT = 900/);
  assert.match(panel, /wide \? 'hidden' : 'flex shrink-0'/);
  assert.match(panel, /onMoveToBackground/);
  assert.match(panel, /event\.key\.toLowerCase\(\) !== 'b'/);
  assert.match(panel, /onOpenSettings=\{onOpenSettings\}/);
  assert.match(panel, /\{stickers\}/);

  assert.match(rail, /data-assistant-rail/);
  assert.match(rail, /data-rail-tasks/);
  assert.match(rail, /data-rail-watchers/);
  assert.match(rail, /data-rail-blueprint/);
  assert.match(rail, /data-rail-scroll/);
  assert.match(rail, /data-rail-scroll-hint="up"/);
  assert.match(rail, /data-rail-scroll-hint="down"/);
  assert.match(rail, /scrollbar-width:none/);
  assert.match(rail, /animate-bounce[^"']*motion-reduce:animate-none/);
  assert.match(rail, /max-h-\[196px\]/);
  assert.match(rail, /max-h-\[204px\]/);
  assert.match(rail, /max-h-\[212px\]/);
  assert.match(rail, /watcherRailSummary\(watchers\)/);
  assert.match(rail, /watcherSummary\.visible\.map/);
  assert.match(rail, /No enabled watchers/);
  assert.match(rail, /open Watchers to enable/);
  assert.match(rail, /data-rail-watchers-enable-hint/);
  assert.match(rail, /scrollEdges\(/);
  assert.match(
    rail,
    /data-rail-blueprint[\s\S]*<\/RailScroll>\s*<button[\s\S]*?onClick=\{onInspect\}/
  );
  assert.match(stream, /data-file-edit-card/);
  assert.match(stream, /data-diff-view/);
  assert.match(stream, /data-test-card/);
  assert.match(stream, /data-search-row/);
  assert.match(stream, /data-phase-summary/);
  assert.match(stream, /data-shell-exit/);
  assert.match(stream, /PowerShell stderr wrapper collapsed/);
  assert.equal(stream.includes('Wrote file successfully.'), false);
  assert.equal(stream.includes('Edit applied successfully.'), false);
  assert.match(strip, /data-live-status-strip/);
  assert.match(strip, /data-live-background/);
  assert.equal(strip.includes('data-live-operator-toggle'), false, 'Live Operator toggle lives only in the status bar');
  assert.equal(strip.includes('data-live-invoke-mode'), false, 'invoke mode lives only in the status bar');
  assert.equal(strip.includes('invoke:'), false);
  assert.equal(panel.includes('invokeMode'), false);
  assert.equal(panel.includes('liveOperatorEnabled'), false);
  assert.equal(panel.includes('onToggleLiveOperator'), false);

  assert.match(css, /#fnscope-assistant-panel \{/);
  assert.match(css, /@container assistant-panel \(min-width: 900px\)/);
  assert.match(css, /max-width: 62cqw/);
  assert.match(css, /\.assistant-sticker-bar:empty/);
  assert.match(css, /--accent: 224 138 60/);
  assert.match(css, /--bg: 18 17 15/);

  assert.match(app, /panelMode=\{PANEL_WINDOW === 'assistant' \? 'window' : panels\.assistant\.mode\}/);
  assert.match(app, /onOpenWatchers=\{openWatchersDialog\}/);
  assert.equal(app.includes('invokeMode={effectiveInvokeMode}'), false);
  assert.match(app, /drafts=\{drafts\}/);
  assert.match(app, /<ProvenanceStrip[\s\S]*onToggleLiveOperator=\{toggleLiveOperator\}/);
});
test('assistant stream renders grouped file cards, token diffs, search, shell failures and test cards', async () => {
  const entry = `
    import React from 'react';
    import { renderToStaticMarkup } from 'react-dom/server';
    import { ToastProvider } from './src/components/Toast';
    import AssistantScopeStream from './src/assistant/AssistantStream';
    export function render(props) {
      return renderToStaticMarkup(React.createElement(ToastProvider, null, React.createElement(AssistantScopeStream, props)));
    }
  `;
  const outfile = join(outDir, 'assistant-stream-render.mjs');
  await build({
    stdin: { contents: entry, resolveDir: root, loader: 'tsx' },
    bundle: true,
    format: 'esm',
    platform: 'node',
    outfile,
    logLevel: 'silent',
    banner: {
      js: "import { createRequire as __createRequire } from 'node:module'; const require = __createRequire(import.meta.url);",
    },
  });
  const { render } = await import(pathToFileURL(outfile).href);

  const events = [];
  let seq = 0;
  const push = (kind, payload, callId) => {
    seq += 1;
    events.push({ seq, kind, callId: callId ?? null, payload, createdAt: `2026-12-27T12:00:${String(seq).padStart(2, '0')}Z` });
  };
  const tool = (callId, name, label, output, durationMs = 400) => {
    push('ActionProposed', { tool: name, args: {} }, callId);
    push('ActionStarted', { label }, callId);
    push('Observation', { callId, ok: true, summary: label, durationMs, output: JSON.stringify(output) }, callId);
  };
  push('ThoughtStarted', { step: 1 }, 'thought-1');
  push('ThoughtDelta', { step: 1, text: 'Inspecting watcher tool names.' }, 'thought-1');
  push('ThoughtCompleted', { step: 1, summary: 'Inspecting watcher tool names.', fullText: 'Inspecting watcher tool names.', durationMs: 900 }, 'thought-1');
  tool('edit-1', 'workspace.patch_file', 'Edit  ui/src/assistant/watcher.ts', {
    path: 'ui/src/assistant/watcher.ts',
    linesAdded: 1,
    linesRemoved: 1,
    diff: "@@ -37,2 +37,2 @@\n-  'workspace.listDir',\n+  'workspace.list_dir',\n",
  }, 300);
  tool('write-1', 'workspace.write_file', 'Write  src/ticketing-db.ts', {
    path: 'src/ticketing-db.ts',
    linesAdded: 122,
    linesRemoved: 0,
    diff: '+export const ticketingDb = { ready: true };',
    created: true,
  }, 500);
  tool('grep-1', 'workspace.search_file', 'Grep  export function appendAudit', {
    pattern: 'export function appendAudit',
    scope: 'src',
    glob: '*.ts',
    matches: [
      { path: 'src/tenancy.ts', line: 365, text: 'export function appendAudit()' },
      { path: 'src/tenancy.ts', line: 372, text: 'export function appendAuditAgain()' },
    ],
    count: 2,
  }, 400);
  tool('shell-1', 'terminal.run', 'Shell  Select-String -Path src/a.ts -Pattern "["', {
    shellId: '',
    command: 'Select-String -Path src/a.ts -Pattern "["',
    output: 'Invalid regex syntax near column 14',
    exitCode: 1,
  }, 300);
  const testOutput = [
    'node.exe : npm error',
    'At line:1 char:1',
    '+ npm test 2>&1 | Select-Object -Last 40',
    '+ ~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~',
    '    + CategoryInfo          : NotSpecified: (...) [], RemoteException',
    '    + FullyQualifiedErrorId : NativeCommandError',
    '',
    '✔ rbacService permissions and threshold checks (268.4ms)',
    '✔ approvalOverrideService request and decision workflow (16ms)',
    '✔ auditLogService immutable logging and sanitization (14ms)',
    '✔ idempotencyService replay and conflict prevention (12ms)',
    '✖ eventCancellation queues org notification (41ms)',
    '  expected: notified = true',
    '  received: notified = false',
    'ℹ tests 5',
    'ℹ pass 4',
    'ℹ fail 1',
  ].join('\n');
  tool('shell-2', 'terminal.run', 'Shell  npm test 2>&1 | Select-Object -Last 40', {
    shellId: '',
    command: 'npm test 2>&1 | Select-Object -Last 40',
    output: testOutput,
    exitCode: 1,
  }, 4200);

  const html = render({
    turn: { id: 1, role: 'assistant', content: '', events },
    meta: {
      id: 's1',
      state: 'sealed',
      phase: 'complete',
      summary: 'Used 4 Shell',
      title: 'Execution Scope',
      footer: 'Scope sealed',
      tasksDone: 0,
      tasksTotal: 0,
    },
    nowMs: 0,
    onReplyPermission: async () => {},
    onShowTerminal: () => {},
  });

  assert.match(html, /data-phase-summary/);
  assert.match(html, /Ran 2 commands/);
  assert.match(html, /1 search/);
  assert.match(html, /2 failed/);
  assert.match(html, /Edited 1 file/);
  assert.match(html, /Wrote 1 file/);
  assert.match(html, /data-thought-summary="true"/);
  assert.match(html, /Inspecting watcher tool names\./);
  assert.equal((html.match(/data-file-edit-card/g) ?? []).length, 1, 'consecutive edits share one card');
  assert.equal((html.match(/data-file-row=/g) ?? []).length, 2);
  assert.match(html, /src\/ticketing-db\.ts/);
  assert.match(html, /NEW/);
  assert.match(html, /\+122/);
  assert.match(html, /-1/);
  assert.match(html, /data-diff-view/);
  assert.match(html, /data-diff-row="del"/);
  assert.match(html, /data-diff-row="add"/);
  assert.match(html, /bg-err\/\[0\.10\]/);
  assert.match(html, /data-search-row/);
  assert.match(html, /2 matches/);
  assert.match(html, /src · \*\.ts/);
  // Small Grep hit lists open by default so previews are visible without a click.
  assert.match(html, /data-search-hits="true"/);
  assert.match(html, /title="src\/tenancy\.ts"/);
  assert.match(html, /data-shell-exit/);
  assert.match(html, /Exit 1/);
  assert.match(html, /Invalid regex syntax near column 14/);
  assert.match(html, /data-test-card="failed"/);
  assert.match(html, /4 passed/);
  assert.match(html, /1 failed/);
  assert.match(html, /PowerShell stderr wrapper collapsed/);
  assert.match(html, /NativeCommandError/);
  assert.match(html, /data-test-row="passed"/);
  assert.match(html, /data-test-row="failed"/);
  assert.match(html, /FAIL/);
  assert.match(html, /expected:/);
  assert.match(html, /data-test-received/);
  assert.match(html, /notified = /);
  assert.match(html, />false</);
  assert.equal(html.includes('Edit applied successfully.'), false);
  assert.equal(html.includes('Wrote file successfully.'), false);
  assert.equal(html.includes('Run  read'), false);
});
test('generateCode edit cards skip unchanged and blocked files', () => {
  const events = [
    { seq: 1, kind: 'ActionProposed', callId: 'g1', payload: { tool: 'workspace.generateCode', args: { dryRun: false } }, createdAt: '2026-12-27T12:00:01Z' },
    { seq: 2, kind: 'ActionStarted', callId: 'g1', payload: { label: 'Generate  files' }, createdAt: '2026-12-27T12:00:02Z' },
    {
      seq: 3,
      kind: 'Observation',
      callId: 'g1',
      payload: {
        ok: true,
        summary: 'wrote 7 file(s) and rescanned',
        durationMs: 120,
        output: JSON.stringify({
          dryRun: false,
          files: 7,
          changes: [
            { path: 'src/models.ts', action: 'unchanged', linesAdded: 0, linesRemoved: 0, diff: '' },
            { path: 'src/event-stream/event-stream.ts', action: 'unchanged', linesAdded: 0, linesRemoved: 0, diff: '' },
            { path: 'src/capital-contributions/capital-contributions.ts', action: 'blocked', linesAdded: 0, linesRemoved: 0, diff: '' },
            {
              path: 'src/verification/verification.ts',
              action: 'updated',
              created: false,
              linesAdded: 20,
              linesRemoved: 0,
              diff: '+ export function verify() {}',
            },
          ],
        }),
      },
      createdAt: '2026-12-27T12:00:03Z',
    },
  ];
  const steps = scopeEventSteps(events);
  const files = steps.flatMap((step) => step.files ?? (step.file ? [step.file] : []));
  assert.equal(files.length, 1, 'unchanged/blocked generated files are not edits');
  assert.equal(files[0].path, 'src/verification/verification.ts');
  assert.equal(files[0].added, 20);
});

test('assistant turn ids are normalized and Stop targets the active turn', () => {
  assert.equal(normalizeTurnId(' trn_abc '), 'trn_abc');
  assert.equal(normalizeTurnId('trn_a/b'), null);
  assert.equal(normalizeTurnId('wat_1'), null);
  assert.equal(normalizeTurnId(''), null);
  assert.equal(normalizeTurnId(null), null);
  assert.equal(responseTurnId({ turnId: 'trn_1' }), 'trn_1');
  assert.equal(responseTurnId({}), null);
  assert.equal(streamTurnId({ turnId: 'trn_2' }), 'trn_2');
  assert.equal(streamTurnId({ turnId: '  ' }), null);
  const status = normalizeTurnStatus({
    activeTurn: {
      id: 'trn_1',
      origin: 'watcher:wat_a',
      ownerKind: 'watcher',
      status: 'running',
    },
    queued: [
      { id: 'trn_2', ownerKind: 'watcher', status: 'queued' },
      { id: 'not-a-turn', ownerKind: 'watcher', status: 'queued' },
    ],
  });
  assert.equal(status.activeTurn?.id, 'trn_1');
  assert.equal(status.activeTurn?.origin, 'watcher:wat_a');
  assert.equal(status.queued.length, 1);
  assert.equal(status.queued[0].id, 'trn_2');
  assert.deepEqual(normalizeTurnStatus(null), { queued: [] });

  const read = (relative) => readFileSync(join(root, relative), 'utf8');
  const api = read('src/api.ts');
  const provider = read('src/assistant/AssistantProvider.tsx');
  const types = read('src/types/assistant.ts');
  assert.match(api, /cancelAssistantTurnById/);
  assert.match(api, /\/turns\/\$\{encodeURIComponent\(/);
  assert.match(api, /fetchAssistantTurnStatus/);
  assert.match(provider, /cancelAssistantTurnById\(active, turnId\)/);
  assert.match(provider, /responseTurnId\(response\)/);
  assert.match(provider, /streamTurnId\(frame\)/);
  assert.match(types, /turnId\?: string/);
});

test('session inbox normalizes pending rows and calls admission, steer and cancel routes', async () => {
  assert.deepEqual(
    normalizeSessionPendingInput({
      id: ' inb_1 ',
      seq: 2,
      delivery: 'steer',
      text: ' guide the next step ',
      createdAt: 't',
    }),
    { id: 'inb_1', seq: 2, delivery: 'steer', text: 'guide the next step', createdAt: 't' }
  );
  assert.equal(
    normalizeSessionPendingInput({ id: 'inb_2', seq: 1, delivery: 'mystery', text: 'x' }).delivery,
    'queue'
  );
  assert.equal(normalizeSessionPendingInput({ id: '', seq: 1, text: 'x' }), null);
  assert.equal(normalizeSessionPendingInput({ id: 'inb_3', seq: 1, text: '' }), null);
  assert.deepEqual(
    normalizeSessionPendingList([
      { id: 'b', seq: 2, delivery: 'queue', text: 'second' },
      { id: 'bad', seq: 9, text: '' },
      { id: 'a', seq: 1, delivery: 'steer', text: 'first' },
    ]).map((item) => item.id),
    ['a', 'b']
  );

  const calls = [];
  const bodies = [];
  const payloads = [
    {
      ok: true,
      sessionId: 'as1',
      pending: { id: 'inb_1', seq: 1, delivery: 'queue', text: 'queued prompt', createdAt: 't' },
    },
    {
      ok: true,
      pending: { id: 'inb_1', seq: 1, delivery: 'steer', text: 'queued prompt', createdAt: 't' },
    },
    { ok: true, cancelled: true, id: 'inb_1' },
  ];
  const original = globalThis.fetch;
  globalThis.fetch = async (url, init) => {
    calls.push([String(url), init?.method ?? 'GET']);
    bodies.push(init?.body ? JSON.parse(String(init.body)) : undefined);
    return new Response(JSON.stringify(payloads.shift()), {
      status: 200,
      headers: { 'content-type': 'application/json' },
    });
  };
  try {
    const scope = { id: 'project-1', compatibility: false };
    const admitted = await enqueueAssistantMessage(
      scope,
      { fnId: 'target', question: 'queued prompt', history: [], include: [], agentLoop: true },
      'queue'
    );
    assert.equal(admitted.sessionId, 'as1');
    assert.equal(admitted.pending.delivery, 'queue');
    const steered = await steerAssistantPending(scope, 'inb_1');
    assert.equal(steered.delivery, 'steer');
    assert.equal(await cancelAssistantPending(scope, 'inb_1'), true);
    assert.deepEqual(calls, [
      ['/api/scopes/project-1/assistant/inbox', 'POST'],
      ['/api/scopes/project-1/assistant/inbox/inb_1/steer', 'POST'],
      ['/api/scopes/project-1/assistant/inbox/inb_1/cancel', 'POST'],
    ]);
    assert.equal(bodies[0].delivery, 'queue');
    assert.equal(bodies[0].question, 'queued prompt');
  } finally {
    globalThis.fetch = original;
  }

  const read = (relative) => readFileSync(join(root, relative), 'utf8');
  const api = read('src/api.ts');
  const provider = read('src/assistant/AssistantProvider.tsx');
  const composer = read('src/assistant/AssistantComposer.tsx');
  const queue = read('src/assistant/PendingQueue.tsx');
  assert.match(api, /enqueueAssistantMessage/);
  assert.match(api, /normalizeSessionPendingList/);
  assert.match(provider, /enqueueAssistantMessage\(scope, requestPayload, 'queue'\)/);
  assert.match(provider, /InboxChanged/);
  assert.match(provider, /steerAssistantPending\(scope, id\)/);
  assert.match(provider, /cancelAssistantPending\(scope, id\)/);
  assert.match(composer, /busy \? 'Queue message'/);
  assert.match(composer, /aria-label="Stop assistant"/);
  assert.match(queue, /data-pending-queue/);
  assert.match(queue, /data-pending-input=\{item\.id\}/);
  assert.match(queue, /Steer queued message/);
  assert.match(queue, /Remove queued message/);
});

test('source control model groups changed files, artifacts and focuses rows', () => {
  const response = {
    events: [
      { id: 'evt_1', source: 'watcher', revision: 4, changedPaths: ['src/order.ts'] },
    ],
    changes: [
      {
        id: 'c1',
        eventId: 'evt_1',
        revision: 4,
        functionId: 'fn_order',
        functionName: 'createOrder',
        filePath: 'src/order.ts',
        changeKind: 'modified',
        addedLines: 24,
        removedLines: 8,
        diffText: '--- previous\n+++ current\n@@ -1,2 +1,2 @@\n-old\n+new\n',
        changedStepIds: [],
        createdAt: '2026-12-28T10:00:00Z',
      },
      {
        id: 'c2',
        eventId: 'evt_1',
        revision: 4,
        functionId: 'fn_total',
        functionName: 'total',
        filePath: 'src/order.ts',
        changeKind: 'modified',
        addedLines: 2,
        removedLines: 1,
        diffText: '',
        changedStepIds: [],
        createdAt: '2026-12-28T10:00:01Z',
      },
      {
        id: 'c3',
        eventId: 'evt_1',
        revision: 4,
        functionId: 'fn_new',
        functionName: 'newFn',
        filePath: 'src/new.ts',
        changeKind: 'added',
        addedLines: 41,
        removedLines: 0,
        diffText: '--- previous\n+++ current\n+const x = 1\n',
        changedStepIds: [],
        createdAt: '2026-12-28T10:00:02Z',
      },
    ],
    artifacts: [
      {
        id: 'sca_1',
        projectId: '1',
        kind: 'schema',
        artifactId: 'schema_order',
        title: 'Schema · Order',
        changeKind: 'modified',
        subtitle: 'field added',
        diffText: '--- previous\n+++ current\n+field total: number\n',
        source: 'user',
        createdAt: '2026-12-28T10:01:00Z',
      },
      {
        id: 'sca_2',
        projectId: '1',
        kind: 'draft',
        artifactId: 'draft_1',
        title: 'Draft · process_order',
        changeKind: 'added',
        subtitle: 'created',
        source: 'user',
        createdAt: '2026-12-28T10:02:00Z',
      },
    ],
    counts: { changedFiles: 2, changedBlueprints: 2, pending: 4, total: 4 },
  };
  const files = groupChangedFiles(response);
  assert.equal(files.length, 2);
  const order = files.find((row) => row.path === 'src/order.ts');
  assert.equal(order.badge, 'M');
  assert.equal(order.addedLines, 26);
  assert.equal(order.removedLines, 9);
  assert.equal(order.rows.length, 2);
  assert.equal(order.diffText.includes('+new'), true);
  const added = files.find((row) => row.path === 'src/new.ts');
  assert.equal(added.badge, 'A');
  assert.equal(added.addedLines, 41);

  const model = sourceControlModel(response);
  assert.equal(model.total, 4);
  assert.equal(model.pending, 4);
  assert.equal(model.artifacts[0].badge, 'M');
  assert.equal(model.artifacts[1].badge, 'A');
  assert.equal(model.artifacts[0].typeChip, 'blueprint change');
  assert.equal(files[0].typeChip, 'file change');
  assert.equal(initialSelection(model, { kind: 'artifact', id: 'sca_2' }).row.id, 'sca_2');
  assert.equal(
    initialSelection(model, { kind: 'file', id: 'src/new.ts' }).row.path,
    'src/new.ts'
  );
  assert.equal(initialSelection(model, null).kind, 'artifact');
  assert.equal(historyRows(response).length, 3);
  assert.equal(artifactRows(response.artifacts).length, 2);

  const filtered = filterSourceControl(model, 'schema order');
  assert.equal(filtered.active, true);
  assert.equal(filtered.artifacts.length, 1);
  assert.equal(filtered.artifacts[0].id, 'sca_1');
  assert.equal(filtered.files.length, 0);
  const fileMatches = filterSourceControl(model, 'src/order');
  assert.equal(fileMatches.artifacts.length, 0);
  assert.equal(fileMatches.files.length, 1);
  assert.equal(fileMatches.files[0].path, 'src/order.ts');
  const noMatches = filterSourceControl(model, 'definitely-no-match');
  assert.equal(noMatches.totalMatches, 0);
  assert.equal(noMatches.artifacts.length, 0);
  const history = historyRows(response);
  const artifactHistory = history.find((row) => row.tone === 'artifact' && row.artifactId === 'sca_1');
  assert.deepEqual(historySelection(model, artifactHistory), { kind: 'artifact', id: 'sca_1' });
  const fileHistory = history.find((row) => row.tone === 'file');
  assert.equal(historySelection(model, fileHistory)?.kind, 'file');
  const proposed = sourceControlModel({
    ...response,
    artifacts: [{ ...response.artifacts[0], pendingApproval: true }],
  });
  assert.equal(proposed.artifacts[0].pendingApproval, true);
});

test('diff model parses unified rows, split pairing and hunk counts', () => {
  const diff = [
    '--- previous',
    '+++ current',
    '@@ -1,3 +1,3 @@',
    ' context',
    '-old line',
    '+new line one',
    '+new line two',
    ' tail',
  ].join('\n');
  const stats = diffStats(diff);
  assert.equal(stats.added, 2);
  assert.equal(stats.removed, 1);
  assert.equal(stats.hunks, 1);
  assert.equal(stats.rows.length, 8);
  const rows = parseUnifiedDiff(diff);
  assert.equal(rows[0].type, 'meta');
  const del = rows.find((row) => row.type === 'del');
  assert.equal(del.oldLine, 2);
  assert.equal(del.newLine, null);
  const adds = rows.filter((row) => row.type === 'add');
  assert.equal(adds[1].newLine, 3);
  const split = buildSplitRows(rows);
  const paired = split.find((pair) => pair.left?.type === 'del');
  assert.equal(paired.right?.type, 'add');
  assert.equal(paired.right.text, 'new line one');
  assert.equal(diffStats('').hunks, 0);
});

test('source control reports per-file pending and accepted state for the editor', () => {
  const reviewResponse = {
    events: [],
    changes: [
      {
        id: 'c1',
        eventId: 'e1',
        revision: 3,
        functionId: 'fn_pending',
        functionName: 'pendingFn',
        filePath: 'src/study/grading.ts',
        changeKind: 'formatted',
        addedLines: 28,
        removedLines: 1,
        diffText: '@@ -1 +1 @@',
        changedStepIds: [],
        createdAt: '2026-12-28T10:00:00Z',
      },
      {
        id: 'c2',
        eventId: 'e1',
        revision: 3,
        functionId: 'fn_accepted',
        functionName: 'acceptedFn',
        filePath: 'src/study/grading.ts',
        changeKind: 'modified',
        addedLines: 2,
        removedLines: 2,
        diffText: '@@ -1 +1 @@',
        changedStepIds: [],
        reviewedAt: '2026-12-28T10:05:00Z',
        createdAt: '2026-12-28T10:00:00Z',
      },
      {
        id: 'c3',
        eventId: 'e1',
        revision: 3,
        functionId: 'fn_other',
        functionName: 'other',
        filePath: 'src/other.ts',
        changeKind: 'added',
        addedLines: 1,
        removedLines: 0,
        changedStepIds: [],
        createdAt: '2026-12-28T10:00:00Z',
      },
    ],
    artifacts: [],
    counts: { changedFiles: 2, changedBlueprints: 0, pending: 2, total: 2 },
  };
  const pending = sourceControlForFile(reviewResponse, 'src/study/grading.ts');
  assert.equal(pending.pendingCount, 1);
  assert.equal(pending.reviewedCount, 1);
  assert.equal(pending.totalCount, 2);
  assert.deepEqual(pending.pendingFunctionIds, ['fn_pending']);
  assert.deepEqual(pending.reviewedFunctionIds, ['fn_accepted']);
  assert.equal(pending.pendingAddedLines, 28);
  assert.equal(pending.pendingRemovedLines, 1);
  assert.equal(pending.status, 'pending');
  const clean = sourceControlForFile(reviewResponse, 'src/none.ts');
  assert.equal(clean.status, 'clean');
  const acceptedOnly = sourceControlForFile(
    { ...reviewResponse, changes: [reviewResponse.changes[1]] },
    'src/study/grading.ts'
  );
  assert.equal(acceptedOnly.status, 'accepted');
  assert.equal(acceptedOnly.pendingCount, 0);
});

test('source control drawer, trigger and popover wire scroll and status bar', () => {
  const read = (relative) => readFileSync(join(root, relative), 'utf8');
  const drawer = read('src/source-control/SourceControlDrawer.tsx');
  const resize = read('src/source-control/useDrawerResize.ts');
  const trigger = read('src/source-control/SourceControlTrigger.tsx');
  const popover = read('src/source-control/ChangeDiffPopover.tsx');
  const viewer = read('src/source-control/DiffViewer.tsx');
  const strip = read('src/components/ProvenanceStrip.tsx');
  const app = read('src/App.tsx');
  const surface = read('src/files/FileEditorSurface.tsx');
  const editor = read('src/components/FileEditor.tsx');
  const header = read('src/components/FileEditorHeader.tsx');
  const decorations = read('src/components/fileEditorDecorations.ts');
  const support = read('src/components/fileEditorSupport.ts');
  assert.match(drawer, /data-source-control-drawer/);
  assert.match(drawer, /data-source-control-tab/);
  assert.match(drawer, /CHANGED BLUEPRINTS/);
  assert.match(drawer, /CHANGED FILES/);
  assert.match(drawer, /Tracked locally by fnscope/);
  assert.match(drawer, /Escape/);
  assert.match(drawer, /data-source-control-resizer/);
  assert.match(drawer, /useDrawerResize/);
  assert.match(drawer, /data-source-control-review-file/);
  assert.match(drawer, /SourceControlNav/);
  assert.match(drawer, /SourceControlHistory/);
  assert.match(drawer, /data-source-control-approval-header/);
  assert.match(drawer, /fill\s/);
  const nav = read('src/source-control/SourceControlNav.tsx');
  const historyList = read('src/source-control/SourceControlHistory.tsx');
  assert.match(nav, /data-source-control-search/);
  assert.match(nav, /data-source-control-section=\{section\}/);
  assert.match(nav, /aria-expanded=\{open\}/);
  assert.match(nav, /data-source-control-search-empty/);
  assert.match(historyList, /data-source-control-history-row/);
  assert.match(viewer, /data-diff-scroll-left/);
  assert.match(viewer, /data-diff-scroll-right/);
  assert.match(viewer, /scrollbar-width:none/);
  assert.match(viewer, /fill\?: boolean/);
  assert.match(resize, /pointermove/);
  assert.match(resize, /startX - event\.clientX|startX - /);
  assert.match(resize, /aria|ArrowLeft/);
  assert.match(trigger, /data-source-control-trigger/);
  assert.match(trigger, /Source Control/);
  assert.match(trigger, /GitBranch/);
  assert.equal(trigger.includes('data-source-control-count'), false);
  assert.equal(trigger.includes('\n      Source Control'), false);
  assert.match(strip, /SourceControlTrigger/);
  assert.match(strip, /OperatorMark/);
  assert.match(strip, /data-live-operator-toggle/);
  assert.match(app, /<SourceControlHost/);
  assert.match(app, /useSourceControlHost/);
  assert.match(app, /useCanvasChangeSync/);
  assert.match(popover, /Open in Source Control/);
  assert.match(popover, /Split/);
  assert.match(popover, /Scrollable/);
  assert.match(viewer, /overflow-y-auto/);
  assert.match(viewer, /overflow-x-auto/);
  assert.match(viewer, /data-diff-fade/);
  assert.match(viewer, /data-diff-scroll/);
  assert.match(surface, /sourceControlForFile/);
  assert.match(surface, /sourceControlRanges/);
  assert.match(surface, /reviewFile/);
  assert.match(editor, /sourceControlRanges/);
  assert.match(editor, /setSourceControlRanges/);
  assert.match(header, /data-file-source-control-state/);
  assert.match(header, /data-file-source-control-open/);
  assert.match(header, /data-file-source-control-accept/);
  assert.match(header, /Accepted/);
  assert.match(decorations, /cm-sc-pending-line/);
  assert.match(decorations, /cm-sc-accepted-line/);
  assert.match(support, /sourceControlExtension/);
});

test('status bar renders icon-only Live Operator and Source Control controls', async () => {
  const entry = `
    import React from 'react';
    import { renderToStaticMarkup } from 'react-dom/server';
    import ProvenanceStrip from './src/components/ProvenanceStrip';
    export function render(props) {
      return renderToStaticMarkup(React.createElement(ProvenanceStrip, props));
    }
  `;
  const outfile = join(outDir, 'provenance-strip-render.mjs');
  await build({
    stdin: { contents: entry, resolveDir: root, loader: 'tsx' },
    bundle: true,
    format: 'esm',
    platform: 'node',
    outfile,
    logLevel: 'silent',
    banner: {
      js: "import { createRequire as __createRequire } from 'node:module'; const require = __createRequire(import.meta.url);",
    },
  });
  const { render } = await import(pathToFileURL(outfile).href);
  const html = render({
    status: 'ready',
    scope: { rootDir: 'C:/work/demo', invokeMode: 'simulate' },
    graph: null,
    compatibility: false,
    liveOperatorEnabled: true,
    onToggleLiveOperator: () => {},
    onOpenWorkspace: () => {},
    sourceControlCount: 14,
    sourceControlOpen: false,
    onOpenSourceControl: () => {},
  });

  assert.match(html, /data-workspace-trigger/);
  assert.match(html, /aria-label="Workspace \(Ctrl\+Shift\+P\)"/);
  assert.match(html, /title="Open project workspace \(Ctrl\+Shift\+P\)"/);
  assert.doesNotMatch(html, />Workspace</);
  assert.match(html, /data-api-workbench-trigger[\s\S]*data-workspace-trigger/);
  assert.equal(html.includes('data-workspace-types-trigger'), false);
  assert.equal(html.includes('data-workspace-plan-trigger'), false);
  assert.equal(html.includes('aria-label="Types / Models"'), false);
  assert.equal(html.includes('aria-label="Plan by patch"'), false);
  assert.match(html, /data-live-operator-toggle/);
  assert.match(html, /aria-label="Live Operator \(Ctrl\+Shift\+H\)"/);
  assert.match(html, /title="Hide the floating Live Operator \(Ctrl\+Shift\+H\)"/);
  assert.match(html, /aria-pressed="true"/);
  assert.match(html, /<img[^>]*width="14"/);
  assert.doesNotMatch(html, />Live Operator</);
  assert.match(html, /data-source-control-trigger/);
  assert.match(html, /aria-label="Source Control \(14 changed\) · Ctrl\+Shift\+G"/);
  assert.match(html, /title="Open Source Control · 14 changed \(Ctrl\+Shift\+G\)"/);
  assert.doesNotMatch(html, />Source Control</);
  assert.doesNotMatch(html, />14</);
  assert.match(html, /data-api-workbench-trigger/);
  assert.match(html, /aria-label="API workspace \(Ctrl\+Shift\+W\)"/);
  assert.match(html, />API workspace</);
  assert.ok(
    html.indexOf('data-api-workbench-trigger') > html.indexOf('data-source-control-trigger'),
    'API workspace trigger renders at the far right'
  );
});

test('detached panel windows keep SSE streams off the shared HTTP connection pool', () => {
  const read = (relative) => readFileSync(join(root, relative), 'utf8');
  const app = read('src/App.tsx');
  const provider = read('src/assistant/AssistantProvider.tsx');
  assert.match(
    app,
    /if \(PANEL_WINDOW \|\| !scope \|\| scope\.compatibility \|\| typeof EventSource === 'undefined'\) return;/,
    'the main-window scope event stream is skipped in panel windows'
  );
  assert.match(
    app,
    /pickInitialScopeId\(result\.list\.scopes, result\.list\.defaultScope, PANEL_SCOPE \?\? getUiState\(\)\.scopeId\)/,
    'a detached inspector boots into its URL scope instead of the main window scope'
  );
  assert.match(
    provider,
    /\(PANEL_WINDOW && PANEL_WINDOW !== 'assistant'\)/,
    'non-assistant panel windows do not open the assistant SSE feed'
  );
});

test('code.run keeps the script input, nested calls and result visible', () => {
  const read = (relative) => readFileSync(join(root, relative), 'utf8');
  const events = [
    {
      seq: 1,
      kind: 'ActionProposed',
      callId: 'c1',
      payload: {
        tool: 'code.run',
        args: { code: 'const total = 40 + 2;\nreturn { total };' },
        argsPreview: '{"code":"const total = 40 + 2; return { total };"}',
      },
      createdAt: '2026-12-31T01:00:00Z',
    },
    {
      seq: 2,
      kind: 'Observation',
      callId: 'c1',
      payload: {
        ok: true,
        summary: 'ran code: 2 call(s) in 140ms',
        durationMs: 140,
        output: JSON.stringify({
          calls: [
            { tool: 'workspace.read_file', ok: true, summary: 'read a.py (10 lines)' },
            { tool: 'workspace.search_file', ok: true, summary: '2 match(es)' },
          ],
          callsTotal: 2,
          elapsedMs: 140,
          result: { total: 42 },
        }),
      },
      createdAt: '2026-12-31T01:00:01Z',
    },
  ];
  const steps = scopeEventSteps(events, true);
  const step = steps.find((entry) => entry.tool === 'code.run');
  assert.ok(step);
  assert.match(step.input ?? '', /const total = 40 \+ 2/);
  assert.match(step.output ?? '', /workspace\.read_file/);
  const card = read('src/assistant/CodeRunCard.tsx');
  assert.match(card, /data-code-run-input/);
  assert.match(card, /data-code-run-calls/);
  assert.match(card, /data-code-run-result/);
  assert.match(card, /data-code-run-details/);
  assert.equal(/<details\s+open\b/.test(card), false, 'code run cards collapse by default');
  const stream = read('src/assistant/AssistantStream.tsx');
  assert.match(stream, /step\.tool\.startsWith\('code\.'\)/);
  assert.match(stream, /step\.tool === 'code_run'/);
  assert.match(stream, /parts\.verb === 'Read' && outputLines <= 24/);
  assert.match(stream, /useState\(run\.matches\.length > 0 && run\.matches\.length <= 8\)/);
});

test('composer drafts persist per scope with typed attached context and clear safely', () => {
  const storage = new Map();
  const previousWindow = globalThis.window;
  globalThis.window = {
    localStorage: {
      getItem: (key) => (storage.has(key) ? storage.get(key) : null),
      setItem: (key, value) => storage.set(key, String(value)),
      removeItem: (key) => storage.delete(key),
    },
  };
  try {
    assert.equal(composerDraft.readComposerDraft('scope-a'), null);
    const draft = {
      question: 'continue the reconciliation work',
      mode: 'plan',
      access: 'limited',
      attachViewport: true,
      mentions: [{ seq: 3, id: 'fn:target', label: 'target', detail: 'selected function' }],
      include: ['callee-1'],
      contextRefs: [
        { kind: 'function', id: 'target' },
        { kind: 'annotation', id: 'ann_1' },
      ],
      quotedRanges: [
        { id: 'src/a.ts:4-8', path: 'src/a.ts', startLine: 4, endLine: 8, text: 'const x = 1;' },
      ],
      replyTo: { seq: 2, content: 'earlier answer' },
    };
    composerDraft.writeComposerDraft('scope-a', draft);
    assert.deepEqual(composerDraft.readComposerDraft('scope-a'), draft);

    composerDraft.clearComposerDraft('scope-a');
    assert.equal(composerDraft.readComposerDraft('scope-a'), null);
    assert.equal(storage.has(composerDraft.composerDraftKey('scope-a')), false);

    storage.set(
      composerDraft.composerDraftKey('scope-b'),
      JSON.stringify({
        question: 'kept',
        mode: 'bogus',
        access: 'bogus',
        attachViewport: 'yes',
        mentions: [{ id: 1 }, { seq: 2, id: 'ok', label: 'L', detail: 'D' }],
        include: ['include-me', 7],
        contextRefs: [
          { kind: 'bogus', id: 'x' },
          { kind: 'click', id: 'x' },
          { kind: 'function', id: 'target' },
        ],
        quotedRanges: [{ path: '', text: 'x' }, { path: 'a.ts', startLine: 5, endLine: 2, text: 'line' }],
        replyTo: { seq: 'bad', content: 'x' },
      })
    );
    const sanitized = composerDraft.readComposerDraft('scope-b');
    assert.equal(sanitized.question, 'kept');
    assert.equal(sanitized.mode, undefined);
    assert.equal(sanitized.access, undefined);
    assert.equal(sanitized.attachViewport, undefined);
    assert.deepEqual(sanitized.mentions, [{ seq: 2, id: 'ok', label: 'L', detail: 'D' }]);
    assert.deepEqual(sanitized.include, ['include-me']);
    assert.deepEqual(sanitized.contextRefs, [{ kind: 'function', id: 'target' }]);
    assert.deepEqual(sanitized.quotedRanges, [
      { id: 'a.ts:5-5', path: 'a.ts', startLine: 5, endLine: 5, text: 'line' },
    ]);
    assert.equal(sanitized.replyTo, undefined);

    const empty = {
      question: '   ',
      mode: 'build',
      access: 'full',
      attachViewport: false,
      mentions: [],
      include: [],
      contextRefs: [],
      quotedRanges: [],
      replyTo: null,
    };
    composerDraft.writeComposerDraft('scope-empty', empty);
    assert.equal(storage.has(composerDraft.composerDraftKey('scope-empty')), false);
    composerDraft.writeComposerDraft('scope-plan', { ...empty, mode: 'plan' });
    assert.ok(storage.has(composerDraft.composerDraftKey('scope-plan')));

    const source = readFileSync(join(root, 'src/assistant/composerDraft.ts'), 'utf8');
    assert.match(source, /import type \{ ContextRef, ContextTargetKind \}/);
    assert.match(source, /import type \{ AssistantMention \}/);
    assert.match(source, /normalizeQuotedRange, type QuotedFileRange/);
    assert.match(source, /CONTEXT_KINDS/);
    const hook = readFileSync(join(root, 'src/assistant/useComposerDraft.ts'), 'utf8');
    assert.match(hook, /readyScope\.current !== scopeId/);
    assert.match(hook, /\[scopeId, projectKey\]/);
    assert.match(hook, /writeComposerDraft\(pending\.scopeId, pending\.value\)/);
    const provider = readFileSync(join(root, 'src/assistant/AssistantProvider.tsx'), 'utf8');
    assert.match(provider, /useComposerDraft\(\{/);
    assert.equal(provider.includes('readComposerDraft'), false);
    assert.ok((provider.match(/clearComposerDraft\(scope\.id\)/g) ?? []).length >= 3);
  } finally {
    if (previousWindow === undefined) delete globalThis.window;
    else globalThis.window = previousWindow;
  }
});

test('question dock follows OpenCode question schema, grouping and answer semantics', () => {
  const request = normalizeQuestionRow({
    id: 'ask_1',
    turnId: 'trn_1',
    status: 'pending',
    questions: [
      {
        header: 'HTTP LAYER DELIVERABLE',
        question: 'Ship the HTTP layer?',
        options: [
          { label: 'Yes', description: 'Deliver the route' },
          { label: 'No', description: 'Stop here' },
        ],
      },
      {
        header: 'STARTUP SEED',
        question: 'Which seed sources?',
        code: 'ignored',
        multiple: true,
        options: [{ label: 'Users', description: '' }],
      },
    ],
  });
  assert.ok(request);
  assert.equal(request.questions.length, 2);
  assert.equal(request.questions[0].multiple, false);
  assert.equal(request.questions[0].custom, true);
  assert.equal(request.questions[1].multiple, true);
  assert.equal(request.questions[0].options[0].description, 'Deliver the route');

  const legacy = normalizeQuestionRow({
    id: 'ask_2',
    turnId: 'trn_2',
    status: 'pending',
    question: {
      header: 'Pick',
      question: 'Legacy?',
      options: [{ label: 'A' }],
      freeText: true,
    },
  });
  assert.ok(legacy);
  assert.equal(legacy.questions.length, 1);
  assert.equal(legacy.questions[0].options[0].description, '');
  assert.equal(legacy.questions[0].custom, true);
  assert.equal(normalizeQuestionRow({ id: 'bad', question: { header: 'H' } }), null);

  assert.deepEqual(pickQuestionOption(['A'], 'B', false), ['B']);
  assert.deepEqual(pickQuestionOption(['A'], 'B', true), ['A', 'B']);
  assert.deepEqual(pickQuestionOption(['A', 'B'], 'A', true), ['B']);
  assert.deepEqual(questionAnswer(['A'], '', false, false), ['A']);
  assert.deepEqual(questionAnswer([], ' custom ', true, false), ['custom']);
  assert.deepEqual(questionAnswer(['A'], ' custom ', true, true), ['A', 'custom']);
  assert.deepEqual(
    answersForRequest(
      request.questions,
      [['Yes'], ['Users']],
      ['', 'Teams'],
      [false, true]
    ),
    [['Yes'], ['Users', 'Teams']]
  );
  assert.equal(questionProgressLabel(1, 2), 'Question 2 of 2');
  assert.equal(clampQuestionTab(9, 2), 1);
  assert.equal(clampQuestionTab(-1, 2), 0);

  const dock = readFileSync(join(root, 'src/assistant/QuestionDock.tsx'), 'utf8');
  assert.match(dock, /data-question-progress/);
  assert.match(dock, /data-question-header/);
  assert.match(dock, /data-question-tab=\{index\}/);
  assert.match(dock, /data-question-option=\{option\.label\}/);
  assert.match(dock, /role=\{question\.multiple \? 'checkbox' : 'radio'\}/);
  assert.match(dock, /aria-checked=\{optionPicked\}/);
  assert.match(dock, /Type your own answer/);
  assert.match(dock, /data-question-back/);
  assert.match(dock, /data-question-next/);
  assert.match(dock, /data-question-submit/);
  assert.match(dock, /data-question-reject/);
  assert.match(dock, /settle\('reject'\)/);
  assert.match(dock, /question\.options\.map/);
  assert.match(dock, /const active = useMemo/);
  assert.match(dock, /if \(!scope \|\| !active \|\| !question\) return null/);
  const api = readFileSync(join(root, 'src/assistant/orchestratorApi.ts'), 'utf8');
  assert.match(api, /normalizeQuestionRow/);
  assert.match(api, /JSON\.stringify\(\{ answers \}\)/);
  assert.match(api, /\/questions\/\$\{encodeURIComponent\(questionId\)\}\/reject/);
});

test('restart recovery card is visible beside the composer and groups duplicate parked rows', () => {
  const panel = readFileSync(join(root, 'src/assistant/AssistantPanel.tsx'), 'utf8');
  const cards = readFileSync(join(root, 'src/assistant/OrchestratorCards.tsx'), 'utf8');
  const turnsAt = panel.indexOf('.map((turn) => renderTurn');
  const cardAt = panel.indexOf('<SuspendedTurnsCard scope={scope} />');
  const composerAt = panel.indexOf('<AssistantComposer', turnsAt);
  assert.ok(turnsAt > 0 && cardAt > turnsAt, 'recovery card must not render above old turns');
  assert.ok(composerAt > cardAt, 'recovery card sits above the composer, outside the scroll area');
  assert.equal((panel.match(/<SuspendedTurnsCard/g) ?? []).length, 1);
  assert.match(
    panel,
    /<PendingQuestionsPanel scope=\{scope\} \/>\s*<SuspendedTurnsCard scope=\{scope\} \/>/
  );
  assert.match(cards, /groupSuspendedTurns\(turns\)/);
  assert.match(cards, /data-suspended-turn-count=\{group\.turns\.length\}/);
  assert.match(cards, /data-suspended-group-count/);
  assert.match(cards, /max-h-48 shrink-0 overflow-y-auto border-t border-warn\/35/);
  assert.match(cards, /data-resume-turn=\{turn\.id\}/);
  assert.match(cards, /data-discard-turn=\{turn\.id\}/);
  assert.match(cards, /for \(const extra of group\.turns\.slice\(1\)\)/);

  const groups = groupSuspendedTurns([
    { id: 'trn_new', ownerKind: 'human', ownerKey: 'main', resumeMode: 'confirm_then_continue' },
    { id: 'trn_old', ownerKind: 'human', ownerKey: 'main', resumeMode: 'confirm_then_continue' },
    { id: 'trn_watcher', ownerKind: 'watcher', ownerKey: 'watcher:w1', resumeMode: 'read_only_only' },
  ]);
  assert.equal(groups.length, 2);
  assert.equal(groups[0].key, 'human:main:confirm_then_continue');
  assert.deepEqual(groups[0].turns.map((turn) => turn.id), ['trn_new', 'trn_old']);
  assert.equal(groups[0].primary.id, 'trn_new');
  assert.equal(groups[1].key, 'watcher:watcher:w1:read_only_only');
});

test('compaction events parse defensively and map onto timeline steps', () => {
  assert.equal(isCompactionEventKind('CompactionStarted'), true);
  assert.equal(isCompactionEventKind('Observation'), false);
  assert.equal(parseCompactionEvent('Observation', {}), null);
  assert.equal(parseCompactionEvent('CompactionQueued', null).reason, 'manual');

  const queued = parseCompactionEvent('CompactionQueued', { reason: 'manual' });
  assert.deepEqual(queued, { kind: 'queued', reason: 'manual' });
  const started = parseCompactionEvent('CompactionStarted', {
    reason: 'auto',
    model: 'gpt-4o',
    tokensBefore: 120000,
    ceiling: 200000,
  });
  assert.equal(started.kind, 'started');
  assert.equal(started.model, 'gpt-4o');
  assert.equal(started.tokensBefore, 120000);
  assert.equal(started.ceiling, 200000);
  assert.equal(compactionDividerLabel(started), 'Compacting\u2026');
  assert.equal(compactionStepState(started), 'working');
  assert.equal(compactionTokensSummary(started), '120,000 / 200,000 tokens');

  const summary = '## Objective\r\n\r\n- Keep **orders**\r\n- Ship\n\n\n## Requirements\n\n1. a\n2. b\r\n\r\n## Next Move\r\n\r\nRun tests.';
  const completed = parseCompactionEvent('CompactionCompleted', {
    reason: 'auto',
    summary,
    throughSeq: 42,
    tokensBefore: 120000,
    tokensAfter: 9000,
    model: 'gpt-4o',
  });
  assert.equal(completed.kind, 'completed');
  assert.equal(completed.throughSeq, 42);
  assert.equal(completed.summary, formatCompactionSummary(summary));
  assert.equal(completed.summary.includes('\r'), false);
  assert.equal(completed.summary.includes('\n\n\n'), false);
  assert.deepEqual(compactionSummaryHeadings(completed.summary), [
    'Objective',
    'Requirements',
    'Next Move',
  ]);
  assert.equal(compactionDividerLabel(completed), 'Compacted');
  assert.equal(compactionTokensSummary(completed), '120,000 \u2192 9,000 tokens');

  const failed = parseCompactionEvent('CompactionFailed', {
    reason: 'auto',
    error: 'model timeout',
  });
  assert.equal(failed.kind, 'failed');
  assert.equal(failed.error, 'model timeout');
  assert.equal(compactionDividerLabel(failed), 'Compaction failed');
  assert.equal(parseCompactionEvent('CompactionFailed', {}).error, 'Compaction failed');

  const stepQueued = scopeEventStep({
    seq: 1,
    kind: 'CompactionQueued',
    payload: { reason: 'manual' },
    createdAt: '',
  });
  assert.equal(stepQueued.label, 'Session compaction queued');
  assert.equal(stepQueued.state, 'queued');
  assert.equal(stepQueued.compaction.kind, 'queued');
  const stepStarted = scopeEventStep({
    seq: 2,
    kind: 'CompactionStarted',
    payload: { reason: 'auto', tokensBefore: 120000, ceiling: 200000 },
    createdAt: '',
  });
  assert.equal(stepStarted.state, 'working');
  assert.equal(stepStarted.compaction.kind, 'started');
  const stepCompleted = scopeEventStep({
    seq: 3,
    kind: 'CompactionCompleted',
    payload: { reason: 'auto', summary: '## Objective\n\n- done', throughSeq: 2 },
    createdAt: '',
  });
  assert.equal(stepCompleted.state, 'done');
  assert.equal(stepCompleted.label, 'Compacted');
  assert.match(stepCompleted.compaction.summary, /## Objective/);
  const steps = scopeEventSteps(
    [
      { seq: 1, kind: 'CompactionQueued', payload: {}, createdAt: '' },
      { seq: 2, kind: 'CompactionStarted', payload: {}, createdAt: '' },
      { seq: 3, kind: 'CompactionCompleted', payload: { summary: 'ok' }, createdAt: '' },
      { seq: 4, kind: 'CompactionFailed', payload: { error: 'boom' }, createdAt: '' },
    ],
    true
  );
  assert.deepEqual(
    steps.map((entry) => entry.compaction?.kind),
    ['queued', 'started', 'completed', 'failed']
  );
  assert.equal(steps[3].compaction.error, 'boom');
});

test('compaction settings normalize defaults and describe the detected context window', () => {
  assert.deepEqual(COMPACTION_BUFFERS, ['10%', '15%', '20%']);
  assert.equal(CONTEXT_WINDOW_FALLBACK, 200000);
  assert.equal(DEFAULT_AUTO_COMPACTION, true);
  assert.equal(DEFAULT_COMPACTION_BUFFER, '15%');
  assert.equal(DEFAULT_COMPACTION_KEEP_TOKENS, 15000);

  assert.equal(normalizeAutoCompaction(undefined), true);
  assert.equal(normalizeAutoCompaction(true), true);
  assert.equal(normalizeAutoCompaction(false), false);
  assert.equal(normalizeCompactionBuffer('20%'), '20%');
  assert.equal(normalizeCompactionBuffer(' 10 '), '10%');
  assert.equal(normalizeCompactionBuffer('150%'), '15%');
  assert.equal(normalizeCompactionBuffer('nope'), '15%');
  assert.equal(normalizeCompactionKeepTokens(25000), 25000);
  assert.equal(normalizeCompactionKeepTokens('9000'), 9000);
  assert.equal(normalizeCompactionKeepTokens(-1), 15000);
  assert.equal(normalizeCompactionKeepTokens('bad'), 15000);
  assert.equal(normalizeContextWindow(1000000), 1000000);
  assert.equal(normalizeContextWindow(0), null);
  assert.equal(normalizeContextWindow('bad'), null);
  assert.equal(contextWindowLabel(1000000), 'Auto \u00b7 1,000,000 tokens (detected)');
  assert.equal(contextWindowLabel(null), 'Auto \u00b7 200,000 tokens (using 200,000 fallback)');
  assert.deepEqual(contextWindowInfo(null), {
    tokens: 200000,
    detected: false,
    label: 'Auto \u00b7 200,000 tokens (using 200,000 fallback)',
  });

  const oldAi = normalizeAiSettings({
    configured: true,
    tokenCeiling: 200000,
    compactionMode: 'deterministic',
  });
  assert.equal(oldAi.autoCompaction, true);
  assert.equal(oldAi.compactionBuffer, '15%');
  assert.equal(oldAi.compactionKeepTokens, 15000);
  assert.equal(oldAi.contextWindow, null);
  const newAi = normalizeAiSettings({
    configured: true,
    tokenCeiling: 50000,
    compactionMode: 'llm',
    autoCompaction: false,
    compactionBuffer: '20%',
    compactionKeepTokens: 25000,
    contextWindow: 1000000,
  });
  assert.equal(newAi.autoCompaction, false);
  assert.equal(newAi.compactionBuffer, '20%');
  assert.equal(newAi.compactionKeepTokens, 25000);
  assert.equal(newAi.contextWindow, 1000000);
  assert.equal(contextWindowLabel(newAi.contextWindow), 'Auto \u00b7 1,000,000 tokens (detected)');
});

test('compact command queues while busy or pending and sends command compact when idle', () => {
  assert.equal(isCompactCommandText('/compact'), true);
  assert.equal(isCompactCommandText(' /COMPACT \n'), true);
  assert.equal(isCompactCommandText('/compact now'), false);
  assert.equal(isCompactCommandText('/plan'), false);
  assert.equal(compactDelivery({}), 'send');
  assert.equal(compactDelivery({ busy: false, streaming: false, remoteBusy: false, pendingCount: 0 }), 'send');
  assert.equal(compactDelivery({ busy: true }), 'queue');
  assert.equal(compactDelivery({ streaming: true }), 'queue');
  assert.equal(compactDelivery({ remoteBusy: true }), 'queue');
  assert.equal(compactDelivery({ pendingCount: 1 }), 'queue');
  const payload = compactRequestPayload([{ role: 'user', content: 'hi' }], {
    mode: 'build',
    access: 'full',
  });
  assert.equal(payload.command, 'compact');
  assert.equal(payload.question, '/compact');
  assert.equal(payload.fnId, '');
  assert.deepEqual(payload.include, []);
  assert.equal(payload.agentLoop, true);
  assert.equal(payload.history.length, 1);
  assert.equal(payload.mode, 'build');
  assert.equal(payload.access, 'full');
  assert.deepEqual(pendingQueueDisplay(' /compact '), {
    compact: true,
    label: 'Session compaction queued',
  });
  assert.deepEqual(pendingQueueDisplay('normal prompt'), {
    compact: false,
    label: 'normal prompt',
  });
  assert.deepEqual(queuedCompaction(), { kind: 'queued', reason: 'manual' });

  const read = (relative) => readFileSync(join(root, relative), 'utf8');
  const composer = read('src/assistant/AssistantComposer.tsx');
  const provider = read('src/assistant/AssistantProvider.tsx');
  const queue = read('src/assistant/PendingQueue.tsx');
  const agentEvents = read('src/assistant/agentEvents.ts');
  const stream = read('src/assistant/AssistantStream.tsx');
  const settings = read('src/ai/CompactionSettings.tsx');
  const memoryTab = read('src/ai/MemoryTab.tsx');
  assert.match(composer, /label: '\/compact'/);
  assert.match(composer, /command: 'compact'/);
  assert.match(provider, /isCompactCommandText\(trimmed\)/);
  assert.match(provider, /compactCommand \? \{ command: 'compact' \}/);
  assert.match(provider, /\(compactCommand && pending\.length > 0\)/);
  assert.match(provider, /case 'compact':[\s\S]*askRef\.current\('\/compact'\)/);
  assert.match(provider, /enqueueAssistantMessage\(scope, requestPayload, 'queue'\)/);
  assert.match(queue, /CompactionDivider/);
  assert.match(queue, /pendingQueueDisplay\(item\.text\)/);
  assert.match(agentEvents, /CompactionCompleted/);
  assert.match(stream, /<CompactionDivider compaction=\{step\.compaction\}/);
  assert.match(settings, /data-compaction-context-window/);
  assert.match(settings, /data-compaction-auto/);
  assert.match(settings, /Auto-compact conversation/);
  assert.match(settings, /Recent tokens kept after compaction/);
  assert.match(settings, /Compaction buffer/);
  assert.match(settings, /Compact now/);
  assert.match(memoryTab, /<CompactionSettings/);
});

test('compaction divider renders queued, running, collapsed/expanded summary and failed states', async () => {
  const entry = `
    import React from 'react';
    import { renderToStaticMarkup } from 'react-dom/server';
    import CompactionDivider from './src/assistant/CompactionDivider';
    export function render(props) {
      return renderToStaticMarkup(React.createElement(CompactionDivider, props));
    }
  `;
  const outfile = join(outDir, 'compaction-divider-render.mjs');
  await build({
    stdin: { contents: entry, resolveDir: root, loader: 'tsx' },
    bundle: true,
    format: 'esm',
    platform: 'node',
    outfile,
    logLevel: 'silent',
    banner: {
      js: "import { createRequire as __createRequire } from 'node:module'; const require = __createRequire(import.meta.url);",
    },
  });
  const { render } = await import(pathToFileURL(outfile).href);

  const queued = render({ compaction: { kind: 'queued', reason: 'manual' } });
  assert.match(queued, /data-compaction-divider="queued"/);
  assert.match(queued, /Session compaction queued/);

  const started = render({
    compaction: { kind: 'started', reason: 'auto', tokensBefore: 120000, ceiling: 200000 },
  });
  assert.match(started, /data-compaction-divider="started"/);
  assert.match(started, /Compacting/);
  assert.match(started, /120,000 \/ 200,000 tokens/);

  const completed = {
    kind: 'completed',
    reason: 'auto',
    summary: '## Objective\n\n- Keep **orders**\n- Ship\n\n## Next Move\n\nRun tests.',
    tokensBefore: 120000,
    tokensAfter: 9000,
  };
  const collapsed = render({ compaction: completed });
  assert.match(collapsed, /data-compaction-divider="completed"/);
  assert.match(collapsed, /Compacted/);
  assert.match(collapsed, /aria-expanded="false"/);
  assert.match(collapsed, /data-compaction-toggle/);
  assert.equal(collapsed.includes('data-compaction-summary'), false);
  assert.equal(collapsed.includes('Keep'), false);

  const expanded = render({ compaction: completed, defaultOpen: true });
  assert.match(expanded, /aria-expanded="true"/);
  assert.match(expanded, /data-compaction-summary/);
  assert.match(expanded, /<h2>Objective<\/h2>/);
  assert.match(expanded, /Keep <strong>orders<\/strong>/);
  assert.match(expanded, /<h2>Next Move<\/h2>/);
  assert.match(expanded, /120,000 \u2192 9,000 tokens/);

  const failed = render({
    compaction: { kind: 'failed', reason: 'auto', error: 'provider timeout' },
  });
  assert.match(failed, /data-compaction-divider="failed"/);
  assert.match(failed, /Compaction failed/);
  assert.match(failed, /provider timeout/);
  assert.match(failed, /role="alert"/);

  const divider = readFileSync(join(root, 'src/assistant/CompactionDivider.tsx'), 'utf8');
  assert.match(divider, /useState\(defaultOpen\)/);
  assert.match(divider, /onClick=\{\(\) => setOpen/);
  assert.match(divider, /aria-expanded=\{open\}/);
  assert.match(divider, /ReactMarkdown remarkPlugins=\{\[remarkGfm\]\}/);

  const stream = readFileSync(join(root, 'src/assistant/AssistantStream.tsx'), 'utf8');
  assert.match(
    stream,
    /if \(step\.compaction\) \{[\s\S]*?<CompactionDivider compaction=\{step\.compaction\} \/>/
  );
});

test('assistant stop errors propagate instead of the generic no-answer copy', () => {
  assert.equal(assistantResponseError({ ok: false, error: 'quota exceeded' }), 'quota exceeded');
  assert.equal(assistantResponseError({ ok: true, reason: 'step_limit' }), 'Stopped: Step limit');
  assert.equal(assistantResponseError({ ok: true, reason: 'cancelled' }), 'Stopped: Cancelled');
  assert.equal(assistantResponseError({ ok: false }), null);
  assert.equal(isNonFinalReason('final'), false);
  assert.equal(isNonFinalReason('error'), true);
  const steps = scopeEventSteps(
    [
      {
        seq: 1,
        kind: 'ActionFailed',
        callId: 'engine',
        payload: { error: 'quota exceeded', retryable: false },
        createdAt: '',
      },
    ],
    true
  );
  assert.equal(steps[0].stop, true);
  assert.equal(steps[0].label, 'Stopped');
  assert.equal(steps[0].detail, 'quota exceeded');
  const read = (relative) => readFileSync(join(root, relative), 'utf8');
  const provider = read('src/assistant/AssistantProvider.tsx');
  assert.match(provider, /const stopError = assistantResponseError\(response\)/);
  assert.match(provider, /if \(stopError\) \{ setError\(stopError\); failedResponse = true; \}/);
  assert.match(provider, /const message = stopError \|\| 'The assistant returned no answer\.'/);
  const stream = read('src/assistant/AssistantStream.tsx');
  assert.match(stream, /if \(step\.stop\) return <StopBanner step=\{step\} \/>/);
  const banner = read('src/assistant/StopBanner.tsx');
  assert.match(banner, /data-stop-banner/);
  assert.match(banner, /data-stop-detail/);
});
test('runtime switch clears a stale OpenCode pill and persists the new runtime', () => {
  const base = {
    configured: true,
    baseUrl: 'https://api.vercel.ai/v1',
    model: 'deepseek/deepseek-v4.1-flash-0731',
    thinking: 'high',
    modelSource: 'provider',
    apiKeySet: true,
    apiKeyHint: null,
    enrichScans: false,
    source: 'saved',
    tokenCeiling: 200000,
    compactionMode: 'deterministic',
    agentRuntime: 'opencode',
    agentRuntimePreference: 'opencode',
    toolMode: 'code',
  };
  const staleEngine = {
    engineId: 'opencode',
    assistantSessionId: 'asst-1',
    engine: { id: 'opencode', name: 'OpenCode', version: '1.19.5', available: true },
    session: null,
    sessions: [],
  };
  const before = assistantEngineView(base, staleEngine, 'opencode', true);
  assert.equal(before.engineName, 'OpenCode');
  assert.equal(
    assistantHeader.sessionPillSummary({
      engineName: before.engineName,
      modeLabel: TOOL_MODE_LABEL.code,
      sessionCount: 1,
    }),
    'OpenCode \u00b7 Code \u00b7 1'
  );

  const optimistic = optimisticSettingsForRuntime(base, 'builtin');
  assert.equal(optimistic.agentRuntimePreference, 'builtin');
  assert.equal(optimistic.agentRuntime, 'builtin');
  const after = assistantEngineView(optimistic, staleEngine, 'opencode', true);
  assert.equal(after.runtimeId, 'builtin');
  assert.equal(after.engineName, 'Built-in');
  assert.equal(after.engineAvailable, true);
  assert.equal(
    assistantHeader.sessionPillSummary({
      engineName: after.engineName,
      modeLabel: TOOL_MODE_LABEL[optimistic.toolMode],
      sessionCount: 1,
    }),
    'Built-in \u00b7 Code \u00b7 1'
  );

  const payload = aiSettingsUpdateFrom(optimistic, { agentRuntime: 'builtin' });
  assert.equal(payload.agentRuntime, 'builtin');
  assert.equal(payload.toolMode, 'code');
  assert.equal(payload.model, base.model);

  // Auto keeps following the server descriptor; explicit OpenCode beats a Built-in descriptor.
  const auto = assistantEngineView({ ...base, agentRuntimePreference: 'auto' }, staleEngine, 'builtin', true);
  assert.equal(auto.engineName, 'OpenCode');
  const opencode = assistantEngineView(
    optimisticSettingsForRuntime({ ...base, agentRuntimePreference: 'builtin' }, 'opencode'),
    { ...staleEngine, engineId: 'builtin', engine: { ...staleEngine.engine, id: 'builtin', name: 'Built-in' } },
    'builtin',
    true
  );
  assert.equal(opencode.engineName, 'OpenCode');

  // Reload regression: persisted Built-in settings never show a leftover OpenCode session pill.
  const reloaded = assistantEngineView(
    { ...base, agentRuntimePreference: 'builtin', agentRuntime: 'builtin' },
    staleEngine,
    'opencode',
    true
  );
  assert.equal(reloaded.engineName, 'Built-in');
});

test('model, thinking and tool-mode switches update settings and catalog optimistically', () => {
  const base = {
    configured: true,
    baseUrl: 'http://localhost:11434/v1',
    model: 'old/model',
    thinking: 'high',
    modelSource: 'provider',
    apiKeySet: false,
    apiKeyHint: null,
    enrichScans: true,
    source: 'saved',
    tokenCeiling: 200000,
    compactionMode: 'deterministic',
    agentRuntime: 'builtin',
    agentRuntimePreference: 'builtin',
    toolMode: 'mcp',
  };
  assert.equal(normalizeThinkingValue(' Default '), '');
  assert.equal(normalizeThinkingValue(' HIGH '), 'high');

  const modelSwitch = optimisticSettingsForModel(base, {
    model: 'deepseek/deepseek-v4.1-flash-0731',
    thinking: 'Default',
    modelSource: 'provider',
  });
  assert.equal(modelSwitch.model, 'deepseek/deepseek-v4.1-flash-0731');
  assert.equal(modelSwitch.thinking, '');
  assert.equal(modelSwitch.agentRuntimePreference, 'builtin');
  assert.equal(modelSwitch.toolMode, 'mcp');

  const catalog = optimisticCatalogForModel(
    { engines: [], models: [], current: { model: 'old/model', thinking: 'high', source: 'provider' } },
    { model: modelSwitch.model, thinking: 'default', source: 'provider' }
  );
  assert.equal(catalog.current.model, 'deepseek/deepseek-v4.1-flash-0731');
  assert.equal(catalog.current.thinking, '');

  const payload = aiSettingsUpdateFrom(modelSwitch, {
    model: modelSwitch.model,
    thinking: modelSwitch.thinking,
    modelSource: modelSwitch.modelSource,
  });
  assert.equal(payload.model, modelSwitch.model);
  assert.equal(payload.thinking, '');
  assert.equal(payload.modelSource, 'provider');
  assert.equal(payload.agentRuntime, 'builtin');

  const toolSwitch = optimisticSettingsForToolMode(base, 'code');
  assert.equal(toolSwitch.toolMode, 'code');
  assert.equal(toolSwitch.model, base.model);
  assert.equal(aiSettingsUpdateFrom(toolSwitch, { toolMode: 'code' }).toolMode, 'code');

  const profiles = [
    { id: 'p1', name: 'Local', baseUrl: 'http://localhost:11434/v1', apiKeySet: false, apiKeyHint: null, loopback: true, model: 'qwen/qwen3', thinking: 'low', models: ['qwen/qwen3'], active: true },
    { id: 'p2', name: 'Vercel', baseUrl: 'https://api.vercel.ai/v1', apiKeySet: true, apiKeyHint: '\u20261234', loopback: false, model: 'deepseek/deepseek-v4.1-flash-0731', thinking: '', models: [], active: false },
  ];
  const profileSwitch = optimisticSettingsForProfile({ ...base, profiles, activeProfileId: 'p1' }, profiles, 'p2');
  assert.equal(profileSwitch.activeProfileId, 'p2');
  assert.equal(profileSwitch.model, 'deepseek/deepseek-v4.1-flash-0731');
  assert.equal(profileSwitch.modelSource, 'provider');
  assert.equal(profileSwitch.thinking, '');
  assert.equal(profileSwitch.profiles.find((entry) => entry.id === 'p2').active, true);
});

test('switch notices render model, effort, agent, runtime and tool-mode divider copy', () => {
  assert.equal(switchNoticeLabel('model', 'deepseek/deepseek-v4.1-flash-0731'), 'Switched model to deepseek/deepseek-v4.1-flash-0731');
  assert.equal(switchNoticeLabel('effort', 'high'), 'Switched effort to High');
  assert.equal(switchNoticeLabel('effort', 'default'), 'Switched effort to Default');
  assert.equal(switchNoticeLabel('agent', 'build'), 'Switched agent to Build');
  assert.equal(switchNoticeLabel('agent', 'plan'), 'Switched agent to Plan');
  assert.equal(switchNoticeLabel('runtime', 'builtin'), 'Switched runtime to Built-in');
  assert.equal(switchNoticeLabel('runtime', 'opencode'), 'Switched runtime to OpenCode');
  assert.equal(switchNoticeLabel('toolMode', 'code'), 'Switched tool mode to Code');
  assert.equal(SWITCH_NOTICE_TTL_MS >= 3000, true);
  assert.equal(SWITCH_NOTICE_LIMIT, 4);

  let id = 0;
  const added = buildSwitchNotices(
    [
      { kind: 'model', value: 'deepseek/deepseek-v4.1-flash-0731' },
      { kind: 'effort', value: 'high' },
    ],
    () => ++id,
    100
  );
  assert.deepEqual(added.map((entry) => entry.id), [1, 2]);
  assert.equal(added[1].label, 'Switched effort to High');
  const merged = mergeSwitchNotices(
    [{ id: 0, kind: 'runtime', label: 'Switched runtime to Built-in', at: 1 }],
    added
  );
  assert.equal(merged.length, 3);
  const trimmed = mergeSwitchNotices(merged, buildSwitchNotices([{ kind: 'agent', value: 'plan' }], () => ++id, 101), 2);
  assert.equal(trimmed.length, 2);
  assert.equal(trimmed[1].label, 'Switched agent to Plan');
  assert.deepEqual(removeSwitchNotices(merged, new Set([1])).map((entry) => entry.id), [0, 2]);

  assert.equal(normalizeAgentMode('plan'), 'plan');
  assert.equal(normalizeAgentMode('weird'), 'build');
  assert.equal(agentModeKey('root-a'), 'fnscope-agent-mode:root-a');
  assert.equal(loadAgentMode(''), 'build');
  assert.equal(typeof saveAgentMode, 'function');

  const notice = readFileSync(join(root, 'src/assistant/SwitchNotice.tsx'), 'utf8');
  assert.match(notice, /data-assistant-switch-notice=\{notice\.kind\}/);
  assert.match(notice, /role="status"/);
  assert.match(notice, /data-assistant-switch-notices/);
  assert.match(notice, /ArrowLeftRight/);
});

test('settings saves broadcast, refresh assistant runtime state and clear stale engine info', () => {
  const read = (relative) => readFileSync(join(root, relative), 'utf8');
  const sync = read('src/ai/aiSync.ts');
  assert.equal(AI_SYNC_CHANNEL, 'fnscope-ai-sync');
  assert.deepEqual(normalizeAiSyncMessage({ type: 'settings-changed', stamp: 12.9, sender: ' win-a ' }), {
    type: 'settings-changed',
    stamp: 12,
    sender: 'win-a',
  });
  assert.equal(normalizeAiSyncMessage({ type: 'settings-changed', stamp: -1 }), null);
  assert.equal(normalizeAiSyncMessage({ type: 'other' }), null);
  assert.match(sync, /new BroadcastChannel\(AI_SYNC_CHANNEL\)/);
  assert.match(sync, /broadcastAiSettingsChanged/);

  const app = read('src/App.tsx');
  assert.match(app, /broadcastAiSettingsChanged\(\); setAiRevision/);
  const index = read('src/ai/index.ts');
  assert.match(index, /export \{ broadcastAiSettingsChanged \} from '\.\/aiSync'/);

  const hook = read('src/assistant/useAssistantAi.ts');
  assert.match(hook, /fetchHealth\(\)/);
  assert.match(hook, /fetchAiSettings\(\)/);
  assert.match(hook, /fetchAgentCatalog\(\)/);
  assert.match(hook, /openAiSync\(/);
  assert.match(hook, /broadcastAiSettingsChanged\(senderRef\.current\)/);
  assert.match(hook, /applySettings\(optimistic\)/);
  assert.match(hook, /restore\(snapshot\)/);
  assert.match(hook, /removeNotices\(noticeIds\)/);
  assert.match(hook, /saveRuntimePreference/);
  assert.match(hook, /bumpEpoch\(\)/);

  const provider = read('src/assistant/AssistantProvider.tsx');
  assert.match(provider, /useAssistantAi\(\{/);
  assert.match(provider, /useSwitchNotices\(\)/);
  assert.match(provider, /saveRuntimePreference/);
  assert.match(provider, /switchNotices: switchNotices\.notices/);
  assert.match(provider, /saveAgentMode\(projectKey, value\)/);
  assert.match(provider, /persistComposerMode\(scope\.id, value\)/);
  assert.match(read('src/assistant/composerDraft.ts'), /export function persistComposerMode/);
  assert.match(provider, /switchNotices\.announce\(\[\{ kind: 'agent', value \}\]\)/);
  assert.match(provider, /setMode: setModeState/);

  const panel = read('src/assistant/AssistantPanel.tsx');
  assert.match(panel, /assistantEngineView\(aiSettings, engineInfo, agentRuntime, configured\)/);
  assert.match(panel, /\}, \[scopeId, sessionId, turns\.length, busy, aiEpoch\]\);/);
  assert.match(panel, /\}, \[open, scopeId, aiEpoch\]\);/);
  assert.match(panel, /<SwitchNoticeList notices=\{switchNotices\} \/>/);
  assert.match(panel, /onClick=\{\(\) => setMode\(mode === 'plan' \? 'build' : 'plan'\)\}/);

  const dialog = read('src/ai/AiSettingsDialog.tsx');
  assert.match(dialog, /onChange=\{\(value\) => void handleRuntimeChange\(value\)\}/);
  assert.match(dialog, /assistant\.saveRuntimePreference\(next\)/);
  assert.match(dialog, /onChange=\{\(value\) => void handleToolModeChange\(value\)\}/);
  assert.match(dialog, /assistant\.saveToolMode\(next\)/);
  assert.match(dialog, /onChoose=\{\(choice\) => void handleModelSwitch\(choice\)\}/);
  assert.match(dialog, /assistant\.saveModelChoice\(choice\.model, nextThinking, choice\.source\)/);
  assert.match(dialog, /onChange=\{\(value\) => void handleThinkingChange\(value\)\}/);
  assert.match(dialog, /assistant\.saveModelChoice\(model, next, modelSource \|\| undefined\)/);
  assert.match(dialog, /selectedThinking=\{thinking\} selectedSource=\{modelSource\}/);
  assert.match(dialog, /<AgentsTab/);
  assert.match(read('src/assistant/useComposerDraft.ts'), /loadAgentMode\(projectKey\)/);
});

test('code run cards stay collapsed by default and keep summary and failures visible', async () => {
  const read = (relative) => readFileSync(join(root, relative), 'utf8');
  const card = read('src/assistant/CodeRunCard.tsx');
  assert.equal(/<details\s+open\b/.test(card), false, 'no default-open code run details');
  assert.match(card, /<details data-code-run-details className="group">/);
  assert.match(card, /data-code-run-summary/);
  assert.match(card, /failed \? 'text-err' : 'text-faint'/);
  assert.match(card, /group-open:rotate-90/);

  const entry = `
    import React from 'react';
    import { renderToStaticMarkup } from 'react-dom/server';
    import CodeRunCard from './src/assistant/CodeRunCard';
    export function render(props) {
      return renderToStaticMarkup(React.createElement('ul', null, React.createElement(CodeRunCard, props)));
    }
  `;
  const outfile = join(outDir, 'code-run-card-render.mjs');
  await build({
    stdin: { contents: entry, resolveDir: root, loader: 'tsx' },
    bundle: true,
    format: 'esm',
    platform: 'node',
    outfile,
    logLevel: 'silent',
    banner: {
      js: "import { createRequire as __createRequire } from 'node:module'; const require = __createRequire(import.meta.url);",
    },
  });
  const { render } = await import(pathToFileURL(outfile).href);
  const step = {
    id: 'event-2',
    kind: 'Observation',
    label: 'ran code',
    state: 'done',
    input: 'const total = 40 + 2;\nreturn { total };',
    output: '{"calls":[]}',
    durationMs: 140,
  };
  const ok = render({
    step,
    parsed: { calls: [], callsTotal: 0, elapsedMs: 140, result: { total: 42 } },
  });
  const okTag = ok.match(/<details[^>]*>/)?.[0] ?? '';
  assert.match(okTag, /data-code-run-details/);
  assert.equal(/\bopen\b/.test(okTag), false, 'successful code run renders collapsed');
  assert.match(ok, /data-code-run-summary/);
  assert.match(ok, /0 calls/);
  assert.match(ok, /140ms/);
  assert.match(ok, /const total = 40 \+ 2/);
  assert.match(ok, /data-code-run-result/);
  assert.equal(ok.includes('overscroll-contain'), false);
  assert.match(ok, /max-h-44 overflow-auto/);

  const failed = render({
    step: { ...step, state: 'failed', detail: 'boom' },
    parsed: { calls: [], error: { message: 'boom' }, elapsedMs: 10 },
  });
  const failedTag = failed.match(/<details[^>]*>/)?.[0] ?? '';
  assert.equal(/\bopen\b/.test(failedTag), false, 'failed code run also starts collapsed');
  assert.match(failed, /text-err/);
  assert.match(failed, /data-code-run-summary[^>]*>boom/);
});

test('answered questions project into a quiet transcript history and refresh after settle', async () => {
  const rows = [
    {
      id: 'q_pending',
      turnId: 'trn_1',
      status: 'pending',
      questions: [{ header: 'Pending', question: 'Still waiting?', options: [], multiple: false, custom: true }],
      answers: [],
    },
    {
      id: 'q_answered',
      turnId: 'trn_1',
      status: 'answered',
      questions: [
        { header: 'HTTP LAYER DELIVERABLE', question: 'Ship the HTTP layer?', options: [], multiple: false, custom: true },
        { header: 'STARTUP SEED', question: 'Which seed sources?', options: [], multiple: true, custom: true },
      ],
      answers: [['Yes'], ['Users', 'custom seed']],
    },
    {
      id: 'q_rejected',
      turnId: 'trn_2',
      status: 'rejected',
      questions: [{ header: 'Extra', question: 'Dismissed?', options: [], multiple: false, custom: true }],
      answers: [],
    },
    {
      id: 'q_free',
      turnId: 'trn_3',
      status: 'answered',
      questions: [
        {
          header: '',
          question: 'A very long question label that should be shortened for the quiet timeline output',
          options: [],
          multiple: false,
          custom: true,
        },
      ],
      answers: [['my typed answer']],
    },
    { id: 'q_bad', turnId: 'trn_4', status: 'answered', questions: [], answers: [] },
  ];
  const entries = answeredQuestionEntries(rows);
  assert.deepEqual(entries.map((entry) => entry.id), ['q_answered', 'q_rejected', 'q_free']);
  assert.equal(entries[0].status, 'answered');
  assert.equal(entries[0].outcome, 'Answered');
  assert.equal(entries[0].label, 'HTTP LAYER DELIVERABLE');
  assert.deepEqual(entries[0].items.map((item) => item.header), ['HTTP LAYER DELIVERABLE', 'STARTUP SEED']);
  assert.deepEqual(entries[0].items.map((item) => item.answers), [['Yes'], ['Users', 'custom seed']]);
  assert.equal(entries[1].status, 'rejected');
  assert.equal(entries[1].outcome, 'Dismissed');
  assert.equal(entries[2].label.endsWith('\u2026'), true);
  assert.equal(entries[2].label.length <= 48, true);
  assert.equal(answeredQuestionAnswerText(['Users', 'custom seed']), 'Users, custom seed');
  assert.equal(answeredQuestionAnswerText([]), 'No answer recorded');
  assert.equal(ANSWERED_QUESTIONS_EVENT, 'fnscope:questions-updated');

  const eventEntry = answeredQuestionEntryFromEvent({
    questionId: 'q_event',
    turnId: 'trn_9',
    status: 'answered',
    questions: [{ header: 'STACK', question: 'Which stack?', options: [] }],
    answers: [['TypeScript', 'NestJS']],
  });
  assert.equal(eventEntry?.id, 'q_event');
  assert.equal(eventEntry?.outcome, 'Answered');
  assert.equal(eventEntry?.label, 'STACK');
  assert.deepEqual(eventEntry?.items[0].answers, ['TypeScript', 'NestJS']);
  assert.equal(answeredQuestionEntryFromEvent({ questionId: '', status: 'answered' }), null);
  const projected = scopeEventStep({
    seq: 12,
    kind: 'QuestionAnswered',
    callId: null,
    payload: {
      questionId: 'q_event',
      turnId: 'trn_9',
      status: 'answered',
      questions: [{ header: 'STACK', question: 'Which stack?', options: [] }],
      answers: [['TypeScript', 'NestJS']],
    },
    createdAt: '',
  });
  assert.equal(projected?.kind, 'QuestionAnswered');
  assert.equal(projected?.answeredQuestion?.id, 'q_event');

  const entry = `
    import React from 'react';
    import { renderToStaticMarkup } from 'react-dom/server';
    import { AnsweredQuestionList } from './src/assistant/AnsweredQuestions';
    export function render(props) {
      return renderToStaticMarkup(React.createElement(AnsweredQuestionList, props));
    }
  `;
  const outfile = join(outDir, 'answered-questions-render.mjs');
  await build({
    stdin: { contents: entry, resolveDir: root, loader: 'tsx' },
    bundle: true,
    format: 'esm',
    platform: 'node',
    outfile,
    logLevel: 'silent',
    banner: {
      js: "import { createRequire as __createRequire } from 'node:module'; const require = __createRequire(import.meta.url);",
    },
  });
  const { render } = await import(pathToFileURL(outfile).href);
  const html = render({ entries });
  assert.match(html, /data-answered-questions/);
  assert.match(html, /data-answered-question="q_answered"/);
  assert.match(html, /data-question-status="answered"/);
  assert.match(html, /Answered/);
  assert.match(html, /HTTP LAYER DELIVERABLE/);
  assert.match(html, /STARTUP SEED/);
  assert.match(html, /Yes/);
  assert.match(html, /Users, custom seed/);
  assert.match(html, /data-answered-question="q_rejected"/);
  assert.match(html, /Dismissed/);
  assert.match(html, /No answer recorded/);
  assert.match(html, /my typed answer/);
  assert.equal(html.includes('q_pending'), false);
  assert.equal(html.includes('text-err'), false, 'answered history stays muted, never error red');
  assert.match(html, /text-muted/);

  const read = (relative) => readFileSync(join(root, relative), 'utf8');
  const panel = read('src/assistant/AssistantPanel.tsx');
  const stream = read('src/assistant/AssistantStream.tsx');
  const events = read('src/assistant/agentEvents.ts');
  const dock = read('src/assistant/QuestionDock.tsx');
  const history = read('src/assistant/AnsweredQuestions.tsx');
  const helper = read('src/assistant/answeredQuestionHistory.ts');
  assert.equal(panel.includes('<AnsweredQuestions'), false, 'answer summary is no longer pinned after all turns');
  assert.match(panel, /orderedTurns\.map[\s\S]*<SwitchNoticeList/);
  assert.match(stream, /if \(step\.answeredQuestion\) return <AnsweredQuestionRow/);
  assert.match(events, /case 'QuestionAnswered'/);
  assert.match(events, /answeredQuestionEntryFromEvent\(payload\)/);
  assert.equal(dock.includes('ANSWERED_QUESTIONS_EVENT'), false);
  assert.equal(history.includes('fetchOrchestratorQuestions'), false);
  assert.match(history, /export function AnsweredQuestionRow/);
  assert.match(helper, /export function answeredQuestionEntryFromEvent/);
  assert.match(helper, /row\.status === 'pending'/);
  assert.match(helper, /export function answeredQuestionEntries/);
});

test('subagent rail projection keeps only active rows, sorts and bounds them', async () => {
  const sessions = [
    { id: 'main_1', sessionKind: 'main', status: 'running', label: 'Orchestrator', eventScopeId: 's1' },
    { id: 'wat_1', sessionKind: 'watcher', status: 'running', label: 'Watcher', eventScopeId: 's9' },
    {
      id: 'sub_a',
      sessionKind: 'subagent',
      status: 'queued',
      label: 'Plan tests',
      eventScopeId: 's1.200',
      updatedAt: '2026-12-31T10:05:00Z',
    },
    {
      id: 'sub_b',
      sessionKind: 'subagent',
      status: 'running',
      label: 'Explore code',
      eventScopeId: 's1.100',
      updatedAt: '2026-12-31T10:02:00Z',
    },
    {
      id: 'sub_c',
      sessionKind: 'subagent',
      status: 'running',
      label: 'Recent build',
      eventScopeId: 's1.300',
      updatedAt: '2026-12-31T10:09:00Z',
    },
    { id: 'sub_idle', sessionKind: 'subagent', status: 'idle', label: 'Idle worker' },
    { id: 'sub_suspended', sessionKind: 'subagent', status: 'suspended', label: 'Suspended worker' },
  ];
  const turns = [
    {
      childScopes: {
        's1.100': [
          { kind: 'Observation', payload: { summary: 'Read src/a.ts' } },
          { kind: 'ActionStarted', payload: { label: 'Running tests' } },
        ],
      },
      events: [
        { kind: 'Observation', payload: { childScopeId: 's1.200', summary: 'Delegated scope task' } },
      ],
    },
  ];
  assert.equal(SUBAGENT_RAIL_MAX_HEIGHT_PX, 184);
  assert.equal(SUBAGENT_RAIL_MAX_ROWS, 8);

  const rows = activeSubagentRows(sessions, turns);
  assert.deepEqual(rows.map((row) => row.id), ['sub_c', 'sub_b', 'sub_a']);
  assert.equal(rows[1].detail, 'Running tests');
  assert.equal(rows[2].detail, 'Delegated scope task');
  assert.equal(rows[0].scopeId, 's1.300');

  const summary = subagentRailSummary(sessions, turns);
  assert.equal(summary.visible.length, 3);
  assert.equal(summary.activeCount, 3);
  assert.equal(summary.hiddenCount, 0);
  assert.equal(summary.totalCount, 5);
  assert.equal(summary.inactiveCount, 2);
  assert.equal(summary.hasSubagents, true);
  assert.equal(summary.maxHeightPx, 184);
  assert.equal(summary.maxRows, 8);

  const bounded = subagentRailSummary(sessions, turns, 2);
  assert.deepEqual(bounded.visible.map((row) => row.id), ['sub_c', 'sub_b']);
  assert.equal(bounded.activeCount, 3);
  assert.equal(bounded.hiddenCount, 1);
  assert.equal(bounded.maxRows, 2);

  const noSubagents = subagentRailSummary([sessions[0], sessions[1]], turns);
  assert.equal(noSubagents.hasSubagents, false);
  assert.deepEqual(noSubagents.visible, []);
  assert.equal(noSubagents.totalCount, 0);
  const dormant = subagentRailSummary([sessions[5], sessions[6]], turns);
  assert.equal(dormant.hasSubagents, true);
  assert.equal(dormant.activeCount, 0);
  assert.equal(dormant.inactiveCount, 2);
  assert.deepEqual(dormant.visible, []);

  const entry = `
    import React from 'react';
    import { renderToStaticMarkup } from 'react-dom/server';
    import ActiveSubagents from './src/assistant/ActiveSubagents';
    export function render(props) {
      return renderToStaticMarkup(React.createElement(ActiveSubagents, props));
    }
  `;
  const outfile = join(outDir, 'active-subagents-render.mjs');
  await build({
    stdin: { contents: entry, resolveDir: root, loader: 'tsx' },
    bundle: true,
    format: 'esm',
    platform: 'node',
    outfile,
    logLevel: 'silent',
    banner: {
      js: "import { createRequire as __createRequire } from 'node:module'; const require = __createRequire(import.meta.url);",
    },
  });
  const { render } = await import(pathToFileURL(outfile).href);
  const html = render({ summary });
  assert.match(html, /data-active-subagents/);
  assert.match(html, /data-subagent-row="sub_c"/);
  assert.match(html, /data-subagent-status="running"/);
  assert.match(html, /Recent build/);
  assert.match(html, /data-subagent-row="sub_b"/);
  assert.match(html, /Running tests/);
  assert.match(html, /data-subagent-row="sub_a"/);
  assert.match(html, /Delegated scope task/);
  assert.match(html, /animate-pulse/);
  assert.equal(html.includes('sub_idle'), false);
  assert.equal(html.includes('sub_suspended'), false);
  const emptyHtml = render({ summary: dormant });
  assert.match(emptyHtml, /data-active-subagents-empty/);
  assert.match(emptyHtml, /No active subagents\./);
  const overflowHtml = render({ summary: bounded });
  assert.match(overflowHtml, /data-subagent-overflow/);
  assert.match(overflowHtml, /\+1 more active/);

  const read = (relative) => readFileSync(join(root, relative), 'utf8');
  const rail = read('src/assistant/AssistantSideRail.tsx');
  const helper = read('src/assistant/subagentRail.ts');
  assert.match(rail, /fetchAgentSessions\(scope, controller\.signal\)/);
  assert.match(rail, /pollIntervalMs\(sessionsLive\)/);
  assert.match(rail, /pollIntervalMs\(watchersLive\)/);
  const watcherDockSource = read('src/watchers/WatcherStickerDock.tsx');
  assert.match(watcherDockSource, /pollIntervalMs\(live\)/);
  const pollingHelper = read('src/state/polling.ts');
  assert.match(pollingHelper, /export const IDLE_POLL_MS = 15000/);
  assert.match(pollingHelper, /export function isActiveSessionStatus/);
  assert.match(rail, /subagentRailSummary\(sessions, turns\)/);
  assert.match(rail, /subagentSummary\.hasSubagents \?/);
  assert.match(rail, /data-rail-subagents/);
  assert.match(
    rail,
    /data-rail-subagents[\s\S]*max-h-\[184px\] min-h-0 shrink-0 flex-col rounded-xl border border-line bg-panel\/70 p-3/
  );
  assert.match(rail, /<RailScroll className="flex-1">[\s\S]*<ActiveSubagents summary=\{subagentSummary\} \/>/);
  assert.match(helper, /export function activeSubagentRows/);
  assert.match(helper, /export function subagentRailSummary/);
  assert.match(helper, /export const SUBAGENT_RAIL_MAX_HEIGHT_PX = 184/);
  assert.match(helper, /export const SUBAGENT_RAIL_MAX_ROWS = 8/);
  const doc = readFileSync(join(root, '..', 'docs/concepts/assistant-sidebar-subagents.md'), 'utf8');
  assert.match(doc, /^# /);
  assert.match(doc, /subagentRail\.ts/);
  assert.match(doc, /ActiveSubagents\.tsx/);
  assert.match(doc, /non-goals/i);
});

test('compaction divider is reachable from the timeline stream and renders collapsed', async () => {
  const entry = `
    import React from 'react';
    import { renderToStaticMarkup } from 'react-dom/server';
    import { ToastProvider } from './src/components/Toast';
    import AssistantScopeStream from './src/assistant/AssistantStream';
    export function render(props) {
      return renderToStaticMarkup(React.createElement(ToastProvider, null, React.createElement(AssistantScopeStream, props)));
    }
  `;
  const outfile = join(outDir, 'compaction-timeline-render.mjs');
  await build({
    stdin: { contents: entry, resolveDir: root, loader: 'tsx' },
    bundle: true,
    format: 'esm',
    platform: 'node',
    outfile,
    logLevel: 'silent',
    banner: {
      js: "import { createRequire as __createRequire } from 'node:module'; const require = __createRequire(import.meta.url);",
    },
  });
  const { render } = await import(pathToFileURL(outfile).href);
  const html = render({
    turn: {
      id: 1,
      role: 'assistant',
      content: '',
      events: [
        {
          seq: 1,
          kind: 'CompactionCompleted',
          payload: {
            reason: 'auto',
            summary: '## Objective\n\n- Keep orders',
            throughSeq: 1,
            tokensBefore: 120000,
            tokensAfter: 9000,
          },
          createdAt: '2026-12-31T01:00:00Z',
        },
      ],
    },
    meta: {
      id: 's1',
      state: 'sealed',
      phase: 'complete',
      summary: 'Compacted',
      title: 'Execution Scope',
      footer: 'Scope sealed',
      tasksDone: 0,
      tasksTotal: 0,
    },
    nowMs: 0,
    onReplyPermission: async () => {},
    onShowTerminal: () => {},
  });
  assert.match(html, /data-compaction-divider="completed"/);
  assert.match(html, /Compacted/);
  assert.match(html, /aria-expanded="false"/);
  assert.equal(html.includes('data-compaction-summary'), false);
  assert.equal(html.includes('Keep orders'), false);
});

test('browser chrome shortcuts are blocked in desktop windows without breaking app shortcuts', () => {
  assert.equal(isBrowserChromeShortcut({ key: 'j', ctrlKey: true }), true);
  assert.equal(isBrowserChromeShortcut({ key: 'J', metaKey: true }), true);
  assert.equal(isBrowserChromeShortcut({ key: 'j', ctrlKey: true, shiftKey: true }), true);
  assert.equal(isBrowserChromeShortcut({ key: 'F12' }), true);
  assert.equal(isBrowserChromeShortcut({ key: 'ArrowLeft', altKey: true }), true);
  assert.equal(isBrowserChromeShortcut({ key: 'k', ctrlKey: true }), false);
  assert.equal(isBrowserChromeShortcut({ key: 'j' }), false);
  assert.equal(isEditableTarget(null), false);
  const calls = { prevented: 0, stopped: 0 };
  const event = (overrides) => ({
    key: 'j',
    ctrlKey: true,
    metaKey: false,
    shiftKey: false,
    altKey: false,
    preventDefault: () => { calls.prevented += 1; },
    stopPropagation: () => { calls.stopped += 1; },
    ...overrides,
  });
  assert.equal(blockBrowserChromeShortcut(event({}), { allowCtrlJ: true }), false);
  assert.equal(calls.prevented, 0);
  assert.equal(blockBrowserChromeShortcut(event({ key: 'ArrowLeft', ctrlKey: false, altKey: true }), { allowAltHistory: true }), false);
  assert.equal(blockBrowserChromeShortcut(event({ key: 'p' })), true);
  assert.equal(calls.prevented, 1);
  assert.equal(calls.stopped, 1);
  const read = (relative) => readFileSync(join(root, relative), 'utf8');
  const windowSource = read('src/apiworkbench/workspaceWindow.tsx');
  assert.match(windowSource, /import WebviewGuard from '\.\.\/components\/WebviewGuard'/);
  assert.match(windowSource, /<WebviewGuard \/>/);
  const menu = read('src/components/AppMenuBar.tsx');
  assert.match(menu, /blockBrowserChromeShortcut\(event, \{ allowCtrlJ: true, allowAltHistory: true \}\)/);
  const guard = read('src/components/WebviewGuard.tsx');
  assert.match(guard, /installWebviewShortcutGuard\(\{ blockContextMenu: true \}\)/);
});

test('step-limit watcher events project to review, continue, pause and stop states', () => {
  const review = stepLimitNotice('StepLimitReached', {
    decision: 'review',
    reason: 'Checking progress at the step limit.',
    step: 24,
    limit: 24,
    softChunk: 24,
    autoContinues: 0,
    autoCap: 3,
    hardLimit: 192,
  });
  assert.equal(review.kind, 'review');
  assert.match(stepLimitHeadline(review), /Checking progress at the step limit/);

  const continued = stepLimitNotice('StepLimitContinued', {
    decision: 'auto',
    reason: 'still making progress',
    step: 24,
    limit: 48,
    softChunk: 24,
    automatic: true,
    autoContinues: 1,
    autoCap: 3,
    hardLimit: 192,
  });
  assert.equal(continued.kind, 'continued');
  assert.equal(stepLimitHeadline(continued), 'Continuing automatically — still making progress');

  const paused = stepLimitNotice('StepLimitPaused', {
    decision: 'ask_user',
    reason: 'confirm whether to keep going',
    step: 48,
    limit: 48,
    softChunk: 24,
    scopeId: 's2',
    autoContinues: 3,
    autoCap: 3,
    hardLimit: 192,
  });
  assert.equal(paused.kind, 'paused');
  assert.equal(paused.scopeId, 's2');
  assert.equal(stepLimitHeadline(paused), 'confirm whether to keep going');

  const stopped = stepLimitNotice('StepLimitPaused', {
    decision: 'stop',
    reason: 'Hard step cap reached (192 steps); automatic continuation is disabled.',
    step: 192,
    limit: 192,
    softChunk: 24,
    hardLimit: 192,
  });
  assert.equal(stopped.kind, 'stopped');
  assert.match(stepLimitHeadline(stopped), /Hard step cap reached/);

  const steps = scopeEventSteps([
    {
      seq: 1,
      kind: 'StepLimitPaused',
      payload: { decision: 'ask_user', reason: 'confirm', step: 24, scopeId: 's2' },
      createdAt: '',
    },
    {
      seq: 2,
      kind: 'StepLimitContinued',
      payload: { decision: 'user', reason: 'User continued after the step-limit pause.', automatic: false, step: 24 },
      createdAt: '',
    },
  ]);
  assert.equal(steps.length, 1, 'paused and continued collapse into one notice row');
  assert.equal(steps[0].kind, 'StepLimitContinued');
  assert.equal(steps[0].state, 'info');
  assert.equal(steps[0].stepLimit.kind, 'continued');
  assert.equal(stepLimitHeadline(steps[0].stepLimit), 'Continuing — User continued after the step-limit pause.');

  const api = readFileSync(join(root, 'src/assistant/orchestratorApi.ts'), 'utf8');
  assert.match(api, /\/assistant\/step-limit\/continue/);
  assert.match(api, /executionScopeId/);
  const notice = readFileSync(join(root, 'src/assistant/StepLimitNotice.tsx'), 'utf8');
  assert.match(notice, /data-step-limit-continue/);
  assert.match(notice, /data-step-limit="paused"/);
  assert.match(notice, /data-step-limit="stopped"/);
  assert.match(notice, /Continue is unavailable at the hard cap/);
  assert.match(notice, /disabled=\{busy\}/);
  assert.match(notice, /data-step-limit-error/);
  const stream = readFileSync(join(root, 'src/assistant/AssistantStream.tsx'), 'utf8');
  assert.match(stream, /if \(step\.stepLimit\) return <StepLimitNotice step=\{step\} projectScopeId=\{projectScopeId\} \/>/);
});

test('provider retry events project to a live waiting notice and resolved marker', async () => {
  const waiting = providerRetryNotice('ProviderRetrying', {
    attempt: 2,
    maxAttempts: 8,
    delayMs: 4000,
    reason: 'HTTP 503',
  });
  assert.deepEqual(waiting, {
    phase: 'waiting',
    label: 'Attempt 2/8 — retrying in 4s · HTTP 503',
    attempt: 2,
    maxAttempts: 8,
    delayMs: 4000,
    reason: 'HTTP 503',
    retries: 0,
  });
  assert.equal(providerRetryNotice('ProviderRetrying', { attempt: 0 }), null);
  assert.equal(formatRetryDelay(250), '250ms');
  assert.equal(formatRetryDelay(1500), '1.5s');
  assert.equal(formatRetryDelay(30000), '30s');
  const resolved = providerRetryNotice('ProviderRetryResolved', { retries: 2 });
  assert.equal(resolved?.phase, 'resolved');
  assert.equal(resolved?.label, 'Provider reconnected after 2 retries');
  assert.equal(providerRetryNotice('ProviderRetryResolved', { retries: 0 }), null);

  const agentEvents = await bundle('src/assistant/agentEvents.ts', 'agent-events-retry');
  const waitingRow = agentEvents.scopeEventStep({
    seq: 0,
    kind: 'ProviderRetrying',
    callId: null,
    payload: { attempt: 1, maxAttempts: 8, delayMs: 1000, reason: 'connection refused' },
    createdAt: '',
  });
  assert.equal(waitingRow?.retry?.phase, 'waiting');
  assert.equal(waitingRow?.state, 'working');
  const resolvedRow = agentEvents.scopeEventStep({
    seq: 0,
    kind: 'ProviderRetryResolved',
    callId: null,
    payload: { retries: 1 },
    createdAt: '',
  });
  assert.equal(resolvedRow?.retry?.phase, 'resolved');
  const merged = agentEvents.scopeEventSteps([
    {
      seq: 0,
      kind: 'ProviderRetrying',
      callId: null,
      payload: { attempt: 1, maxAttempts: 8, delayMs: 1000, reason: 'connection refused' },
      createdAt: '',
    },
    {
      seq: 0,
      kind: 'ProviderRetryResolved',
      callId: null,
      payload: { retries: 1 },
      createdAt: '',
    },
  ]);
  assert.equal(merged.length, 1);
  assert.equal(merged[0].retry?.phase, 'resolved');

  const read = (relative) => readFileSync(join(root, relative), 'utf8');
  const notice = read('src/assistant/ProviderRetryNotice.tsx');
  assert.match(notice, /data-provider-retry="waiting"/);
  assert.match(notice, /data-provider-retry="resolved"/);
  assert.match(notice, /Connection interrupted/);
  const stream = read('src/assistant/AssistantStream.tsx');
  assert.match(stream, /if \(step\.retry\) return <ProviderRetryNotice step=\{step\} \/>/);
  const merge = read('src/assistant/turnMerge.ts');
  assert.match(merge, /event\.kind === 'ProviderRetrying'/);
  assert.match(merge, /event\.kind === 'ProviderRetryResolved'/);
});

test('assistant nested scroll blocks chain wheel scrolling to the thread', () => {
  const read = (relative) => readFileSync(join(root, relative), 'utf8');
  const sourceDir = join(root, 'src/assistant');
  const assistantFiles = readdirSync(sourceDir).filter((name) => /\.(ts|tsx)$/.test(name));
  assert.ok(assistantFiles.includes('BlueprintIssuesModal.tsx'));
  for (const file of assistantFiles) {
    const source = read(`src/assistant/${file}`);
    assert.equal(
      /onWheel\b|addEventListener\(\s*['"]wheel['"]|removeEventListener\(\s*['"]wheel['"]/.test(source),
      false,
      `${file} must not swallow wheel events`
    );
    if (file === 'BlueprintIssuesModal.tsx') {
      // Modal overlay containment is the single documented exception: it keeps
      // wheel input inside the dialog instead of scrolling the panel behind it.
      assert.match(source, /min-h-0 flex-1 overflow-y-auto overscroll-contain px-5 pb-2/);
    } else {
      assert.equal(source.includes('overscroll-contain'), false, `${file} must chain nested scroll`);
      assert.equal(source.includes('overscroll-none'), false, `${file} must chain nested scroll`);
      assert.equal(
        /overscrollBehavior|overscroll-behavior/.test(source),
        false,
        `${file} must not override overscroll behavior`
      );
    }
  }

  const codeRun = read('src/assistant/CodeRunCard.tsx');
  assert.equal((codeRun.match(/overflow-auto/g) ?? []).length, 4, 'code.run keeps four manual scrollers');
  assert.match(codeRun, /data-code-run-input/);
  assert.match(codeRun, /data-code-run-result/);
  const shell = read('src/assistant/ShellLiveTail.tsx');
  assert.match(shell, /data-shell-output/);
  assert.match(shell, /data-shell-live-output/);
  const fileCards = read('src/assistant/StreamFileCards.tsx');
  assert.match(fileCards, /data-diff-view[\s\S]{0,120}max-h-\[360px\] overflow-auto/);
  const stream = read('src/assistant/AssistantStream.tsx');
  assert.match(stream, /data-thought-scroll=\{working \? 'working' : undefined\}[\s\S]{0,80}max-h-80 overflow-y-auto pb-1/);
  assert.match(stream, /max-h-40 overflow-auto whitespace-pre-wrap break-words rounded/);
  assert.match(stream, /max-h-32 overflow-y-auto whitespace-pre-wrap break-words/);
  assert.match(stream, /data-terminal-part="digest"/);
  assert.match(stream, /data-terminal-part="tail"/);
  const orchestrator = read('src/assistant/OrchestratorCards.tsx');
  assert.match(orchestrator, /max-h-44 overflow-auto whitespace-pre-wrap/);
  const parts = read('src/assistant/LiveOperatorParts.tsx');
  assert.match(parts, /aria-label="Live tasks" className="mb-1\.5 max-h-40 space-y-0\.5 overflow-y-auto"/);
  const reply = read('src/assistant/LiveOperatorReply.tsx');
  assert.match(reply, /data-live-thread[\s\S]{0,160}overflow-y-auto pr-1/);
  assert.match(reply, /data-live-tasks-dropdown[\s\S]{0,160}overflow-y-auto rounded-lg/);
  const hud = read('src/assistant/LiveOperatorHud.tsx');
  assert.match(hud, /data-live-operator-content[\s\S]{0,120}overflow-y-auto"/);
  const tasks = read('src/assistant/TasksSticker.tsx');
  assert.match(tasks, /max-h-56 space-y-1 overflow-y-auto px-2 py-1\.5/);
  const header = read('src/assistant/AssistantHeader.tsx');
  assert.match(header, /max-h-\[196px\] overflow-y-auto" aria-label="Sessions"/);
  const rail = read('src/assistant/AssistantSideRail.tsx');
  assert.match(rail, /data-rail-scroll[\s\S]{0,140}overflow-y-auto \[scrollbar-width:none\]/);
  assert.match(rail, /data-assistant-rail[\s\S]{0,260}overflow-y-auto border-r/);

  const panel = read('src/assistant/AssistantPanel.tsx');
  assert.match(panel, /data-thread-scroll/);
  assert.match(panel, /className="min-h-\[120px\] flex-1 overflow-y-auto px-3 pb-5 pt-3"/);
  const scrollHandler = panel.match(/const handleListScroll = \(\) => \{[\s\S]*?\n  \};/)?.[0] ?? '';
  assert.ok(scrollHandler.length > 0, 'thread scroll handler is present');
  assert.equal(/preventDefault|stopPropagation/.test(scrollHandler), false, 'thread scroll handler never blocks scrolling');
  assert.equal(panel.includes('onWheel'), false);

  const css = read('src/input.css');
  assert.equal(/overscroll-behavior/.test(css), false, 'no global overscroll barrier');
  for (const file of [
    'src/components/CodeBlock.tsx',
    'src/components/FileMarkdownPreview.tsx',
    'src/components/JsonExplorer.tsx',
  ]) {
    const source = read(file);
    assert.equal(
      /overscroll-contain|overscrollBehavior|overscroll-behavior/.test(source),
      false,
      `${file} must not trap assistant scroll`
    );
  }
});

test('strategy manifest normalizers, drafts, route selection and Plan controls', async () => {
  const rawList = {
    activeStrategyId: 'team-flow',
    strategies: [
      {
        id: 'feature-pipeline',
        name: 'Feature Pipeline',
        description: 'Default workflow',
        instructions: 'pipeline body',
        kind: 'pipeline',
        watcherMode: 'nudge',
        workflow: ['goal'],
        builtin: true,
        source: 'builtin',
        routes: {
          new_feature: { skill: 'feature-pipeline', required_docs: ['GRILL', 'PRD-TRD', 'IMPL'], sync_docs: false },
          bug_or_gap: { skill: 'surgical-change', required_docs: [], sync_docs: true },
        },
        supportingSkills: ['feature-pipeline', 'surgical-change'],
      },
      {
        id: 'team-flow',
        name: 'Team Flow',
        description: 'Custom manifest',
        instructions: 'Follow .agents/strategy.yaml routes',
        kind: 'pipeline',
        builtin: false,
        source: 'project',
        routes: {
          new_feature: { skill: 'team-plan', required_docs: ['GRILL', 'PRD-TRD'], sync_docs: true },
          bug_or_gap: { skill: 'surgical-change', required_docs: [], sync_docs: true },
        },
        supporting_skills: ['team-plan', 'tdd'],
      },
    ],
    manifest: {
      source: 'project',
      present: true,
      path: '.agents/strategy.yaml',
      valid: true,
      manifest: {
        schemaVersion: 1,
        id: 'team-flow',
        name: 'Team Flow',
        description: 'Custom manifest',
        routes: {
          new_feature: { skill: 'team-plan', required_docs: ['GRILL', 'PRD-TRD'], sync_docs: true },
          bug_or_gap: { skill: 'surgical-change', required_docs: [], sync_docs: true },
        },
        supporting_skills: ['team-plan', 'tdd'],
      },
      resolvedSkills: [
        { slug: 'team-plan', skillId: 'skill_team', name: 'Team plan', source: 'project', available: true },
        { slug: 'surgical-change', skillId: 'surgical-change', name: 'Surgical Change', source: 'builtin', available: true },
        { slug: 'tdd', skillId: 'tdd', name: 'tdd', source: 'builtin', available: true },
      ],
      missingSkills: [],
    },
    archivedSkills: [
      {
        id: 'skill_old',
        name: 'Old plan',
        description: 'Archived custom skill',
        instructions: 'Old instructions',
        builtin: false,
        archived: true,
        createdAt: '',
        updatedAt: '',
      },
    ],
  };
  const list = normalizeStrategies(rawList);
  assert.equal(list.activeStrategyId, 'team-flow');
  assert.equal(list.strategies.length, 2);
  assert.equal(list.strategies[1].routes.new_feature.skill, 'team-plan');
  assert.equal(list.strategies[1].supportingSkills[1], 'tdd');
  assert.equal(list.strategies[1].source, 'project');
  assert.equal(list.manifest.valid, true);
  assert.equal(list.manifest.present, true);
  assert.equal(list.archivedSkills[0].archived, true);
  assert.equal(activeStrategyRoutes(list).new_feature.skill, 'team-plan');
  assert.deepEqual(newFeatureRouteSkill(list), { slug: 'team-plan', skillId: 'skill_team' });

  // Invalid manifests keep their error and missing skills instead of disappearing.
  const invalid = normalizeStrategyManifestStatus({
    source: 'project',
    present: true,
    valid: false,
    error: 'routes.new_feature.skill must be a safe lowercase skill slug',
    resolvedSkills: [],
    missingSkills: ['ghost'],
  });
  assert.equal(invalid.valid, false);
  assert.match(invalid.error, /safe lowercase skill slug/);
  assert.deepEqual(invalid.missingSkills, ['ghost']);

  // Empty response falls back to default manifest shape and active strategy id.
  const empty = normalizeStrategies({});
  assert.equal(empty.activeStrategyId, 'feature-pipeline');
  assert.equal(empty.manifest.source, 'default');
  assert.equal(empty.manifest.valid, true);
  assert.deepEqual(empty.archivedSkills, []);
  assert.deepEqual(emptyManifestStatus().resolvedSkills, []);

  // Tolerant route/manifest normalizers accept camel and snake keys.
  assert.equal(normalizeStrategyRoutes({ newFeature: { skill: 'a', requiredDocs: ['GRILL'] } }).new_feature.skill, 'a');
  assert.equal(
    normalizeStrategyManifest({
      schemaVersion: 1,
      id: 'x',
      name: 'X',
      routes: { new_feature: { skill: 'feature-pipeline' }, bug_or_gap: { skill: 'surgical-change' } },
      supporting_skills: ['feature-pipeline'],
    }).supporting_skills[0],
    'feature-pipeline'
  );
  assert.deepEqual([...STRATEGY_REQUIRED_DOCS], ['GRILL', 'PRD-TRD', 'IMPL']);

  // Starter manifest keeps default routes/docs/skills with a project-safe id.
  const defaults = starterStrategyManifest(null);
  assert.equal(STRATEGY_FILE_PATH, '.agents/strategy.yaml');
  assert.equal(STARTER_STRATEGY_ID, 'project-strategy');
  assert.equal(defaults.schemaVersion, 1);
  assert.equal(defaults.id, STARTER_STRATEGY_ID);
  assert.notEqual(defaults.id, 'default-feature-pipeline');
  assert.equal(defaults.name, 'Project Strategy');
  assert.deepEqual(defaults.routes.new_feature, {
    skill: 'feature-pipeline',
    required_docs: ['GRILL', 'PRD-TRD', 'IMPL'],
    sync_docs: false,
  });
  assert.deepEqual(defaults.routes.bug_or_gap, {
    skill: 'surgical-change',
    required_docs: [],
    sync_docs: true,
  });
  assert.deepEqual(defaults.supporting_skills, ['feature-pipeline', 'surgical-change']);
  const seeded = starterStrategyManifest({
    schemaVersion: 1,
    id: 'default-feature-pipeline',
    name: 'Feature Pipeline & Surgical Change',
    description: 'Server default description',
    routes: {
      new_feature: { skill: 'feature-pipeline', required_docs: ['GRILL'], sync_docs: true },
      bug_or_gap: { skill: 'surgical-change', required_docs: ['IMPL'], sync_docs: false },
    },
    supporting_skills: ['tdd'],
  });
  assert.equal(seeded.id, STARTER_STRATEGY_ID);
  assert.equal(seeded.description, 'Server default description');
  assert.deepEqual(seeded.routes.new_feature, {
    skill: 'feature-pipeline',
    required_docs: ['GRILL'],
    sync_docs: true,
  });
  assert.deepEqual(seeded.supporting_skills, ['tdd']);
  const target = newFeatureRouteSkill({
    ...list,
    activeStrategyId: 'feature-pipeline',
    manifest: { ...list.manifest, resolvedSkills: [] },
  });
  assert.deepEqual(target, { slug: 'feature-pipeline', skillId: 'feature-pipeline' });

  const read = (relative) => readFileSync(join(root, relative), 'utf8');
  const panel = read('src/goals/StrategyPanel.tsx');
  assert.match(panel, /data-strategy-manifest/);
  assert.match(panel, /data-strategy-route=\{key\}/);
  assert.match(panel, /Required docs/);
  assert.match(panel, /sync docs/);
  assert.match(panel, /Supporting skills/);
  assert.match(panel, /\(missing\)/);
  assert.match(panel, /data-archived-skills/);
  assert.match(panel, /Delete archived skill/);
  assert.match(panel, /data-strategy-manifest-open/);
  assert.match(panel, /manifest\.present \? 'Edit manifest' : 'Add manifest'/);
  assert.match(panel, /if \(!manifest\.present\)/);
  assert.match(
    panel,
    /saveStrategyManifest\(scope, starterStrategyManifest\(manifest\.manifest\)\)/
  );
  assert.match(panel, /onOpenFile\(STRATEGY_FILE_PATH\)/);
  assert.match(panel, /detachStrategy\(scope\)/);
  assert.match(panel, /selectStrategy\(scope/);
  assert.match(panel, /\.agents\/strategy\.yaml|STRATEGY_FILE_PATH/);
  assert.doesNotMatch(panel, /StrategyManifestForm|showForm|Add or replace strategy manifest/);
  assert.equal(existsSync(join(root, 'src/goals/StrategyManifestForm.tsx')), false);
  const planTab = read('src/goals/PlanTab.tsx');
  assert.match(planTab, /StrategyPanel/);
  assert.match(planTab, /data-plan-routes/);
  assert.match(planTab, /newFeatureRouteSkill\(strategyList\)/);
  assert.match(planTab, /selectActiveSkill\(scope, target\.skillId\)/);
  assert.match(planTab, /await selectActiveSkill\(scope, target\.skillId\);[\s\S]*askAssistant\(\)/);
  assert.match(planTab, /required docs: \$\{routes\.new_feature\.required_docs\.join/);
  assert.match(planTab, /onOpenFile=\{onOpenFile\}/);
  const dialog = read('src/goals/GoalDialog.tsx');
  assert.match(dialog, /activeSkillId=\{activeSkillIdNow\}/);
  assert.match(dialog, /onActiveSkillChanged=/);
  assert.match(dialog, /onOpenFile=\{openFile\}/);
  assert.match(dialog, /function openFile\(path: string\)\s*\{\s*onClose\(\);\s*onOpenFile\(path\);/);
  const app = read('src/App.tsx');
  assert.match(
    app,
    /onOpenSchema=\{openSchemaEditor\}\s*onOpenDraft=\{openDraftEditor\}\s*onOpenFile=\{openFileAt\}\s*onAskAssistant=\{openAssistant\}/
  );
  const api = read('src/goals/strategyApi.ts');
  assert.match(api, /\/api\/strategies\?scopeId=/);
  assert.match(api, /\/strategy\/validate/);
  assert.match(api, /\/skills\/archived/);
  assert.match(api, /method: 'DELETE'/);
});

test('strategy editor shortcut creates starter manifest through PUT /strategy', async () => {
  const original = globalThis.fetch;
  const calls = [];
  globalThis.fetch = async (url, init = {}) => {
    calls.push({ url: String(url), init });
    return {
      ok: true,
      status: 200,
      json: async () => ({
        ok: true,
        replaced: false,
        manifest: {
          source: 'project',
          present: true,
          path: '.agents/strategy.yaml',
          valid: true,
          manifest: starterStrategyManifest(null),
          resolvedSkills: [],
          missingSkills: [],
        },
        state: {
          activeStrategyId: STARTER_STRATEGY_ID,
          activeSkillId: 'builtin-default',
          activeGoalId: null,
        },
        archivedSkills: [],
      }),
      text: async () => '',
    };
  };
  try {
    const starter = starterStrategyManifest(null);
    const result = await saveStrategyManifest({ id: 'scope-1' }, starter);
    assert.equal(calls.length, 1);
    assert.equal(calls[0].url, '/api/scopes/scope-1/strategy');
    assert.equal(calls[0].init.method, 'PUT');
    assert.equal(calls[0].init.headers['Content-Type'], 'application/json');
    assert.deepEqual(JSON.parse(calls[0].init.body), starter);
    assert.equal(result.replaced, false);
    assert.equal(result.manifest.present, true);
    assert.equal(result.manifest.manifest.id, STARTER_STRATEGY_ID);
  } finally {
    globalThis.fetch = original;
  }
});

test('detached window catalog labels, normalization and switcher exclusion stay pure', () => {
  assert.deepEqual(
    DETACHED_WINDOWS.map((entry) => [entry.id, entry.label, entry.title, entry.shortcut]),
    [
      ['assistant', 'fnscope-panel-assistant', 'Assistant', 'Mod+Alt+1'],
      ['inspector', 'fnscope-panel-inspector', 'Inspector', 'Mod+Alt+2'],
      ['api-workbench', 'fnscope-panel-api-workbench', 'API Workspace', 'Mod+Alt+3'],
      ['terminal', 'fnscope-panel-terminal', 'Terminal', 'Mod+Alt+4'],
    ]
  );
  assert.equal(detachedWindowLabel('assistant'), 'fnscope-panel-assistant');
  assert.equal(detachedWindowTitle('api-workbench'), 'API Workspace');
  assert.equal(detachedWindowLabelFromEvent('api-workbench'), 'fnscope-panel-api-workbench');
  assert.equal(detachedWindowLabelFromEvent('fnscope-panel-terminal'), 'fnscope-panel-terminal');
  assert.equal(detachedWindowLabelFromEvent('main'), 'main');
  assert.equal(detachedWindowForLabel('fnscope-panel-inspector')?.id, 'inspector');
  assert.equal(detachedWindowForLabel('fnscope-panel-bogus'), null);

  assert.deepEqual(
    normalizeDetachedWindowLabels([
      'fnscope-panel-terminal',
      'assistant',
      'fnscope-panel-api-workbench',
      'fnscope-panel-terminal',
      'fnscope-panel-unknown',
    ]),
    ['fnscope-panel-assistant', 'fnscope-panel-api-workbench', 'fnscope-panel-terminal']
  );
  assert.equal(normalizeDetachedWindowLabels('nope'), null);
  assert.equal(normalizeDetachedWindowLabels(['fnscope-panel-assistant', 3]), null);

  const open = [
    'fnscope-panel-assistant',
    'fnscope-panel-inspector',
    'fnscope-panel-api-workbench',
    'fnscope-panel-terminal',
  ];
  assert.deepEqual(
    switcherWindows(open, 'assistant').map((entry) => entry.title),
    ['Main', 'Inspector', 'API Workspace', 'Terminal']
  );
  assert.deepEqual(
    switcherWindows(open, 'api-workbench').map((entry) => entry.title),
    ['Main', 'Assistant', 'Inspector', 'Terminal']
  );
  assert.deepEqual(
    switcherWindows(['fnscope-panel-assistant'], 'assistant').map((entry) => entry.id),
    ['main']
  );
  assert.deepEqual(
    switcherWindows(open, null).map((entry) => entry.id),
    ['assistant', 'inspector', 'api-workbench', 'terminal']
  );
  assert.equal(currentDetachedWindowId(), null);

  const withHud = normalizeWorkspaceSnapshot({
    scopeId: 'default',
    selectedId: null,
    draftSelectedIds: [],
    schemaSelectedIds: [],
    view: 'story',
    theme: 'paper',
    openFile: null,
    reveal: null,
    liveOperatorEnabled: true,
    liveOperatorPos: { x: 12.4, y: 30.6 },
    stamp: 1,
  });
  assert.equal(withHud.liveOperatorEnabled, true);
  assert.deepEqual(withHud.liveOperatorPos, { x: 12, y: 31 });
  const sync = normalizeWorkspaceMessage({
    type: 'detached-windows',
    open: ['fnscope-panel-terminal', 'fnscope-panel-api-workbench', 'bogus'],
  });
  assert.deepEqual(sync, {
    type: 'detached-windows',
    open: ['fnscope-panel-api-workbench', 'fnscope-panel-terminal'],
  });
  assert.equal(normalizeWorkspaceMessage({ type: 'detached-windows', open: 'nope' }), null);
  assert.equal(normalizeWorkspaceMessage({ type: 'detached-windows', open: [1] }), null);
});

test('global shortcut catalog covers status actions and detached window focus', () => {
  const byId = Object.fromEntries(SHORTCUT_CATALOG.map((entry) => [entry.id, entry]));
  const expected = {
    'source-control': SOURCE_CONTROL_SHORTCUT,
    'live-operator': LIVE_OPERATOR_SHORTCUT,
    'api-workspace': API_WORKSPACE_SHORTCUT,
    workspace: WORKSPACE_SHORTCUT,
    theme: THEME_SHORTCUT,
    'window-main': DETACHED_WINDOW_SHORTCUTS.main,
    'window-assistant': DETACHED_WINDOW_SHORTCUTS.assistant,
    'window-inspector': DETACHED_WINDOW_SHORTCUTS.inspector,
    'window-api-workspace': DETACHED_WINDOW_SHORTCUTS['api-workbench'],
    'window-terminal': DETACHED_WINDOW_SHORTCUTS.terminal,
  };
  assert.equal(SOURCE_CONTROL_SHORTCUT, 'Mod+Shift+G');
  assert.equal(LIVE_OPERATOR_SHORTCUT, 'Mod+Shift+H');
  assert.equal(API_WORKSPACE_SHORTCUT, 'Mod+Shift+W');
  assert.equal(WORKSPACE_SHORTCUT, 'Mod+Shift+P');
  assert.equal(THEME_SHORTCUT, 'Mod+Shift+T');
  assert.deepEqual(DETACHED_WINDOW_SHORTCUTS, {
    main: 'Mod+Alt+0',
    assistant: 'Mod+Alt+1',
    inspector: 'Mod+Alt+2',
    'api-workbench': 'Mod+Alt+3',
    terminal: 'Mod+Alt+4',
  });
  for (const [id, keys] of Object.entries(expected)) {
    assert.equal(byId[id]?.keys, keys, id);
    assert.ok(byId[id]?.label, id);
  }
  assert.ok(byId['window-assistant'].group === 'Windows');
  assert.equal(
    new Set(SHORTCUT_CATALOG.map((entry) => entry.keys)).size,
    SHORTCUT_CATALOG.length,
    'catalog chords stay unique'
  );
  assert.equal(shortcutLabel(SOURCE_CONTROL_SHORTCUT), 'Ctrl+Shift+G');
  assert.equal(shortcutTitle('Toggle Source Control', SOURCE_CONTROL_SHORTCUT), 'Toggle Source Control (Ctrl+Shift+G)');

  const chord = (overrides) => ({
    key: 'a',
    ctrlKey: false,
    metaKey: false,
    shiftKey: false,
    altKey: false,
    ...overrides,
  });
  assert.equal(matchesShortcut(chord({ key: 'G', ctrlKey: true, shiftKey: true }), SOURCE_CONTROL_SHORTCUT), true);
  assert.equal(matchesShortcut(chord({ key: 'g', metaKey: true, shiftKey: true }), SOURCE_CONTROL_SHORTCUT), true);
  assert.equal(matchesShortcut(chord({ key: 'g', ctrlKey: true }), SOURCE_CONTROL_SHORTCUT), false);
  // macOS Option+digit mangles event.key, so the matcher falls back to event.code.
  assert.equal(
    matchesShortcut(
      chord({ key: '\u00a1', code: 'Digit1', metaKey: true, altKey: true }),
      DETACHED_WINDOW_SHORTCUTS.assistant
    ),
    true
  );
  assert.deepEqual(
    globalShortcutForEvent(chord({ key: 'h', ctrlKey: true, shiftKey: true })),
    { type: 'live-operator' }
  );
  assert.deepEqual(
    globalShortcutForEvent(chord({ key: 'w', ctrlKey: true, shiftKey: true })),
    { type: 'api-workspace' }
  );
  assert.deepEqual(
    globalShortcutForEvent(chord({ key: 'p', ctrlKey: true, shiftKey: true })),
    { type: 'workspace' }
  );
  assert.deepEqual(
    globalShortcutForEvent(chord({ key: 't', ctrlKey: true, shiftKey: true })),
    { type: 'theme' }
  );
  assert.deepEqual(
    globalShortcutForEvent(chord({ key: '4', code: 'Digit4', altKey: true, ctrlKey: true })),
    { type: 'focus-window', windowId: 'terminal' }
  );
  assert.equal(globalShortcutForEvent(chord({ key: 'x', ctrlKey: true })), null);

  assert.equal(shouldIgnoreGlobalShortcut({ defaultPrevented: true }, false), true);
  assert.equal(shouldIgnoreGlobalShortcut({ isComposing: true }, false), true);
  assert.equal(shouldIgnoreGlobalShortcut({}, true), true);
  assert.equal(shouldIgnoreGlobalShortcut({}, false), false);
  assert.equal(isShortcutBlocked(null, true), true);
  assert.equal(isShortcutBlocked(null, false), false);
  assert.equal(hasOpenModalDialog(null), false);
});

test('detached status bar renders other-window tabs with shortcut hints and focuses them', () => {
  const read = (relative) => readFileSync(join(root, relative), 'utf8');
  const bar = read('src/components/DetachedWindowStatusBar.tsx');
  const raw = read('src/state/useDetachedWindows.ts');
  const panelSync = read('src/state/panelSync.ts');
  const app = read('src/App.tsx');
  const shell = read('src/components/AppShell.tsx');
  const apiWindow = read('src/apiworkbench/workspaceWindow.tsx');
  const apiWorkbench = read('src/apiworkbench/ApiWorkbench.tsx');
  const css = read('src/input.css');
  const provenance = read('src/components/ProvenanceStrip.tsx');
  const routeTabs = read('src/components/MainWindowRouteTabs.tsx');
  const workspaceSync = read('src/state/useWorkspaceSync.ts');
  const shortcutHost = read('src/components/GlobalShortcutHost.tsx');

  assert.match(provenance, /<MainWindowRouteTabs \/>/);
  assert.match(routeTabs, /useDetachedWindows\(null\)/);
  assert.match(routeTabs, /data-main-window-route=\{route\.id\}/);
  assert.match(routeTabs, /focusPanelWindow\(route\.label\)/);
  assert.equal(raw.includes('beforeunload'), false);
  assert.equal(workspaceSync.includes("type: 'panel-closed', panel: panelWindow"), false);
  assert.match(shortcutHost, /closest\?\.\('a\[href\]'\)/);
  assert.match(shortcutHost, /href\.startsWith\('#'\)/);
  assert.match(shortcutHost, /addEventListener\('auxclick', blockLinkNavigation, true\)/);
  assert.match(read('src/platform/desktop.ts'), /export async function probePanelWindows/);
  assert.match(app, /probePanelWindows\(\)/);
  assert.match(bar, /data-detached-status-bar/);
  assert.match(bar, /data-detached-window=\{currentWindow \?\? 'overlay'\}/);
  assert.match(bar, /data-detached-window-switcher/);
  assert.match(bar, /data-detached-window-tab=\{descriptor\.id\}/);
  assert.match(bar, /data-shortcut-keys=\{descriptor\.shortcut\}/);
  assert.match(bar, /shortcutTitle\(`Focus \$\{descriptor\.title\}`, descriptor\.shortcut\)/);
  assert.match(bar, /shortcutLabel\(descriptor\.shortcut\)/);
  assert.match(bar, /focusPanelWindow\(descriptor\.label\)/);
  assert.match(bar, /useDetachedWindows\(currentWindow, openLabels\)/);
  assert.match(bar, /data-detached-workspace/);
  assert.match(bar, /data-detached-window-title/);
  assert.equal(bar.includes('data-live-operator-toggle'), false);
  assert.equal(bar.includes('data-workspace-trigger'), false);
  assert.equal(bar.includes('data-api-workbench-trigger'), false);

  assert.match(raw, /broadcastWorkspaceMessage\(\{ type: 'detached-windows', open: normalized \}\)/);
  assert.match(raw, /normalizeWorkspaceMessage\(event\.data\)/);
  assert.match(raw, /listenPanelClosed/);
  assert.match(raw, /refreshDetachedWindows/);
  assert.match(raw, /noteDetachedWindowOpened/);
  assert.match(raw, /noteDetachedWindowClosed/);
  assert.match(panelSync, /type: 'detached-windows'; open: string\[\]/);
  assert.match(panelSync, /normalizeDetachedWindowLabels\(record\.open\)/);

  assert.match(app, /import DetachedWindowStatusBar from '\.\/components\/DetachedWindowStatusBar'/);
  assert.match(app, /useDetachedWindowSync\(\)/);
  assert.match(app, /statusBar=\{PANEL_WINDOW \? <DetachedWindowStatusBar currentWindow=\{PANEL_WINDOW\}/);
  assert.match(app, /noteDetachedWindowOpened\(panelWindowLabel\(panelId\)\)/);
  assert.match(app, /noteDetachedWindowClosed\(panelWindowLabel\(panelId\)\)/);
  assert.match(shell, /statusBar\?: React\.ReactNode/);
  assert.match(shell, /\{statusBar\}/);
  assert.match(apiWindow, /useDetachedWindowSync\(\)/);
  assert.match(apiWindow, /noteDetachedWindowOpened\(API_WORKSPACE_LABEL\)/);
  assert.match(apiWorkbench, /<DetachedWindowStatusBar/);
  assert.match(apiWorkbench, /currentWindow=\{API_WORKSPACE \? 'api-workbench' : null\}/);
  assert.match(css, /\.ws-detached-status\s*\{/);
  assert.match(css, /\.ws-detached-window-tab\s*\{/);
  assert.match(css, /html\[data-panel-window\] \.ws-body\s*\{[\s\S]*?flex: 1 1 auto;/);
  assert.match(css, /html\[data-panel-window='terminal'\] \.ws-terminal\s*\{[\s\S]*?position: static;/);
});

test('detached status bar static render excludes the current window and degrades gracefully', async () => {
  const entry = `
    import React from 'react';
    import { renderToStaticMarkup } from 'react-dom/server';
    import DetachedWindowStatusBar from './src/components/DetachedWindowStatusBar';
    export function render(props) {
      return renderToStaticMarkup(React.createElement(DetachedWindowStatusBar, props));
    }
  `;
  const outfile = join(outDir, 'detached-status-render.mjs');
  await build({
    stdin: { contents: entry, resolveDir: root, loader: 'tsx' },
    bundle: true,
    format: 'esm',
    platform: 'node',
    outfile,
    logLevel: 'silent',
    banner: {
      js: "import { createRequire as __createRequire } from 'node:module'; const require = __createRequire(import.meta.url);",
    },
  });
  const { render } = await import(pathToFileURL(outfile).href);
  const all = [
    'fnscope-panel-assistant',
    'fnscope-panel-inspector',
    'fnscope-panel-api-workbench',
    'fnscope-panel-terminal',
  ];
  const assistant = render({
    currentWindow: 'assistant',
    workspaceLabel: 'Demo App',
    openLabels: all,
  });
  assert.match(assistant, /data-detached-status-bar/);
  assert.match(assistant, /data-detached-window="assistant"/);
  assert.match(assistant, /data-detached-workspace[^>]*>Demo App</);
  assert.match(assistant, /data-detached-window-title[^>]*>Assistant</);
  assert.match(assistant, /data-detached-window-tab="main"/);
  assert.match(assistant, /data-detached-window-tab="inspector"/);
  assert.match(assistant, /data-detached-window-tab="api-workbench"/);
  assert.match(assistant, /data-detached-window-tab="terminal"/);
  assert.equal(assistant.includes('data-detached-window-tab="assistant"'), false);
  assert.match(assistant, /title="Focus Main \(Ctrl\+Alt\+0\)"/);
  assert.match(assistant, /title="Focus Inspector \(Ctrl\+Alt\+2\)"/);
  assert.match(assistant, /title="Focus API Workspace \(Ctrl\+Alt\+3\)"/);
  assert.match(assistant, /title="Focus Terminal \(Ctrl\+Alt\+4\)"/);
  assert.match(assistant, /<kbd>Ctrl\+Alt\+2<\/kbd>/);

  const api = render({
    currentWindow: 'api-workbench',
    workspaceLabel: 'Demo App',
    openLabels: all,
  });
  assert.match(api, /data-detached-window="api-workbench"/);
  assert.match(api, /data-detached-window-tab="assistant"/);
  assert.match(api, /data-detached-window-tab="inspector"/);
  assert.match(api, /data-detached-window-tab="terminal"/);
  assert.equal(api.includes('data-detached-window-tab="api-workbench"'), false);

  const alone = render({
    currentWindow: 'assistant',
    workspaceLabel: 'Demo App',
    openLabels: ['fnscope-panel-assistant'],
  });
  assert.match(alone, /data-detached-window-switcher/);
  assert.match(alone, /data-detached-window-tab="main"/);
  assert.equal(alone.includes('data-detached-window-tab="assistant"'), false);

  const browserOverlay = render({
    currentWindow: null,
    workspaceLabel: 'Demo App',
    openLabels: all,
  });
  assert.match(browserOverlay, /data-detached-window="overlay"/);
  assert.equal(browserOverlay.includes('data-detached-window-switcher'), false);
  assert.equal(browserOverlay.includes('data-detached-window-tab='), false);
});

test('global shortcut host, visible hints and detached window menu stripping are wired', () => {
  const read = (relative) => readFileSync(join(root, relative), 'utf8');
  const repoFile = (relative) => readFileSync(join(root, '..', relative), 'utf8');
  const app = read('src/App.tsx');
  const host = read('src/components/GlobalShortcutHost.tsx');
  const theme = read('src/components/ThemeProvider.tsx');
  const sourceHost = read('src/source-control/useSourceControlHost.ts');
  const eventHook = read('src/state/useShortcutEvents.ts');
  const events = read('src/state/shortcutEvents.ts');
  const menu = read('src/components/AppMenuBar.tsx');
  const nativeCommands = read('src/platform/nativeCommands.ts');
  const trigger = read('src/source-control/SourceControlTrigger.tsx');
  const strip = read('src/components/ProvenanceStrip.tsx');
  const apiWindow = read('src/apiworkbench/workspaceWindow.tsx');
  const workbenchHeader = read('src/apiworkbench/WorkbenchHeader.tsx');
  const themeSwitch = read('src/components/ThemeSwitch.tsx');
  const help = read('src/components/ShortcutHelpDialog.tsx');
  const guards = read('src/state/webviewGuards.ts');
  const mainRust = repoFile('apps/desktop/src-tauri/src/main.rs');
  const menuRust = repoFile('apps/desktop/src-tauri/src/native_menu.rs');

  assert.match(host, /shouldIgnoreGlobalShortcut\(event\)/);
  assert.match(host, /globalShortcutForEvent\(event\)/);
  assert.match(host, /event\.stopImmediatePropagation\(\)/);
  assert.match(host, /focusPanelWindow\(descriptor\.label\)/);
  assert.match(host, /SOURCE_CONTROL_TOGGLE_EVENT/);
  assert.match(host, /LIVE_OPERATOR_TOGGLE_EVENT/);
  assert.match(host, /API_WORKSPACE_TOGGLE_EVENT/);
  assert.match(host, /WORKSPACE_OPEN_EVENT/);
  assert.match(host, /THEME_TOGGLE_EVENT/);
  assert.match(host, /addEventListener\('keydown', onKeyDown, true\)/);
  assert.match(theme, /<GlobalShortcutHost \/>/);
  assert.match(theme, /addEventListener\(THEME_TOGGLE_EVENT, onToggle\)/);
  assert.match(sourceHost, /addEventListener\(SOURCE_CONTROL_TOGGLE_EVENT, onToggle\)/);
  assert.match(app, /useShortcutEvents\(/);
  assert.match(eventHook, /LIVE_OPERATOR_TOGGLE_EVENT/);
  assert.match(eventHook, /API_WORKSPACE_TOGGLE_EVENT/);
  assert.match(eventHook, /openApiWorkspaceWindow/);
  assert.match(workbenchHeader, /if \(!API_WORKSPACE\) return undefined/);
  assert.match(workbenchHeader, /addEventListener\(LIVE_OPERATOR_TOGGLE_EVENT, onToggle\)/);
  assert.match(events, /fnscope:toggle-source-control/);
  assert.match(events, /fnscope:toggle-live-operator/);
  assert.match(events, /fnscope:toggle-api-workspace/);
  assert.match(events, /fnscope:toggle-theme/);

  assert.match(trigger, /SOURCE_CONTROL_SHORTCUT/);
  assert.match(trigger, /shortcutLabel\(SOURCE_CONTROL_SHORTCUT\)/);
  assert.match(trigger, /shortcutTitle\(/);
  assert.match(strip, /LIVE_OPERATOR_SHORTCUT/);
  assert.match(strip, /WORKSPACE_SHORTCUT/);
  assert.match(strip, /shortcutTitle\(/);
  assert.match(apiWindow, /API_WORKSPACE_SHORTCUT/);
  assert.match(apiWindow, /shortcutLabel\(API_WORKSPACE_SHORTCUT\)/);
  assert.match(apiWindow, /shortcutTitle\(/);
  assert.match(apiWindow, /addEventListener\(API_WORKSPACE_TOGGLE_EVENT, onToggle\)/);
  assert.match(workbenchHeader, /LIVE_OPERATOR_SHORTCUT/);
  assert.match(workbenchHeader, /THEME_SHORTCUT/);
  assert.match(workbenchHeader, /shortcutTitle\(/);
  assert.match(themeSwitch, /THEME_SHORTCUT/);
  assert.match(themeSwitch, /shortcutTitle\(/);

  assert.match(menu, /if \(PANEL_WINDOW \|\| API_WORKSPACE\) return null/);
  for (const id of [
    'toggle-source-control',
    'toggle-live-operator',
    'open-api-workspace',
    'open-workspace',
    'toggle-theme',
  ]) {
    assert.ok(menu.includes(`id: '${id}'`), `menu item ${id}`);
    assert.ok(nativeCommands.includes(`'${id}'`), `native command ${id}`);
  }
  assert.match(menu, /SOURCE_CONTROL_SHORTCUT/);
  assert.match(menu, /LIVE_OPERATOR_SHORTCUT/);
  assert.match(menu, /API_WORKSPACE_SHORTCUT/);
  assert.match(menu, /WORKSPACE_SHORTCUT/);
  assert.match(menu, /THEME_SHORTCUT/);
  assert.match(menu, /globalShortcutForEvent\(event\)/);
  assert.match(guards, /globalShortcutForEvent\(event\)/);
  assert.match(help, /'Windows'/);

  // Detached/native menu stripping: main-only attachment on Windows/Linux,
  // global macOS menu documented, all panel labels emit close notifications.
  assert.match(mainRust, /panel_closed_id\(window\.label\(\)\)/);
  assert.match(mainRust, /fn panel_closed_id\(label: &str\)/);
  assert.match(mainRust, /panel_closed_id\("fnscope-panel-api-workbench"\)/);
  assert.doesNotMatch(mainRust, /matches!\(panel_id, "assistant" \| "terminal" \| "inspector"\)/);
  assert.match(mainRust, /#\[cfg\(target_os = "macos"\)\]\s*app\.set_menu\(menu\)\?;/);
  assert.match(mainRust, /#\[cfg\(not\(target_os = "macos"\)\)\][\s\S]*?window\.set_menu\(menu\)\?/);
  assert.match(mainRust, /let _ = window\.remove_menu\(\);/);
  assert.match(menuRust, /macOS has one global NSApp menu shared by all windows/);
  assert.match(menuRust, /"toggle-source-control"/);
  assert.match(menuRust, /"toggle-live-operator"/);
  assert.match(menuRust, /"open-api-workspace"/);
  assert.match(menuRust, /"open-workspace"/);
  assert.match(menuRust, /"toggle-theme"/);
  assert.match(menuRust, /CmdOrCtrl\+Shift\+G/);
  assert.match(menuRust, /CmdOrCtrl\+Shift\+H/);
  assert.match(menuRust, /CmdOrCtrl\+Shift\+W/);
  assert.match(menuRust, /CmdOrCtrl\+Shift\+P/);
  assert.match(menuRust, /CmdOrCtrl\+Shift\+T/);
});
