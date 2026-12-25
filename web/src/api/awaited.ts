import type { BenchPlayer, GameSnapshot } from "./types";

// Ce que l'interface sait déjà montrer et que l'API ne dit pas encore. Un champ qui arrive dans `types.ts` quitte ce
// fichier ; quand il est vide, il disparaît.

/**
 * `GameSnapshot.keyboard` : ce qu'impriment les touches du clavier de la machine du jeu, par leur nom du web, sans aucune
 * touche morte ni modificateur (`{ "KeyW": "z", "Semicolon": "m" }`). Absent ou vide : le système ne le dit pas.
 */
export function keyboardOf(snapshot: GameSnapshot): Readonly<Record<string, string>> | null {
  return (snapshot as { keyboard?: Record<string, string> }).keyboard ?? null;
}

/**
 * `BenchSnapshot.player` : qui passe l'épreuve en cours. D'ici là, l'état du jeu le dit presque toujours : un bot n'est
 * armé que si c'est lui, seule la visée se passe à la souris, et le jeu ne se met en pause que pour une personne.
 * `null` : une personne ou le jeu lui-même, rien ne dit lequel.
 */
export function playerIn({ bench, bot, playing }: GameSnapshot): BenchPlayer | null {
  if (!bench) return null;
  const { player } = bench as { player?: BenchPlayer };
  if (player) return player;
  if (bot?.armed || bench.step.kind === "waitingForBot") return "bot";
  if (bench.bench.kind !== "aim") return "oracle";
  return playing ? null : "human";
}
