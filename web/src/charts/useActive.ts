import { type KeyboardEvent, useState } from "react";

/**
 * L'élément d'un dessin qu'on est en train de lire : celui sous le pointeur, ou celui où les flèches ont mené. Le même
 * détail se lit des deux façons.
 */
export function useActive(count: number, onRead?: (index: number | null) => void) {
  const [active, setActive] = useState<number | null>(null);
  const current = active !== null && active < count ? active : null;

  function read(next: number | null) {
    if (next === current) return;
    setActive(next);
    onRead?.(next);
  }

  function onKeyDown(event: KeyboardEvent) {
    const next = target(event.key, current, count);
    if (next === null) return;
    event.preventDefault();
    read(next);
  }

  return { active: current, read, area: { tabIndex: 0, onKeyDown, onBlur: () => read(null), onPointerLeave: () => read(null) } };
}

function target(key: string, current: number | null, count: number): number | null {
  if (count === 0) return null;
  if (key === "Home") return 0;
  if (key === "End") return count - 1;
  const step = { ArrowDown: 1, ArrowRight: 1, ArrowUp: -1, ArrowLeft: -1 }[key];
  if (step === undefined) return null;
  if (current === null) return step > 0 ? 0 : count - 1;
  return (current + step + count) % count;
}
