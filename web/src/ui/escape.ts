import { useEffect, useEffectEvent } from "react";

const handlers: (() => void)[] = [];

/** Échap ferme ce qui s'est ouvert en dernier : un composant ouvert pose ici de quoi se fermer. */
export function useEscape(active: boolean, close: () => void): void {
  const run = useEffectEvent(close);
  useEffect(() => {
    if (!active) return;
    const handler = () => run();
    handlers.push(handler);
    return () => {
      handlers.splice(handlers.indexOf(handler), 1);
    };
  }, [active]);
}

/** Écoute Échap pour toute la page. Quand plus rien n'est ouvert, la touche revient à `otherwise`. */
export function useEscapeListener(otherwise: () => void): void {
  const run = useEffectEvent(otherwise);
  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key !== "Escape" || event.defaultPrevented) return;
      event.preventDefault();
      // Tenue, la touche fermerait tout d'un coup, puis rendrait la main au jeu, qui rouvrirait la page.
      if (event.repeat) return;
      const handler = handlers.at(-1);
      if (handler) handler();
      else run();
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, []);
}
