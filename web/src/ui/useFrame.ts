import { useEffect, useEffectEvent } from "react";

/** Appelle `draw` à chaque image affichée, avec le temps écoulé depuis la précédente (en secondes), tant que `active`. */
export function useFrame(active: boolean, draw: (elapsed: number) => void): void {
  const run = useEffectEvent(draw);
  useEffect(() => {
    if (!active) return;
    let last = performance.now();
    let request = requestAnimationFrame(function next(now) {
      // Après une pause de l'onglet, on ne rattrape pas le temps perdu.
      run(Math.min(0.1, (now - last) / 1000));
      last = now;
      request = requestAnimationFrame(next);
    });
    return () => cancelAnimationFrame(request);
  }, [active]);
}
