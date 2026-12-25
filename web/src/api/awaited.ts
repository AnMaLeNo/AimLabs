import type { GameSnapshot } from "./types";

// Ce que l'interface sait déjà montrer et que l'API ne dit pas encore. Un champ qui arrive dans `types.ts` quitte ce
// fichier ; quand il est vide, il disparaît.

/**
 * `GameSnapshot.keyboard` : ce qu'impriment les touches du clavier de la machine du jeu, par leur nom du web, sans aucune
 * touche morte ni modificateur (`{ "KeyW": "z", "Semicolon": "m" }`). Absent ou vide : le système ne le dit pas.
 */
export function keyboardOf(snapshot: GameSnapshot): Readonly<Record<string, string>> | null {
  return (snapshot as { keyboard?: Record<string, string> }).keyboard ?? null;
}
