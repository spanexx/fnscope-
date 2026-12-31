/** Restores and persists composer state per scope without overwriting live edits. */

import { useEffect, useRef } from 'react';
import type { ContextRef } from '../types/index';
import type { AgentAccess } from './access';
import { loadAgentMode } from './agentMode';
import type { AssistantMention } from './askContext';
import { readComposerDraft, writeComposerDraft, type StoredComposerDraft } from './composerDraft';
import type { QuotedFileRange } from './quotedRanges';

interface ComposerDraftSetters {
  setQuestion(value: string): void;
  setMode(value: 'plan' | 'build'): void;
  setAccess(value: AgentAccess): void;
  setAttachViewport(value: boolean): void;
  setMentions(value: AssistantMention[]): void;
  setInclude(value: string[]): void;
  setContextRefs(value: ContextRef[]): void;
  setQuotedRanges(value: QuotedFileRange[]): void;
  setReplyTo(value: { seq: number; content: string } | null): void;
}

interface ComposerDraftInput {
  scopeId: string | undefined;
  projectKey: string;
  value: StoredComposerDraft;
  setters: ComposerDraftSetters;
}

function loadAccess(projectKey: string): AgentAccess {
  try {
    return window.localStorage.getItem(`fnscope-agent-access:${projectKey}`) === 'limited'
      ? 'limited'
      : 'full';
  } catch {
    return 'full';
  }
}

export function useComposerDraft({
  scopeId,
  projectKey,
  value,
  setters,
}: ComposerDraftInput): void {
  const readyScope = useRef<string | null>(null);
  const settersRef = useRef(setters);
  settersRef.current = setters;
  const committed = useRef<{ scopeId: string; value: StoredComposerDraft } | null>(null);

  // Restore only when the scope identity changes; same-scope renders keep live edits.
  useEffect(() => {
    readyScope.current = null;
    if (!scopeId) return;
    const draft = readComposerDraft(scopeId);
    const current = settersRef.current;
    current.setQuestion(draft?.question ?? '');
    current.setMode(draft?.mode ?? (projectKey ? loadAgentMode(projectKey) : 'build'));
    current.setAccess(draft?.access ?? (projectKey ? loadAccess(projectKey) : 'full'));
    current.setAttachViewport(draft?.attachViewport ?? false);
    current.setMentions(draft?.mentions ?? []);
    current.setInclude(draft?.include ?? []);
    current.setContextRefs(draft?.contextRefs ?? []);
    current.setQuotedRanges(draft?.quotedRanges ?? []);
    current.setReplyTo(draft?.replyTo ?? null);
    readyScope.current = scopeId;
  }, [scopeId, projectKey]);

  // Debounced persistence for the hydrated scope only.
  useEffect(() => {
    if (!scopeId || readyScope.current !== scopeId) {
      committed.current = null;
      return undefined;
    }
    const snapshot = value;
    committed.current = { scopeId, value: snapshot };
    const timer = window.setTimeout(() => writeComposerDraft(scopeId, snapshot), 200);
    return () => window.clearTimeout(timer);
  }, [scopeId, value]);

  // Flush the previous scope's latest snapshot when switching scopes or unmounting.
  useEffect(
    () => () => {
      const pending = committed.current;
      if (pending) writeComposerDraft(pending.scopeId, pending.value);
      committed.current = null;
    },
    [scopeId]
  );
}
