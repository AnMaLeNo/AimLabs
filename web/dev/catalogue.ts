import { readFileSync } from "node:fs";
import { join } from "node:path";

import type { AgentInfo, WeaponInfo } from "../src/api/types.ts";

interface Catalogue {
  agents: Record<string, { name: string }>;
  /** `held` absent : elle se pose au sol, mais ne se tient pas. */
  weapons: Record<string, { name: string; held?: { automatic: boolean; fireRate: number } }>;
}

/** Le vrai catalogue du jeu, et ce que le labo en dit : tous les personnages, et les armes qu'on peut tenir. */
const catalogue = JSON.parse(readFileSync(join(import.meta.dirname, "../../assets/ka/catalog.json"), "utf8")) as Catalogue;

export const agents: AgentInfo[] = Object.entries(catalogue.agents).map(([slug, { name }]) => ({ slug, name }));

export const weapons: WeaponInfo[] = Object.entries(catalogue.weapons).flatMap(([slug, { name, held }]) => (held ? [{ slug, name, automatic: held.automatic, shotsPerSecond: held.fireRate }] : []));

/** Tout ce qui est posé au sol de la vitrine, dans l'ordre où la scène l'aligne. */
export const laid: string[] = Object.keys(catalogue.weapons);
