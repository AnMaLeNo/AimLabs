import { type KeyboardEvent, type PointerEvent, type ReactNode, useEffect, useEffectEvent, useRef, useState } from "react";

import { useBenchRunning } from "../../api/hooks";
import { type Extent, type Frame, type Pixel, toPoint } from "../../domain/plan";
import { clamp, snap } from "../../domain/stats";
import { pointIn } from "../../ui/Drawing";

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
  const taken = useBenchRunning();
  const [dragging, setDragging] = useState(false);
  /** Où est le pointeur, et de combien la prise en était écartée quand on l'a saisie : elle ne saute pas sous lui. */
  const pointer = useRef<Pixel>({ left: 0, top: 0 });
  const grabbed = useRef(0);

  function commit(next: number) {
    const allowed = clamp(snap(next, limits.step), limits.min, limits.max);
    if (allowed !== value) onChange(allowed);
  }

  function valueUnder(event: PointerEvent<SVGGElement>) {
    pointer.current = pointIn(event, event.currentTarget.ownerSVGElement ?? event.currentTarget);
    return read(toPoint(frame, pointer.current));
  }

  // Le plan peut s'élargir sous un pointeur immobile : ce qu'il désigne change alors sans qu'il bouge.
  const follow = useEffectEvent(() => dragging && commit(read(toPoint(frame, pointer.current)) + grabbed.current));
  useEffect(() => {
    follow();
  }, [frame.scale]);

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
      tabIndex={taken ? -1 : 0}
      aria-disabled={taken}
      aria-label={label}
      aria-orientation={axis === "ahead" ? "vertical" : "horizontal"}
      aria-valuenow={value}
      aria-valuemin={limits.min}
      aria-valuemax={limits.max}
      aria-valuetext={text}
      className="group/handle cursor-grab outline-none aria-disabled:pointer-events-none data-dragging:cursor-grabbing"
      data-dragging={dragging || undefined}
      onKeyDown={onKeyDown}
      onPointerDown={(event) => {
        if (event.button !== 0) return;
        event.currentTarget.setPointerCapture(event.pointerId);
        grabbed.current = value - valueUnder(event);
        drag(true);
      }}
      onPointerMove={(event) => dragging && commit(valueUnder(event) + grabbed.current)}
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
