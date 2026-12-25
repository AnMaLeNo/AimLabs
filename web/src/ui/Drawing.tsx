import { type PointerEvent, type RefObject, type SVGProps, useLayoutEffect, useRef, useState } from "react";

import { cx } from "./classes";

/**
 * Tous les dessins sont écrits en pixels « de base », pour un texte de 14 pixels. La page grandit avec l'écran : le
 * dessin grandit d'autant, et ses filets restent d'un pixel.
 */
const BASE = 14;

/** Combien de pixels de la page fait un pixel de base. */
export function unit(): number {
  return parseFloat(getComputedStyle(document.documentElement).fontSize) / BASE || 1;
}

/** Une longueur de base, en CSS. */
export function rem(pixels: number): string {
  return `${pixels / BASE}rem`;
}

/** La place dont dispose un dessin, en pixels de base, tenue à jour. Nulle tant qu'elle n'est pas connue. */
export function useSize<E extends Element>(): [RefObject<E | null>, { width: number; height: number }] {
  const ref = useRef<E>(null);
  const [size, setSize] = useState({ width: 0, height: 0 });
  useLayoutEffect(() => {
    const element = ref.current;
    if (!element) return;
    const measure = () => {
      const box = element.getBoundingClientRect();
      const [width, height] = [box.width / unit(), box.height / unit()];
      setSize((known) => (known.width === width && known.height === height ? known : { width, height }));
    };
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(element);
    return () => observer.disconnect();
  }, []);
  return [ref, size];
}

/** Où est le pointeur dans cet élément, en pixels de base. */
export function pointIn(event: PointerEvent, element: Element = event.currentTarget): { left: number; top: number } {
  const box = element.getBoundingClientRect();
  return { left: (event.clientX - box.left) / unit(), top: (event.clientY - box.top) / unit() };
}

export function Drawing({ width, height, className, ...props }: { width: number; height: number } & Omit<SVGProps<SVGSVGElement>, "width" | "height" | "viewBox">) {
  return <svg viewBox={`0 0 ${width} ${height}`} style={{ width: rem(width), height: rem(height) }} className={cx("drawing block", className)} {...props} />;
}
