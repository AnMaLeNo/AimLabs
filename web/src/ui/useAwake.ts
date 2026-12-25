import { useSyncExternalStore } from "react";

const subscribe = (listener: () => void) => {
  document.addEventListener("visibilitychange", listener);
  return () => document.removeEventListener("visibilitychange", listener);
};

/**
 * Quelqu'un peut voir la page. Dans la fenêtre du jeu, elle est cachée pendant qu'on joue : ce qui bouge s'arrête, les
 * connexions se ferment, et le jeu garde toute la machine pour lui.
 */
export function useAwake(): boolean {
  return useSyncExternalStore(subscribe, () => document.visibilityState !== "hidden");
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
