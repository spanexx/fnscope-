import React, { useState } from 'react';
import { ChevronDown } from 'lucide-react';
import { INPUT } from './formStyles';

export interface SelectFieldProps {
  ariaLabel: string;
  value: string;
  options: readonly string[];
  onChange: (value: string) => void;
  className?: string;
}

/** Marker option that flips a freeform TypeField into text-entry mode. */
const CUSTOM_VALUE = '__custom__';

/**
 * Real `<select>` for a fixed option set.
 *
 * A datalist filters its suggestions to the current text, so a focused KIND
 * control showed only the value already typed (D-28). A select always lists
 * every option; an off-list value is prepended so external records survive.
 */
export function SelectField({
  ariaLabel,
  value,
  options,
  onChange,
  className = '',
}: SelectFieldProps) {
  const list = options.includes(value) ? options : [value, ...options];
  return (
    <div className={`relative ${className}`}>
      <select
        aria-label={ariaLabel}
        className={`${INPUT} cursor-pointer appearance-none pr-7`}
        value={value}
        onChange={(event) => onChange(event.target.value)}
      >
        {list.map((option) => (
          <option key={option} value={option}>
            {option || '—'}
          </option>
        ))}
      </select>
      <ChevronDown
        className="pointer-events-none absolute right-2 top-1/2 h-3 w-3 -translate-y-1/2 text-faint"
        aria-hidden="true"
      />
    </div>
  );
}

export interface TypeFieldProps {
  ariaLabel: string;
  value: string;
  options: readonly string[];
  onChange: (value: string) => void;
  className?: string;
}

/**
 * Field/input type control: presets in a real selector, plus a custom mode.
 *
 * Types are freeform in the data model, so picking "Custom…" swaps the select
 * for a text input (same aria-label) and the chevron button returns to the
 * preset list. A record whose type is not a preset starts in custom mode.
 */
export function TypeField({
  ariaLabel,
  value,
  options,
  onChange,
  className = '',
}: TypeFieldProps) {
  const isPreset = options.includes(value);
  const [custom, setCustom] = useState(() => !isPreset);
  const list = isPreset || !value ? options : [value, ...options];

  if (custom) {
    return (
      <div className={`relative ${className}`}>
        <input
          aria-label={ariaLabel}
          className={`${INPUT} pr-7`}
          value={value}
          onChange={(event) => onChange(event.target.value)}
          placeholder="type"
          spellCheck={false}
          autoComplete="off"
        />
        <button
          type="button"
          aria-label="Choose preset type"
          title="Choose preset type"
          className="absolute right-1 top-1/2 grid h-6 w-6 -translate-y-1/2 place-items-center rounded text-faint hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/40"
          onClick={() => setCustom(false)}
        >
          <ChevronDown className="h-3 w-3" aria-hidden="true" />
        </button>
      </div>
    );
  }

  return (
    <div className={`relative ${className}`}>
      <select
        aria-label={ariaLabel}
        className={`${INPUT} cursor-pointer appearance-none pr-7`}
        value={value}
        onChange={(event) => {
          if (event.target.value === CUSTOM_VALUE) {
            setCustom(true);
            return;
          }
          onChange(event.target.value);
        }}
      >
        {value ? null : (
          <option value="" disabled>
            Choose type…
          </option>
        )}
        {list.map((option) => (
          <option key={option} value={option}>
            {option}
          </option>
        ))}
        <option value={CUSTOM_VALUE}>Custom…</option>
      </select>
      <ChevronDown
        className="pointer-events-none absolute right-2 top-1/2 h-3 w-3 -translate-y-1/2 text-faint"
        aria-hidden="true"
      />
    </div>
  );
}

export default SelectField;
