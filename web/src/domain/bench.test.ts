import { describe, expect, it } from "vitest";

import { GAME, LAB, run } from "../test/world";
import { benchDifferences, benchKey, type Config, counts, DEFAULTS, describeBench, lineUp, namesFrom, objections, presetOf, sameBench, withPreset } from "./bench";

const names = namesFrom(LAB);
const { crossing, situations, aim } = DEFAULTS;

describe("deux épreuves sont-elles la même ?", () => {
  it("oui, quel que soit l'ordre dans lequel on a coché ou écrit les réglages", () => {
    const { kind, weapon, target, heights, distances, speeds, success } = crossing;
    const shuffled: Config<"crossing"> = { weapon, target, heights: [...heights], distances: [...distances].reverse(), speeds: { ...speeds }, success, kind };
    expect(sameBench(crossing, shuffled)).toBe(true);
    expect(sameBench(situations, { ...situations, cases: [...situations.cases].reverse() })).toBe(true);
  });

  it("non, dès qu'un seul réglage change", () => {
    const others = [
      { ...crossing, success: "hit" as const },
      { ...crossing, weapon: "vandal" },
      { ...crossing, target: "reyna" },
      { ...crossing, heights: ["head" as const] },
      { ...crossing, distances: [5, 10, 20] },
      { ...crossing, speeds: { kind: "limit" as const, passes: 24, slowest: 0.5, fastest: 90 } },
      { ...crossing, speeds: { kind: "fixed" as const, passes: 24, speed: 12 } },
      situations,
    ];
    for (const other of others) expect(sameBench(crossing, other)).toBe(false);
    expect(new Set(others.map(benchKey)).size).toBe(others.length);
  });

  it("ne se décrivent jamais avec les mêmes mots", () => {
    const benches = [crossing, { ...crossing, speeds: { kind: "limit" as const, passes: 24, slowest: 1, fastest: 100 } }, withPreset(crossing, "quick"), aim, { ...aim, seed: 2 }, { ...aim, target: "reyna" }, { ...aim, trackingSeconds: 4 }, situations];
    expect(new Set(benches.map((bench) => describeBench(bench, names))).size).toBe(benches.length);
  });

  it("dit ce qui les distingue, et rien d'autre", () => {
    expect(benchDifferences([crossing, { ...crossing, distances: [30, 20, 10, 5] }], names)).toEqual([]);
    expect(benchDifferences([crossing, { ...crossing, weapon: "vandal", distances: [5, 10] }], names)).toEqual([
      { label: "Distances", values: ["5, 10, 20 et 30\u00a0m", "5 et 10\u00a0m"] },
      { label: "Arme", values: ["Operator", "Vandal"] },
    ]);
  });
});

describe("ce qui change d'un résultat à l'autre", () => {
  it("ne compte pas deux mesures proches pour une différence", () => {
    const list = (amount: number) => [{ label: "Images du jeu", value: `${amount}`, amount }];
    expect(lineUp([list(410), list(402)])).toEqual([]);
    expect(lineUp([list(410), list(240)])).toHaveLength(1);
  });

  it("laisse de côté celui que la question ne concerne pas", () => {
    const bot = [{ label: "Anticiper", value: "oui" }];
    expect(lineUp([bot, null, bot])).toEqual([]);
    expect(lineUp([bot, null, [{ label: "Anticiper", value: "non" }]])).toEqual([{ label: "Anticiper", values: ["oui", null, "non"] }]);
  });
});

describe("les réglages prêts", () => {
  it("disent combien mesurer, et laissent ce qu'on mesure", () => {
    const own: Config<"crossing"> = { ...crossing, success: "seen", heights: ["head"], target: "reyna" };
    const quick = withPreset(own, "quick");
    expect(quick).toMatchObject({ success: "seen", heights: ["head"], target: "reyna" });
    expect(presetOf(quick)).toBe("quick");
    expect(presetOf(withPreset(quick, "full"))).toBe("full");
  });

  it("ne se reconnaissent plus dès qu'on y touche", () => {
    expect(presetOf({ ...situations, trials: 9 })).toBeNull();
  });
});

describe("ce qui gâcherait une épreuve est dit avant", () => {
  const { rules } = GAME.settings;

  it("rien à dire quand tout est permis", () => {
    expect(objections(crossing, rules, true)).toEqual([]);
    expect(objections(crossing, rules, false)).toEqual([]);
  });

  it("un bot qui ne peut pas tirer ne peut rien réussir, sauf si l'on ne juge que sa vue", () => {
    const silent = { ...rules, fire: false };
    expect(objections(crossing, silent, true)).toMatchObject([{ blocking: true, fix: { rules: { fire: true } } }]);
    expect(objections({ ...crossing, success: "seen" }, silent, true)).toEqual([]);
  });

  it("sans bot, personne ne signale la cible", () => {
    expect(objections({ ...crossing, success: "seen" }, rules, false)).toMatchObject([{ blocking: true }]);
  });

  it("connaître la vérité n'empêche pas de lancer, mais se dit", () => {
    expect(objections(aim, { ...rules, truth: true }, true)).toMatchObject([{ blocking: false, fix: { rules: { truth: false } } }]);
  });
});

it("un résultat partiel, ou d'un bot qui savait où étaient les cibles, n'entre pas au classement", () => {
  const { rules } = GAME.settings;
  expect(counts(run())).toBe(true);
  expect(counts(run({ interrupted: true }))).toBe(false);
  expect(counts(run({ rules: { ...rules, truth: true } }))).toBe(false);
  expect(counts(run({ rules: { ...rules, truth: true }, player: { kind: "human" } }))).toBe(true);
});
