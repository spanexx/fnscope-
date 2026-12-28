import React, { useEffect, useMemo, useState } from 'react';
import { ChevronRight, Plus, X } from 'lucide-react';
import {
  blankArrayItem,
  deleteAt,
  getAt,
  parseScalarText,
  pathText,
  renameKeyAt,
  setAt,
  treeRowsFor,
  type TreePath,
  type TreeRow,
} from '../json/jsonTree';

export interface JsonExplorerProps {
  /** Parsed JSON value; the explorer never takes a serialized string. */
  value: unknown;
  /** Omit for a read-only explorer. */
  onChange?: (next: unknown) => void;
  /** Root name used in the breadcrumb and the root row. */
  rootLabel?: string;
  readOnly?: boolean;
  maxHeight?: number;
  className?: string;
}

interface NumberCellProps {
  value: number;
  label: string;
  onFocus: () => void;
  onCommit: (next: number) => void;
}

/** Keeps typed text until blur so "-" and "" do not become NaN/0 mid-edit. */
function NumberCell({ value, label, onFocus, onCommit }: NumberCellProps) {
  const [text, setText] = useState(String(value));
  useEffect(() => setText(String(value)), [value]);
  return (
    <input
      className="min-w-0 flex-1 rounded border border-transparent bg-transparent px-2 py-1 font-mono text-[11.5px] text-ink hover:border-line focus:border-line focus:bg-surface focus:outline-none focus:ring-1 focus:ring-accent/30"
      value={text}
      aria-label={`Value ${label}`}
      inputMode="decimal"
      onFocus={onFocus}
      onChange={(event) => setText(event.target.value)}
      onKeyDown={(event) => {
        if (event.key === 'Enter') event.currentTarget.blur();
      }}
      onBlur={() => {
        const parsed = Number(text);
        if (text.trim() !== '' && Number.isFinite(parsed)) onCommit(parsed);
        else setText(String(value));
      }}
    />
  );
}

interface ScalarCellProps {
  value: unknown;
  label: string;
  onFocus: () => void;
  onCommit: (next: unknown) => void;
}

/**
 * A null leaf starts empty and accepts the nearest JSON scalar on blur. This
 * lets a template null become 5, true, a string or a pasted object without a
 * separate type picker.
 */
function ScalarCell({ value, label, onFocus, onCommit }: ScalarCellProps) {
  const [text, setText] = useState(value === null ? '' : String(value));
  useEffect(() => setText(value === null ? '' : String(value)), [value]);
  return (
    <input
      className="min-w-0 flex-1 rounded border border-transparent bg-transparent px-2 py-1 font-mono text-[11.5px] text-ink placeholder:text-faint hover:border-line focus:border-line focus:bg-surface focus:outline-none focus:ring-1 focus:ring-accent/30"
      value={text}
      placeholder="null"
      aria-label={`Value ${label}`}
      onFocus={onFocus}
      onChange={(event) => setText(event.target.value)}
      onKeyDown={(event) => {
        if (event.key === 'Enter') event.currentTarget.blur();
      }}
      onBlur={() => {
        const next = parseScalarText(text);
        if (next === null && text.trim() === '') setText('');
        onCommit(next);
      }}
    />
  );
}

interface KeyCellProps {
  label: string;
  onFocus: () => void;
  onCommit: (next: string) => void;
}

/** Commits a key on blur/Enter so every keystroke does not rebuild the path. */
function KeyCell({ label, onFocus, onCommit }: KeyCellProps) {
  const [text, setText] = useState(label);
  useEffect(() => setText(label), [label]);
  const commit = () => {
    const next = text.trim();
    if (next && next !== label) onCommit(next);
    else setText(label);
  };
  return (
    <input
      className="w-[140px] shrink-0 rounded border border-transparent bg-transparent px-2 py-1 font-mono text-[11.5px] text-muted hover:border-line focus:border-line focus:bg-surface focus:text-ink focus:outline-none focus:ring-1 focus:ring-accent/30"
      value={text}
      aria-label={`Key ${label}`}
      onFocus={onFocus}
      onChange={(event) => setText(event.target.value)}
      onKeyDown={(event) => {
        if (event.key === 'Enter') event.currentTarget.blur();
        if (event.key === 'Escape') {
          setText(label);
          event.currentTarget.blur();
        }
      }}
      onBlur={commit}
    />
  );
}

function readOnlyText(row: TreeRow): string {
  if (row.type === 'string') return String(row.value);
  if (row.type === 'null') return 'null';
  return String(row.value);
}

/**
 * File-explorer-style JSON preview and editor. Branch rows expand, leaf rows
 * show a typed value cell, and add/remove stay inline with a confirmation.
 */
export default function JsonExplorer({
  value,
  onChange,
  rootLabel = 'root',
  readOnly = false,
  maxHeight = 240,
  className = '',
}: JsonExplorerProps) {
  const editable = Boolean(onChange) && !readOnly;
  const rows = useMemo(() => treeRowsFor(value, rootLabel), [value, rootLabel]);
  const rootKey = pathText(rootLabel, []);
  const [expanded, setExpanded] = useState<Set<string>>(() => new Set([rootKey]));
  const [active, setActive] = useState(rootKey);
  const [addingAt, setAddingAt] = useState<TreePath | null>(null);
  const [newKey, setNewKey] = useState('');
  const [confirming, setConfirming] = useState<TreePath | null>(null);

  useEffect(() => {
    setExpanded((current) => (current.has(rootKey) ? current : new Set(current).add(rootKey)));
    setActive(rootKey);
  }, [rootKey]);

  const toggle = (path: TreePath) => {
    const key = pathText(rootLabel, path);
    setActive(key);
    setExpanded((current) => {
      const next = new Set(current);
      if (next.has(key)) next.delete(key);
      else next.add(key);
      return next;
    });
  };

  const visible = rows.filter(
    (row) => row.path.length === 0 || expanded.has(pathText(rootLabel, row.parent))
  );

  const addChild = (row: TreeRow) => {
    const parent = getAt(value, row.path);
    if (Array.isArray(parent)) {
      onChange?.(setAt(value, row.path, [...parent, blankArrayItem(parent)]));
      setExpanded((current) => new Set(current).add(pathText(rootLabel, row.path)));
      return;
    }
    setAddingAt(row.path);
    setNewKey('');
    setConfirming(null);
  };

  const commitNewKey = () => {
    if (!addingAt || !onChange) return;
    const key = newKey.trim();
    const parent = getAt(value, addingAt);
    if (
      key &&
      parent !== null &&
      typeof parent === 'object' &&
      !Array.isArray(parent) &&
      !(key in (parent as Record<string, unknown>))
    ) {
      onChange(setAt(value, addingAt, { ...(parent as Record<string, unknown>), [key]: '' }));
      setExpanded((current) => new Set(current).add(pathText(rootLabel, addingAt)));
      setActive(pathText(rootLabel, [...addingAt, key]));
    }
    setAddingAt(null);
    setNewKey('');
  };

  const confirmRemove = (row: TreeRow) => {
    onChange?.(deleteAt(value, row.path));
    setConfirming(null);
  };

  return (
    <div className={`text-[12px] ${className}`}>
      <div
        className="mb-1 truncate border-b border-line px-1.5 pb-1.5 pt-0.5 font-mono text-[10.5px] text-faint"
        aria-live="polite"
        title={active}
      >
        {active}
      </div>

      <div className="overflow-auto" style={{ maxHeight }}>
        {visible.map((row) => {
          const pathKey = pathText(rootLabel, row.path);
          const open = expanded.has(pathKey);
          const branch = row.kind === 'branch';
          const parent = getAt(value, row.parent);
          const arrayItem = Array.isArray(parent);
          const actionClass =
            'grid h-6 w-6 shrink-0 place-items-center rounded text-faint opacity-0 transition-opacity hover:bg-surface hover:text-ink focus-visible:opacity-100 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 group-hover:opacity-100 group-focus-within:opacity-100';

          return (
            <React.Fragment key={pathKey}>
              <div
                className="group flex min-h-[32px] items-center gap-1 rounded-md pr-1.5 hover:bg-raised/70 focus-within:bg-raised/70"
                style={{ paddingLeft: 4 + row.depth * 14 }}
                onFocus={() => setActive(pathKey)}
              >
                {branch ? (
                  <>
                    <button
                      type="button"
                      className="grid h-6 w-5 shrink-0 place-items-center rounded text-faint transition-colors hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
                      aria-label={open ? 'Collapse' : 'Expand'}
                      aria-expanded={open}
                      onClick={() => toggle(row.path)}
                    >
                      <ChevronRight
                        className={`h-3.5 w-3.5 transition-transform ${open ? 'rotate-90' : ''}`}
                        aria-hidden="true"
                      />
                    </button>
                    <span
                      className={`min-w-0 flex-1 truncate text-[12.5px] text-ink ${
                        row.path.length === 0 ? 'font-medium' : ''
                      }`}
                    >
                      {row.label}
                    </span>
                    <span className="shrink-0 rounded-full bg-raised px-1.5 py-0.5 font-mono text-[10px] text-faint">
                      {row.count}
                    </span>
                    {editable ? (
                      <>
                        <button
                          type="button"
                          className={actionClass}
                          title="Add entry"
                          aria-label={`Add entry to ${row.label}`}
                          onClick={() => addChild(row)}
                        >
                          <Plus className="h-3.5 w-3.5" aria-hidden="true" />
                        </button>
                        {row.path.length ? (
                          <button
                            type="button"
                            className={`${actionClass} hover:text-err`}
                            title="Remove"
                            aria-label={`Remove ${row.label}`}
                            onClick={() => {
                              setConfirming(row.path);
                              setAddingAt(null);
                            }}
                          >
                            <X className="h-3.5 w-3.5" aria-hidden="true" />
                          </button>
                        ) : null}
                      </>
                    ) : null}
                  </>
                ) : (
                  <>
                    {arrayItem ? (
                      <span className="w-[140px] shrink-0 truncate px-2 py-1 font-mono text-[11.5px] text-faint">
                        {row.label}
                      </span>
                    ) : editable && row.path.length ? (
                      <KeyCell
                        label={row.label}
                        onFocus={() => setActive(pathKey)}
                        onCommit={(next) => {
                          const parentObject = getAt(value, row.parent);
                          if (
                            parentObject !== null &&
                            typeof parentObject === 'object' &&
                            !Array.isArray(parentObject) &&
                            next in (parentObject as Record<string, unknown>)
                          ) {
                            return;
                          }
                          onChange?.(renameKeyAt(value, row.path, next));
                          setActive(pathText(rootLabel, [...row.path.slice(0, -1), next]));
                        }}
                      />
                    ) : (
                      <span className="w-[140px] shrink-0 truncate px-2 py-1 font-mono text-[11.5px] text-faint">
                        {row.label}
                      </span>
                    )}

                    {editable ? (
                      row.type === 'boolean' ? (
                        <input
                          type="checkbox"
                          className="ml-1 h-4 w-4 accent-accent"
                          checked={Boolean(row.value)}
                          aria-label={`Value ${row.label}`}
                          onFocus={() => setActive(pathKey)}
                          onChange={(event) =>
                            onChange?.(setAt(value, row.path, event.target.checked))
                          }
                        />
                      ) : row.type === 'number' && typeof row.value === 'number' ? (
                        <NumberCell
                          value={row.value}
                          label={row.label}
                          onFocus={() => setActive(pathKey)}
                          onCommit={(next) => onChange?.(setAt(value, row.path, next))}
                        />
                      ) : row.type === 'null' ? (
                        <ScalarCell
                          value={row.value}
                          label={row.label}
                          onFocus={() => setActive(pathKey)}
                          onCommit={(next) => onChange?.(setAt(value, row.path, next))}
                        />
                      ) : (
                        <input
                          className="min-w-0 flex-1 rounded border border-transparent bg-transparent px-2 py-1 font-mono text-[11.5px] text-ink hover:border-line focus:border-line focus:bg-surface focus:outline-none focus:ring-1 focus:ring-accent/30"
                          value={String(row.value)}
                          title={String(row.value)}
                          aria-label={`Value ${row.label}`}
                          onFocus={() => setActive(pathKey)}
                          onChange={(event) =>
                            onChange?.(setAt(value, row.path, event.target.value))
                          }
                        />
                      )
                    ) : (
                      <span
                        className="min-w-0 flex-1 truncate px-2 py-1 font-mono text-[11.5px] text-muted"
                        title={readOnlyText(row)}
                      >
                        {readOnlyText(row)}
                      </span>
                    )}
                  </>
                )}
              </div>

              {addingAt && pathText(rootLabel, addingAt) === pathKey ? (
                <div className="ml-5 flex items-center gap-1.5 border-l-2 border-accent py-1 pl-2">
                  <input
                    autoFocus
                    className="min-w-0 flex-1 rounded border border-line bg-surface px-2 py-1 font-mono text-[11.5px] text-ink placeholder:text-faint focus:outline-none focus:ring-1 focus:ring-accent/30"
                    value={newKey}
                    placeholder="New key name"
                    aria-label="New key name"
                    onChange={(event) => setNewKey(event.target.value)}
                    onKeyDown={(event) => {
                      if (event.key === 'Enter') commitNewKey();
                      if (event.key === 'Escape') {
                        setAddingAt(null);
                        setNewKey('');
                      }
                    }}
                  />
                  <button
                    type="button"
                    className="rounded border border-line px-2 py-1 text-[11.5px] text-ink hover:bg-raised"
                    onClick={commitNewKey}
                  >
                    Add
                  </button>
                  <button
                    type="button"
                    className="rounded border border-line px-2 py-1 text-[11.5px] text-muted hover:bg-raised"
                    onClick={() => {
                      setAddingAt(null);
                      setNewKey('');
                    }}
                  >
                    Cancel
                  </button>
                </div>
              ) : null}

              {confirming && pathText(rootLabel, confirming) === pathKey ? (
                <div className="ml-5 flex items-center gap-1.5 border-l-2 border-err py-1 pl-2">
                  <span className="text-[11.5px] text-muted">Remove {row.label}?</span>
                  <button
                    type="button"
                    className="rounded border border-err px-2 py-1 text-[11.5px] text-err hover:bg-err/10"
                    onClick={() => confirmRemove(row)}
                  >
                    Remove
                  </button>
                  <button
                    type="button"
                    className="rounded border border-line px-2 py-1 text-[11.5px] text-muted hover:bg-raised"
                    onClick={() => setConfirming(null)}
                  >
                    Cancel
                  </button>
                </div>
              ) : null}
            </React.Fragment>
          );
        })}
      </div>
    </div>
  );
}
