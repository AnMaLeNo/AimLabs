import type { Action, Bindings, ParamSpec } from "../api/types";

/**
 * Une touche porte le nom que lui donne le web : sa place sur le clavier (`KeyW`), pas la lettre imprimée dessus. Sur
 * un clavier français, `KeyW` est la touche « Z » : `layout` dit ce qui est imprimé, pour l'écrire comme on le lit.
 */
export type Layout = ReadonlyMap<string, string>;

/** `original` : la touche que le jeu lui donne tant qu'on n'en a pas choisi une autre (`Bindings::default` dans `core`). */
export const ACTIONS: readonly { action: Action; name: string; original: string }[] = [
  { action: "forward", name: "Avancer", original: "KeyW" },
  { action: "back", name: "Reculer", original: "KeyS" },
  { action: "left", name: "Aller à gauche", original: "KeyA" },
  { action: "right", name: "Aller à droite", original: "KeyD" },
  { action: "jump", name: "Sauter", original: "Space" },
  { action: "sprint", name: "Courir", original: "ShiftLeft" },
  { action: "fire", name: "Tirer", original: "MouseLeft" },
  { action: "reload", name: "Recharger", original: "KeyR" },
  { action: "inspect", name: "Inspecter l’arme", original: "KeyF" },
  { action: "resetTargets", name: "Revenir au départ, cibles relevées", original: "KeyT" },
  { action: "assistToggle", name: "Armer ou désarmer le bot", original: "CapsLock" },
  { action: "assistHold", name: "L’armer tant qu’on la tient", original: "AltLeft" },
];

export function originalBindings(): Bindings {
  return Object.fromEntries(ACTIONS.map(({ action, original }) => [action, [original]]));
}

export function isOriginal(bindings: Bindings): boolean {
  return ACTIONS.every(({ action, original }) => bindings[action]?.join() === original);
}

const MOUSE_BUTTONS = ["MouseLeft", "MouseMiddle", "MouseRight", "MouseBack", "MouseForward"] as const;

/** Le nom du bouton de souris d'un évènement, tel que le jeu l'attend. */
export function mouseBinding(button: number): string | null {
  return MOUSE_BUTTONS[button] ?? null;
}

const NAMES: Record<string, string> = {
  MouseLeft: "Clic gauche",
  MouseMiddle: "Clic molette",
  MouseRight: "Clic droit",
  MouseBack: "Souris, précédent",
  MouseForward: "Souris, suivant",
  Space: "Espace",
  CapsLock: "Verr. Maj",
  ShiftLeft: "Maj gauche",
  ShiftRight: "Maj droite",
  ControlLeft: "Ctrl gauche",
  ControlRight: "Ctrl droit",
  AltLeft: "Alt",
  AltRight: "Alt Gr",
  MetaLeft: "Super gauche",
  MetaRight: "Super droite",
  Tab: "Tab",
  Enter: "Entrée",
  Backspace: "Retour arrière",
  Delete: "Suppr",
  Insert: "Inser",
  Home: "Début",
  End: "Fin",
  PageUp: "Page préc.",
  PageDown: "Page suiv.",
  ArrowUp: "Haut",
  ArrowDown: "Bas",
  ArrowLeft: "Gauche",
  ArrowRight: "Droite",
};

/** Ce qu'une touche imprime sur un clavier américain, à défaut d'en savoir plus. */
const US_SYMBOLS: Record<string, string> = {
  Backquote: "`",
  Minus: "-",
  Equal: "=",
  BracketLeft: "[",
  BracketRight: "]",
  Backslash: "\\",
  Semicolon: ";",
  Quote: "'",
  Comma: ",",
  Period: ".",
  Slash: "/",
  IntlBackslash: "<",
};

export function keyName(code: string, layout: Layout = new Map()): string {
  const named = NAMES[code];
  if (named) return named;
  const printed = layout.get(code);
  if (printed) return printed.toUpperCase();
  if (/^Key[A-Z]$/.test(code)) return code.slice(3);
  if (/^Digit\d$/.test(code)) return code.slice(5);
  if (/^Numpad/.test(code)) return `Pavé ${code.slice(6)}`;
  return US_SYMBOLS[code] ?? code;
}

export interface Conflict {
  /** La touche partagée. */
  key: string;
  /** Tout ce qu'elle fait. */
  uses: string[];
}

/** Les touches qui font deux choses à la fois, réglages du bot connecté compris. */
export function conflicts(bindings: Bindings, bot: { name: string; params: readonly ParamSpec[] } | null): Conflict[] {
  const uses = new Map<string, string[]>();
  const add = (key: string, use: string) => uses.set(key, [...(uses.get(key) ?? []), use]);
  for (const { action, name } of ACTIONS) for (const key of new Set(bindings[action] ?? [])) add(key, name);
  for (const { key, label } of bot?.params ?? []) if (key) add(key, `${label} (${bot?.name})`);
  return [...uses].filter(([, list]) => list.length > 1).map(([key, list]) => ({ key, uses: list }));
}

/** Donne cette touche à une action. Elle remplace la touche `replaced`, ou s'ajoute aux autres. */
export function bind(bindings: Bindings, action: Action, key: string, replaced: string | null): Bindings {
  const current = bindings[action] ?? [];
  const next = replaced === null ? [...current, key] : current.map((other) => (other === replaced ? key : other));
  return { ...bindings, [action]: [...new Set(next)] };
}

export function unbind(bindings: Bindings, action: Action, key: string): Bindings {
  return { ...bindings, [action]: (bindings[action] ?? []).filter((other) => other !== key) };
}
