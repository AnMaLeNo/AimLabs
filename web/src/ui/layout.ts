import { useSyncExternalStore } from "react";

import type { Layout } from "../domain/keys";

/**
 * Ce qui est imprimé sur les touches de ce clavier. Certains navigateurs le disent ; dans les autres, la page
 * l'apprend de chaque touche qu'on y tape, et s'en souvient.
 */
const STORED = "aimlabs.clavier";
const listeners = new Set<() => void>();
let layout: Layout = new Map(stored());

function stored(): [string, string][] {
  try {
    return JSON.parse(localStorage.getItem(STORED) ?? "[]") as [string, string][];
  } catch {
    return [];
  }
}

function learn(entries: Iterable<readonly [string, string]>): void {
  const next = new Map(layout);
  for (const [code, printed] of entries) next.set(code, printed);
  if (next.size === layout.size && [...next].every(([code, printed]) => layout.get(code) === printed)) return;
  layout = next;
  localStorage.setItem(STORED, JSON.stringify([...layout]));
  for (const listener of listeners) listener();
}

export function learnFrom({ code, key, shiftKey, altKey, ctrlKey }: KeyboardEvent): void {
  if (/^(Key|Digit|Intl|Bracket|Semicolon|Quote|Comma|Period|Slash|Backslash|Backquote|Minus|Equal)/.test(code) && key.length === 1 && !shiftKey && !altKey && !ctrlKey)
    learn([[code, key]]);
}

interface KeyboardWithLayout {
  keyboard?: { getLayoutMap(): Promise<Iterable<[string, string]>> };
}

export function watchLayout(): () => void {
  void (navigator as KeyboardWithLayout).keyboard?.getLayoutMap().then(learn, () => {});
  window.addEventListener("keydown", learnFrom);
  return () => window.removeEventListener("keydown", learnFrom);
}

export function useLayout(): Layout {
  return useSyncExternalStore(
    (listener) => {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
    () => layout,
  );
}
