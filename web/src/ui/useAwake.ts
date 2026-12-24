import { useSyncExternalStore } from "react";

import { useLab, useLive } from "../api/hooks";

const subscribe = (listener: () => void) => {
  document.addEventListener("visibilitychange", listener);
  return () => document.removeEventListener("visibilitychange", listener);
};

/**
 * Quelqu'un peut voir la page. Dans la fenêtre du jeu, personne pendant qu'on joue : ce qui bouge s'arrête et le jeu
 * garde toute la machine pour lui.
 */
export function useAwake(): boolean {
  const visible = useSyncExternalStore(subscribe, () => document.visibilityState === "visible");
  const embedded = useLab().data?.embedded ?? false;
  const playing = useLive(({ snapshot }) => snapshot?.playing ?? false);
  return visible && !(embedded && playing);
}

const reducedMotion = "(prefers-reduced-motion: reduce)";

export function useReducedMotion(): boolean {
  return useSyncExternalStore(
    (listener) => {
      const query = window.matchMedia(reducedMotion);
      query.addEventListener("change", listener);
      return () => query.removeEventListener("change", listener);
    },
    () => window.matchMedia(reducedMotion).matches,
  );
}
