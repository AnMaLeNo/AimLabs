import { type KeyboardEvent, type ReactNode, useRef } from "react";

import { cx } from "./classes";

export interface Option<T extends string> {
  value: T;
  label: ReactNode;
}

interface SegmentedProps<T extends string> {
  label: string;
  value: T | null;
  options: readonly Option<T>[];
  onChange(value: T): void;
  /** Les cases se partagent toute la largeur. */
  fill?: boolean;
  disabled?: boolean;
  className?: string;
}

/** Un choix parmi quelques-uns, tous visibles. Au clavier : une seule étape de tabulation, puis les flèches. */
export function Segmented<T extends string>({ label, value, options, onChange, fill = false, disabled = false, className }: SegmentedProps<T>) {
  const group = useRef<HTMLDivElement>(null);
  const current = options.findIndex((option) => option.value === value);

  function onKeyDown(event: KeyboardEvent) {
    const step = { ArrowRight: 1, ArrowDown: 1, ArrowLeft: -1, ArrowUp: -1 }[event.key];
    if (step === undefined) return;
    event.preventDefault();
    const next = (Math.max(current, 0) + step + options.length) % options.length;
    const option = options[next];
    if (!option) return;
    onChange(option.value);
    group.current?.querySelectorAll<HTMLButtonElement>("[role=radio]")[next]?.focus();
  }

  return (
    <div
      ref={group}
      role="radiogroup"
      aria-label={label}
      onKeyDown={onKeyDown}
      className={cx("inline-flex max-w-full rounded-sm border border-line-strong bg-page", fill && "w-full", className)}
    >
      {options.map((option, index) => {
        const checked = index === current;
        return (
          <button
            key={option.value}
            type="button"
            role="radio"
            aria-checked={checked}
            tabIndex={checked || (current < 0 && index === 0) ? 0 : -1}
            disabled={disabled}
            onClick={() => onChange(option.value)}
            className={cx(
              "min-h-[1.9rem] min-w-0 px-2.5 text-sm font-[540] whitespace-nowrap transition-colors duration-100 not-first:border-l not-first:border-line max-sm:min-h-10",
              fill && "flex-1",
              checked ? "bg-sky text-ink" : "text-ink-2 enabled:hover:bg-press enabled:hover:text-ink",
              disabled && !checked && "text-ink-3",
            )}
          >
            {option.label}
          </button>
        );
      })}
    </div>
  );
}

/** Plusieurs choix à la fois, tous visibles. */
export function Toggles<T extends string | number>({
  label,
  values,
  options,
  onToggle,
  disabled = false,
}: {
  label: string;
  values: readonly T[];
  options: readonly { value: T; label: ReactNode }[];
  onToggle(value: T): void;
  disabled?: boolean;
}) {
  return (
    <div role="group" aria-label={label} className="flex flex-wrap gap-1">
      {options.map((option) => {
        const on = values.includes(option.value);
        return (
          <button
            key={option.value}
            type="button"
            aria-pressed={on}
            disabled={disabled}
            onClick={() => onToggle(option.value)}
            className={cx(
              "tabular min-h-[1.86rem] min-w-[2.2rem] rounded-sm border px-2 text-sm font-[540] transition-colors duration-100 max-sm:min-h-10 max-sm:min-w-11",
              on ? "border-horizon bg-sky text-ink" : "border-line-strong text-ink-2 enabled:hover:bg-press enabled:hover:text-ink",
              disabled && "opacity-60",
            )}
          >
            {option.label}
          </button>
        );
      })}
    </div>
  );
}
