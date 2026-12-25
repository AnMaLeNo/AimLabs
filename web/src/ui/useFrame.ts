import { useEffect, useEffectEvent } from "react";

import { clamp } from "../domain/stats";

/** Appelle `draw` à chaque image affichée, avec le temps écoulé depuis la précédente (en secondes), tant que `active`. */
export function useFrame(active: boolean, draw: (elapsed: number) => void): void {
  const run = useEffectEvent(draw);
  useEffect(() => {
    if (!active) return;
    let last = performance.now();
    let request = requestAnimationFrame(function next(now) {
      // Après une pause de l'onglet, on ne rattrape pas le temps perdu ; et la première image a pu commencer avant l'appel.
      run(clamp((now - last) / 1000, 0, 0.1));
      last = now;
      request = requestAnimationFrame(next);
    });
    return () => cancelAnimationFrame(request);
  }, [active]);
}
