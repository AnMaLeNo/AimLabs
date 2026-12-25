import { type KeyboardEvent, type MouseEvent, useEffect, useId, useLayoutEffect, useRef, useState } from "react";

import { plain } from "../domain/format";
import { clamp, snap } from "../domain/stats";
import { cx } from "./classes";

interface NumberFieldProps {
  label: string;
  value: number;
  onChange(value: number): void;
  min: number;
  max: number;
  /** De combien les flèches et les boutons font avancer. */
  step: number;
  /** Le plus petit écart qu'on peut taper, s'il est plus fin que le pas. */
  precision?: number;
  unit?: string;
  /** Le nom ne se voit pas : le contexte le dit déjà. */
  hideLabel?: boolean;
  disabled?: boolean;
  /** Quand la saisie commence ou finit : pour montrer sur un dessin ce qu'elle change. */
  onEditing?(editing: boolean): void;
}

/**
 * Un nombre : on le tape (virgule ou point), on le pousse aux flèches (Maj : dix fois plus), ou on clique sur − et +.
 * Toute la case est le champ : où qu'on y clique, la valeur est choisie, et ce qu'on tape la remplace.
 */
export function NumberField({ label, value, onChange, min, max, step, precision = step, unit = "", hideLabel = false, disabled = false, onEditing }: NumberFieldProps) {
  const id = useId();
  const input = useRef<HTMLInputElement>(null);
  const [draft, setDraft] = useState<string | null>(null);
  const typed = draft === null ? null : numberIn(draft);
  const shown = plain(value, 3);

  // Poussée aux flèches ou aux boutons, la nouvelle valeur est choisie à son tour.
  useLayoutEffect(() => {
    if (draft === null && document.activeElement === input.current) input.current?.select();
  }, [draft, shown]);

  function commit(next: number) {
    const allowed = clamp(snap(next, precision), min, max);
    if (allowed !== value) onChange(allowed);
  }

  function commitDraft() {
    if (typed !== null) commit(typed);
    setDraft(null);
  }

  /** Part de ce qui vient d'être tapé, même sans l'avoir validé. */
  function push(by: number) {
    commit((typed ?? value) + by);
    setDraft(null);
  }

  function onKeyDown(event: KeyboardEvent) {
    const direction = { ArrowUp: 1, ArrowDown: -1 }[event.key];
    if (direction !== undefined) {
      event.preventDefault();
      push(direction * step * (event.shiftKey ? 10 : 1));
    } else if (event.key === "Enter") {
      commitDraft();
    } else if (event.key === "Escape" && draft !== null) {
      event.preventDefault();
      setDraft(null);
    }
  }

  /** Pour le navigateur, le champ n'est que le chiffre ; et WebKit y pose le curseur au lieu de garder la valeur choisie. */
  function onMouseDown(event: MouseEvent) {
    const field = input.current;
    if (!field || disabled || event.button !== 0 || (event.target === field && document.activeElement === field)) return;
    event.preventDefault();
    field.focus();
    field.select();
  }

  return (
    <div data-field className="min-w-0">
      <label htmlFor={id} className={cx("mb-0.5 block text-xs text-ink-2", hideLabel && "sr-only")}>
        {label}
      </label>
      <div
        onMouseDown={onMouseDown}
        className="flex h-[1.95rem] items-stretch rounded-sm border border-line-strong bg-page focus-within:border-focus has-[input:enabled]:cursor-text has-[input:disabled]:border-line has-[input:disabled]:text-ink-3 max-sm:h-11"
      >
        <Stepper sign="−" disabled={disabled || value <= min} onStep={() => push(-step)} />
        <div className="flex min-w-0 flex-1 items-baseline justify-center gap-[0.25em] self-center">
          <input
            ref={input}
            id={id}
            type="text"
            inputMode="decimal"
            role="spinbutton"
            autoComplete="off"
            aria-valuenow={value}
            aria-valuemin={min}
            aria-valuemax={max}
            aria-valuetext={`${shown} ${unit}`.trim()}
            disabled={disabled}
            value={draft ?? shown}
            onChange={(event) => setDraft(event.target.value)}
            onKeyDown={onKeyDown}
            onFocus={(event) => {
              event.target.select();
              onEditing?.(true);
            }}
            onBlur={() => {
              commitDraft();
              onEditing?.(false);
            }}
            style={{ width: `${Math.max(2, (draft ?? shown).length) + 0.4}ch` }}
            className="tabular min-w-0 bg-transparent text-right font-[560] outline-none"
          />
          {unit && <span className="tabular text-sm text-ink-3">{unit}</span>}
        </div>
        <Stepper sign="+" disabled={disabled || value >= max} onStep={() => push(step)} />
      </div>
    </div>
  );
}

/** Le nombre tapé, avec une virgule ou un point. `null` : ce n'en est pas un. */
function numberIn(text: string): number | null {
  const bare = text.replace(",", ".").replace(/\s/g, "");
  return bare === "" || !Number.isFinite(Number(bare)) ? null : Number(bare);
}

/** Pour la souris et le doigt seulement : au clavier, les flèches font la même chose depuis le champ. */
function Stepper({ sign, disabled, onStep }: { sign: string; disabled: boolean; onStep(): void }) {
  const [held, setHeld] = useState(false);
  const run = useRef(onStep);
  useEffect(() => {
    run.current = onStep;
  });

  useEffect(() => {
    if (!held || disabled) return;
    let timer = setTimeout(function again() {
      run.current();
      timer = setTimeout(again, 60);
    }, 380);
    return () => clearTimeout(timer);
  }, [held, disabled]);

  return (
    <button
      type="button"
      tabIndex={-1}
      aria-hidden="true"
      disabled={disabled}
      onPointerDown={(event) => {
        if (event.button !== 0) return;
        // Au doigt, le champ ne prend pas la main : le clavier du téléphone s'ouvrirait à chaque pas.
        if (event.pointerType !== "mouse") event.preventDefault();
        onStep();
        setHeld(true);
      }}
      onPointerUp={() => setHeld(false)}
      onPointerLeave={() => setHeld(false)}
      onPointerCancel={() => setHeld(false)}
      className="w-[1.55rem] shrink-0 text-ink-3 select-none enabled:hover:bg-press enabled:hover:text-ink disabled:opacity-40 max-sm:w-10"
    >
      {sign}
    </button>
  );
}
