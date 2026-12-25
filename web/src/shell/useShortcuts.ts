import { useEffect, useEffectEvent } from "react";
import { useLocation, useNavigate } from "react-router";

import { PAGES } from "./pages";

const TEXT_FIELD = "input:not([type=range], [type=checkbox]), textarea, [contenteditable]";
const SLIDER = "input[type=range]";
const CONTROL = "a, button, input, label, [role=option], [tabindex]";

/** Un clic dans le vide à moins de tant de pixels d'un champ le visait. */
const NEAR = 24;
/** Combien de temps après avoir quitté ou manqué un champ, ou tiré un curseur, un chiffre lui est encore destiné, en ms. */
const MEANT_FOR = 5000;

const within = (target: EventTarget | null, selector: string) => target instanceof Element && target.closest(selector) !== null;

function missesField({ target, clientX, clientY }: MouseEvent): boolean {
  if (within(target, CONTROL)) return false;
  return [...document.querySelectorAll("[data-field]")].some((field) => {
    const { left, right, top, bottom } = field.getBoundingClientRect();
    return clientX > left - NEAR && clientX < right + NEAR && clientY > top - NEAR && clientY < bottom + NEAR;
  });
}

/**
 * Les chiffres 1 à 6 mènent aux pages, sauf quand on vient de toucher un champ : un nombre tapé à côté, ou juste après
 * l'avoir quitté au clavier, ne doit pas emporter ailleurs. Cliquer franchement hors de tout champ les rend aussitôt.
 */
export function useShortcuts(): void {
  const navigate = useNavigate();
  const { pathname } = useLocation();
  const open = useEffectEvent((event: KeyboardEvent) => {
    const page = PAGES[Number(/^Digit(\d)$/.exec(event.code)?.[1] ?? 0) - 1];
    if (page) void navigate(page.path);
  });

  useEffect(() => {
    let touched = -Infinity;
    const over = new AbortController();
    const options = { capture: true, signal: over.signal };
    window.addEventListener("focusout", ({ target, timeStamp }) => within(target, TEXT_FIELD) && (touched = timeStamp), options);
    window.addEventListener("click", (event) => (touched = within(event.target, SLIDER) || missesField(event) ? event.timeStamp : -Infinity), options);
    window.addEventListener(
      "keydown",
      (event) => {
        if (within(event.target, TEXT_FIELD) || event.defaultPrevented || event.ctrlKey || event.metaKey || event.altKey) return;
        if (event.timeStamp - touched < MEANT_FOR) touched = event.timeStamp;
        else open(event);
      },
      { signal: over.signal },
    );
    return () => over.abort();
    // Le champ touché était celui de la page d'avant.
  }, [pathname]);
}
