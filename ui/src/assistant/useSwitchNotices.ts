/** Owns transient switch dividers and their auto-dismiss timers. */
import { useCallback, useEffect, useRef, useState } from 'react';
import {
  buildSwitchNotices,
  mergeSwitchNotices,
  removeSwitchNotices,
  SWITCH_NOTICE_TTL_MS,
  type SwitchNoticeEntry,
  type SwitchNoticeInput,
} from './switchNotices';

export interface SwitchNoticesApi {
  notices: SwitchNoticeEntry[];
  announce(inputs: SwitchNoticeInput[]): number[];
  remove(ids: number[]): void;
}

/** Adds inline switch notices and clears each after its short hold. */
export function useSwitchNotices(): SwitchNoticesApi {
  const [notices, setNotices] = useState<SwitchNoticeEntry[]>([]);
  const idRef = useRef(0);
  const timers = useRef<Map<number, number>>(new Map());

  const remove = useCallback((ids: number[]) => {
    if (!ids.length) return;
    for (const id of ids) {
      const timer = timers.current.get(id);
      if (timer !== undefined) {
        window.clearTimeout(timer);
        timers.current.delete(id);
      }
    }
    const drop = new Set(ids);
    setNotices((previous) => removeSwitchNotices(previous, drop));
  }, []);

  const announce = useCallback((inputs: SwitchNoticeInput[]): number[] => {
    if (!inputs.length) return [];
    const added = buildSwitchNotices(inputs, () => ++idRef.current);
    if (!added.length) return [];
    setNotices((previous) => mergeSwitchNotices(previous, added));
    for (const entry of added) {
      const timer = window.setTimeout(() => {
        timers.current.delete(entry.id);
        setNotices((previous) => removeSwitchNotices(previous, new Set([entry.id])));
      }, SWITCH_NOTICE_TTL_MS);
      timers.current.set(entry.id, timer);
    }
    return added.map((entry) => entry.id);
  }, []);

  useEffect(
    () => () => {
      for (const timer of timers.current.values()) window.clearTimeout(timer);
      timers.current.clear();
    },
    []
  );

  return { notices, announce, remove };
}
