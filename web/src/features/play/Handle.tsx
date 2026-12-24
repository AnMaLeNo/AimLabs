import { type KeyboardEvent, type PointerEvent, type ReactNode, useEffect, useRef, useState } from "react";

import { type Extent, type Frame, type Pixel, toPoint } from "../../domain/plan";
import { clamp, snap } from "../../domain/stats";

interface Limits {
  min: number;
  max: number;
  step: number;
}

interface HandleProps {
  label: string;
  at: Pixel;
  frame: Frame;
  value: number;
  limits: Limits;
  /** La valeur dite à voix haute. */
  text: string;
  axis: "ahead" | "across";
  onChange(value: number): void;
  /** Ce que vaut la prise à cet endroit du plan, en mètres. */
  read(point: { x: number; ahead: number }): number;
  onDragging?(dragging: boolean): void;
  children: ReactNode;
}

/** Une prise sur le plan : on la tire à la souris ou au doigt, on la pousse aux flèches. */
export function Handle({ label, at, frame, value, limits, text, axis, onChange, read, onDragging, children }: HandleProps) {
  const [dragging, setDragging] = useState(false);
  const grabbed = useRef(0);

  function commit(next: number) {
    const allowed = clamp(snap(next, limits.step), limits.min, limits.max);
    if (allowed !== value) onChange(allowed);
  }

  function pointAt(event: PointerEvent<SVGGElement>) {
    const box = event.currentTarget.ownerSVGElement?.getBoundingClientRect();
    return toPoint(frame, { left: event.clientX - (box?.left ?? 0), top: event.clientY - (box?.top ?? 0) });
  }

  function drag(on: boolean) {
    setDragging(on);
    onDragging?.(on);
  }

  function onKeyDown(event: KeyboardEvent) {
    const keys = axis === "ahead" ? { ArrowUp: 1, ArrowDown: -1, PageUp: 10, PageDown: -10 } : { ArrowRight: 1, ArrowLeft: -1, PageUp: 10, PageDown: -10 };
    const steps = keys[event.key as keyof typeof keys];
    if (steps === undefined) return;
    event.preventDefault();
    commit(value + steps * limits.step * (event.shiftKey ? 10 : 1));
  }

  return (
    <g
      transform={`translate(${at.left} ${at.top})`}
      role="slider"
      tabIndex={0}
      aria-label={label}
      aria-orientation={axis === "ahead" ? "vertical" : "horizontal"}
      aria-valuenow={value}
      aria-valuemin={limits.min}
      aria-valuemax={limits.max}
      aria-valuetext={text}
      className="group/handle cursor-grab outline-none data-dragging:cursor-grabbing"
      data-dragging={dragging || undefined}
      onKeyDown={onKeyDown}
      onPointerDown={(event) => {
        if (event.button !== 0) return;
        event.currentTarget.setPointerCapture(event.pointerId);
        // La prise ne saute pas sous le pointeur : elle garde l'écart avec lequel on l'a saisie.
        grabbed.current = value - read(pointAt(event));
        drag(true);
      }}
      onPointerMove={(event) => dragging && commit(read(pointAt(event)) + grabbed.current)}
      onPointerUp={() => drag(false)}
      onPointerCancel={() => drag(false)}
    >
      {children}
    </g>
  );
}

/**
 * Pendant qu'on tire une prise vers le bord, le plan s'élargit et montre plus loin. L'échelle ne revient à sa mesure
 * qu'une fois la prise lâchée : elle ne bouge pas sous la main.
 */
export function useStretch(extent: Extent, reached: number, dragging: boolean, limit: number): Extent {
  const [held, setHeld] = useState<Extent | null>(null);
  if (dragging && held === null) setHeld(extent);
  if (!dragging && held !== null) setHeld(null);
  const nearEdge = held !== null && reached > held.ahead * 0.93 && held.ahead < limit;
  useEffect(() => {
    if (!nearEdge) return;
    const timer = setInterval(() => setHeld((known) => known && { ...known, ahead: Math.min(limit, known.ahead * 1.02) }), 16);
    return () => clearInterval(timer);
  }, [nearEdge, limit]);
  return held ?? extent;
}
