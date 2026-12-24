import { type KeyboardEvent, useId, useRef, useState } from "react";

import { cx } from "./classes";
import { useFloating } from "./floating";
import { Icon } from "./icons";

export interface PickerItem {
  value: string;
  label: string;
  detail?: string;
}

export interface PickerGroup {
  name?: string;
  items: readonly PickerItem[];
}

interface PickerProps {
  label: string;
  value: string;
  groups: readonly PickerGroup[];
  onChange(value: string): void;
  columns?: 3 | 4 | 5;
  disabled?: boolean;
  hideLabel?: boolean;
}

/** Sans accents ni casse, pour chercher « kayo » et trouver « KAY/O ». */
function bare(text: string): string {
  return text
    .normalize("NFD")
    .replace(/[^\p{L}\p{N}]/gu, "")
    .toLowerCase();
}

/** Un choix parmi beaucoup : on ouvre, on tape deux lettres ou on se déplace aux flèches, Entrée choisit. */
export function Picker({ label, value, groups, onChange, columns = 4, disabled = false, hideLabel = false }: PickerProps) {
  const id = useId();
  const trigger = useRef<HTMLButtonElement>(null);
  const panel = useRef<HTMLDivElement>(null);
  const [open, setOpen] = useState(false);
  const [search, setSearch] = useState("");
  const [active, setActive] = useState(value);

  const shown = groups
    .map((group) => ({ ...group, items: group.items.filter((item) => bare(item.label).includes(bare(search))) }))
    .filter(({ items }) => items.length > 0);
  const items = shown.flatMap((group) => group.items);
  const current = items.find((item) => item.value === active) ?? items[0];
  const chosen = groups.flatMap((group) => group.items).find((item) => item.value === value);

  function close() {
    setOpen(false);
    trigger.current?.focus();
  }

  function choose(next: string) {
    if (next !== value) onChange(next);
    close();
  }

  /** La case la plus proche dans cette direction, telle qu'elle se voit : les colonnes et les groupes n'ont rien à savoir. */
  function neighbour(horizontal: number, vertical: number): string | undefined {
    const cells = [...(panel.current?.querySelectorAll<HTMLElement>("[role=option]") ?? [])];
    const from = cells.find((cell) => cell.dataset["value"] === current?.value)?.getBoundingClientRect();
    if (!from) return undefined;
    let best: { distance: number; value: string | undefined } = { distance: Infinity, value: undefined };
    for (const cell of cells) {
      const to = cell.getBoundingClientRect();
      const across = to.left - from.left;
      const down = to.top - from.top;
      const forward = across * horizontal + down * vertical;
      if (forward < 4 || (horizontal !== 0 && Math.abs(down) > 4)) continue;
      const distance = forward + 3 * Math.abs(horizontal === 0 ? across : 0);
      if (distance < best.distance) best = { distance, value: cell.dataset["value"] };
    }
    return best.value;
  }

  function onKeyDown(event: KeyboardEvent) {
    const move = { ArrowRight: [1, 0], ArrowLeft: [-1, 0], ArrowDown: [0, 1], ArrowUp: [0, -1] }[event.key];
    if (move) {
      event.preventDefault();
      const next = neighbour(move[0] ?? 0, move[1] ?? 0);
      if (next === undefined) return;
      setActive(next);
      panel.current?.querySelector(`[data-value="${CSS.escape(next)}"]`)?.scrollIntoView({ block: "nearest" });
    } else if (event.key === "Enter" && current) {
      event.preventDefault();
      choose(current.value);
    } else if (event.key === "Tab") {
      setOpen(false);
    }
  }

  useFloating(open, trigger, panel, close);

  return (
    <div className="min-w-0">
      <span id={`${id}-label`} className={cx("mb-0.5 block text-xs text-ink-2", hideLabel && "sr-only")}>
        {label}
      </span>
      <button
        ref={trigger}
        type="button"
        aria-haspopup="listbox"
        aria-expanded={open}
        aria-labelledby={`${id}-label ${id}-value`}
        disabled={disabled}
        onClick={() => {
          setSearch("");
          setActive(value);
          setOpen(!open);
        }}
        className="flex h-[1.95rem] w-full items-center justify-between gap-2 rounded-sm border border-line-strong bg-page px-2.5 text-left font-[540] transition-colors duration-100 enabled:hover:bg-press disabled:border-line disabled:text-ink-3 max-sm:h-11"
      >
        <span id={`${id}-value`} className="truncate">
          {chosen?.label ?? value}
        </span>
        <Icon name="chevron" className="shrink-0 text-ink-3" />
      </button>
      {open && (
        <div ref={panel} popover="manual" className="floating flex w-[30rem] max-w-[calc(100vw-16px)] flex-col">
          <div className="flex items-center gap-2 border-b border-line px-3 text-ink-3">
            <Icon name="search" />
            <input
              autoFocus
              type="text"
              role="combobox"
              aria-expanded="true"
              aria-controls={`${id}-list`}
              aria-activedescendant={current ? `${id}-${current.value}` : undefined}
              aria-label={`Chercher : ${label}`}
              placeholder="Chercher"
              autoComplete="off"
              value={search}
              onChange={(event) => setSearch(event.target.value)}
              onKeyDown={onKeyDown}
              className="h-9 min-w-0 flex-1 bg-transparent text-ink outline-none placeholder:text-ink-3 max-sm:h-12"
            />
          </div>
          <div id={`${id}-list`} role="listbox" aria-label={label} className="min-h-0 overflow-y-auto p-1.5">
            {items.length === 0 && <p className="px-2 py-3 text-sm text-ink-2">Rien ne s’appelle comme ça.</p>}
            {shown.map((group, index) => (
              <div key={group.name ?? index} role="group" aria-label={group.name} className="not-first:mt-2">
                {group.name && <p className="px-2 pb-1 text-xs text-ink-3">{group.name}</p>}
                <div className={cx("grid gap-0.5 max-sm:grid-cols-3", { 3: "grid-cols-3", 4: "grid-cols-4", 5: "grid-cols-5" }[columns])}>
                  {group.items.map((item) => (
                    <div
                      key={item.value}
                      id={`${id}-${item.value}`}
                      role="option"
                      aria-selected={item.value === value}
                      data-value={item.value}
                      onPointerMove={() => setActive(item.value)}
                      onClick={() => choose(item.value)}
                      className={cx(
                        "flex min-w-0 cursor-pointer items-baseline justify-between gap-1 rounded-sm border px-2 py-[0.28rem] text-sm max-sm:py-2.5",
                        item.value === value ? "bg-sky" : item === current && "bg-press",
                        item === current ? "border-focus" : "border-transparent",
                      )}
                    >
                      <span className="truncate">{item.label}</span>
                      {item.detail && <span className="tabular text-xs text-ink-2">{item.detail}</span>}
                    </div>
                  ))}
                </div>
              </div>
            ))}
          </div>
        </div>
      )}
    </div>
  );
}
