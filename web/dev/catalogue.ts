import { readFileSync } from "node:fs";
import { join } from "node:path";

import type { AgentInfo, WeaponInfo } from "../src/api/types.ts";

interface Catalogue {
  agents: Record<string, { name: string }>;
  /** `held` absent : elle se pose au sol, mais ne se tient pas. */
  weapons: Record<string, { name: string; held?: { automatic: boolean; fireRate: number; muzzle?: unknown } }>;
}

/** Jusqu'où touche ce qui n'a pas de canon, en mètres (`BLADE_REACH` dans `crates/assets`). */
const BLADE_REACH = 1.4;

/**
 * Le vrai catalogue du jeu, et ce que le labo en dit : tous les personnages, et les armes qu'on peut tenir. `laid` : tout
 * ce qui est posé au sol de la vitrine, dans l'ordre où la scène l'aligne.
 */
export function readCatalogue(): { agents: AgentInfo[]; weapons: WeaponInfo[]; laid: string[] } {
  const { agents, weapons } = JSON.parse(readFileSync(join(import.meta.dirname, "../../assets/ka/catalog.json"), "utf8")) as Catalogue;
  return {
    agents: Object.entries(agents).map(([slug, { name }]) => ({ slug, name })),
    weapons: Object.entries(weapons).flatMap(([slug, { name, held }]) => (held ? [{ slug, name, automatic: held.automatic, shotsPerSecond: held.fireRate, reach: held.muzzle ? null : BLADE_REACH }] : [])),
    laid: Object.keys(weapons),
  };
}
