import { type ReactNode, useId } from "react";

import { cx } from "./classes";

interface SwitchProps {
  checked: boolean;
  onChange(checked: boolean): void;
  label: ReactNode;
  help?: ReactNode;
  /** À droite du nom : une touche, un état. */
  aside?: ReactNode;
  disabled?: boolean;
  /** Il commande un tir : allumé, il est jaune. */
  live?: boolean;
}

/** Un interrupteur et son nom. Toute la ligne se clique. */
export function Switch({ checked, onChange, label, help, aside, disabled = false, live = false }: SwitchProps) {
  const id = useId();
  return (
    <div className="flex items-start gap-3 max-sm:min-h-11">
      <SwitchTrack id={id} checked={checked} onChange={onChange} live={live} disabled={disabled} describedBy={help ? `${id}-help` : undefined} />
      <div className="min-w-0 flex-1">
        <div className="flex items-baseline justify-between gap-2">
          <label htmlFor={id} className={cx("cursor-pointer font-[540]", disabled && "text-ink-3")}>
            {label}
          </label>
          {aside}
        </div>
        {help && (
          <p id={`${id}-help`} className="text-sm text-ink-3">
            {help}
          </p>
        )}
      </div>
    </div>
  );
}

interface SwitchTrackProps {
  id: string;
  checked: boolean;
  onChange(checked: boolean): void;
  live?: boolean;
  disabled?: boolean;
  describedBy?: string | undefined;
}

/** L'interrupteur seul : son nom est un `label` ailleurs dans la ligne. */
export function SwitchTrack({ id, checked, onChange, live = false, disabled = false, describedBy }: SwitchTrackProps) {
  return (
    <button
      type="button"
      role="switch"
      id={id}
      aria-checked={checked}
      aria-describedby={describedBy}
      disabled={disabled}
      onClick={() => onChange(!checked)}
      className={cx(
        // La surface qui se touche déborde le dessin.
        "relative mt-[0.1rem] h-[1.2rem] w-[2.15rem] shrink-0 rounded-sm border transition-colors duration-100 after:absolute after:-inset-x-1.5 after:-inset-y-3",
        !checked && "border-line-strong bg-page",
        checked && (live ? "border-tracer bg-tracer/25" : "border-horizon bg-sky"),
        "disabled:opacity-50",
      )}
    >
      <span
        className={cx(
          "absolute top-[2px] bottom-[2px] left-[2px] w-[calc(50%-3px)] transition-transform duration-100",
          checked ? "translate-x-[calc(100%+2px)]" : "translate-x-0",
          checked ? (live ? "bg-tracer" : "bg-ink") : "bg-line-strong",
        )}
      />
    </button>
  );
}
