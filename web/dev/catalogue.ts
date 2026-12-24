import type { AgentInfo, WeaponInfo } from "../src/api/types.ts";

const AGENTS =
  "Astra Breach Brimstone Chamber Clove Cypher Deadlock Fade Gekko Harbor Iso Jett KAY/O Killjoy Miks Neon Omen Phoenix Raze Reyna Sage Skye Sova Tejo Veto Viper Vyse Waylay Yoru";

export const agents: AgentInfo[] = AGENTS.split(" ").map((name) => ({ slug: name.toLowerCase().replace("/", ""), name }));

/** Nom, coups par seconde, automatique. */
const WEAPONS: [string, number, boolean][] = [
  ["Ares", 13, true],
  ["Bandit", 5.1, false],
  ["Bucky", 1.1, false],
  ["Bulldog", 10, true],
  ["Classic", 6.75, false],
  ["Frenzy", 10, true],
  ["Ghost", 6.75, false],
  ["Golden Gun", 3, false],
  ["Guardian", 5.25, false],
  ["Judge", 3.5, true],
  ["Marshal", 1.5, false],
  ["Melee", 2, true],
  ["Odin", 12, true],
  ["Operator", 0.6, false],
  ["Outlaw", 2.75, false],
  ["Phantom", 11, true],
  ["Sheriff", 4, false],
  ["Shorty", 3.33, false],
  ["Spectre", 13.33, true],
  ["Stinger", 16, true],
  ["Vandal", 9.75, true],
  ["Warden", 6.5, true],
];

export const weapons: WeaponInfo[] = WEAPONS.map(([name, shotsPerSecond, automatic]) => ({
  slug: name.toLowerCase().replace(" ", "-"),
  name,
  automatic,
  shotsPerSecond,
}));
