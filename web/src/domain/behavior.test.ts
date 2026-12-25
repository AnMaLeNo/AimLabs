import { expect, it } from "vitest";

import type { BehaviorReport } from "../api/types";
import { session } from "../test/world";
import { lacksManner, lacksReactions } from "./behavior";

const report = (change: Partial<BehaviorReport>): BehaviorReport => ({
  session: session({ shots: 74, hits: 0, score: null }),
  reactions: { appearances: 40, hit: 0, prefired: 0, delaysMs: [], impossible: 0, doubtful: 0, score: null },
  measures: [{ id: "pressDuration", value: 90, reference: null, deviation: null }],
  likeness: null,
  ...change,
});

it("sans note, dit ce qui manque : soixante-quatorze tirs sans une touche ne sont pas trop peu de tirs", () => {
  expect(lacksReactions(report({}))).toBe("il faut 5 cibles touchées après leur apparition, il y en a 0");
  expect(lacksReactions(report({ session: session({ stage: "range", score: null }) }))).toContain("jouer dans l’arène");
  expect(lacksManner(report({}))).toContain("une référence humaine");
});

it("avec une référence, ce sont les appuis qui manquent", () => {
  const compared = { id: "pressDuration" as const, value: 90, reference: { median: 90, spread: 10 }, deviation: null };
  expect(lacksManner(report({ measures: [compared], session: session({ shots: 6 }) }))).toBe("il faut 15 appuis, et 6\u00a0balles sont parties");
  expect(lacksManner(report({ measures: [compared], likeness: 80 }))).toBeNull();
});
