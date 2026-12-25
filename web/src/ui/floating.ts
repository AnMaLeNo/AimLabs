import { type RefObject, useEffect, useEffectEvent, useLayoutEffect } from "react";

import { useEscape } from "./escape";

const MARGIN = 8;

/**
 * Pose un panneau contre le bouton qui l'ouvre, au-dessus de toute la page, et le ferme quand on fait autre chose :
 * Échap, un clic ailleurs. Sur un téléphone, il prend le bas de l'écran.
 */
export function useFloating(open: boolean, trigger: RefObject<HTMLElement | null>, panel: RefObject<HTMLElement | null>, close: () => void): void {
  const onClose = useEffectEvent(close);
  useEscape(open, close);

  useLayoutEffect(() => {
    const anchor = trigger.current;
    const box = panel.current;
    if (!open || !anchor || !box) return;
    box.showPopover?.();
    const place = () => {
      const from = anchor.getBoundingClientRect();
      const { innerWidth, innerHeight } = window;
      if (innerWidth < 640) {
        Object.assign(box.style, { left: "0px", top: "auto", bottom: "0px", width: "100%", maxWidth: "none", maxHeight: "75%" });
        return;
      }
      const below = innerHeight - from.bottom - 2 * MARGIN;
      const above = from.top - 2 * MARGIN;
      const wanted = box.scrollHeight + 2;
      const under = wanted <= below || below >= above;
      const height = Math.min(wanted, under ? below : above);
      const left = Math.max(MARGIN, Math.min(from.left, innerWidth - box.offsetWidth - MARGIN));
      Object.assign(box.style, {
        left: `${left}px`,
        top: `${under ? from.bottom + 4 : from.top - 4 - height}px`,
        maxHeight: `${under ? below : above}px`,
      });
    };
    place();
    window.addEventListener("resize", place);
    return () => window.removeEventListener("resize", place);
  }, [open, trigger, panel]);

  useEffect(() => {
    if (!open) return;
    const onPointerDown = (event: PointerEvent) => {
      const target = event.target as Node;
      if (!panel.current?.contains(target) && !trigger.current?.contains(target)) onClose();
    };
    document.addEventListener("pointerdown", onPointerDown);
    return () => document.removeEventListener("pointerdown", onPointerDown);
  }, [open, trigger, panel]);
}
