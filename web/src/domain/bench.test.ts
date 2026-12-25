import { describe, expect, it } from "vitest";

import type { CrossingPass } from "../api/types";
import { GAME, LAB, run } from "../test/world";
import { benchDifferences, benchKey, type Config, counts, DEFAULTS, describeBench, headlineBound, headlineOf, limitOf, lineUp, namesFrom, presetOf, sameBench, withPreset } from "./bench";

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
    // Deux durées que l'écran arrondit pareil : les montrer côte à côte n'apprendrait rien.
    const think = (amount: number) => [{ label: "Réflexion", value: "0,0 ms", amount }];
    expect(lineUp([think(0.03), think(0.033)])).toEqual([]);
  });

  it("laisse de côté celui que la question ne concerne pas", () => {
    const bot = [{ label: "Anticiper", value: "oui" }];
    expect(lineUp([bot, null, bot])).toEqual([]);
    expect(lineUp([bot, null, [{ label: "Anticiper", value: "non" }]])).toEqual([{ label: "Anticiper", values: ["oui", null, "non"] }]);
  });
});

it("une limite trouvée au bout des vitesses essayées n'est qu'une borne", () => {
  if (crossing.speeds.kind !== "limit") throw new Error("l'épreuve cherche une limite");
  const { slowest, fastest } = crossing.speeds;
  const found = (...values: number[]) => ({
    bench: crossing,
    result: { kind: "crossing" as const, series: values.map((value) => ({ height: "chest" as const, distance: 10, limit: { value, low: value, high: value }, reach: 1.5, passes: [] })) },
  });
  expect(headlineBound(found(40, 60))).toBeNull();
  expect(headlineBound(found(40, fastest))).toBe("au moins");
  expect(headlineBound(found(slowest, 12))).toBe("au plus");
});

it("sans un seul passage réussi, il n'y a pas de vitesse limite : on compte les passages", () => {
  const pass = (success: boolean): CrossingPass => ({ speed: 3, rightwards: true, success, onTarget: [], seen: [], falseMarks: [], shots: [], firstMarkMs: null });
  const limit = { value: 0.7, low: 0.5, high: 2.9 };
  const played = (...passes: CrossingPass[]) => ({
    bench: crossing,
    result: { kind: "crossing" as const, series: [{ height: "chest" as const, distance: 5, limit, reach: 1.7, passes }] },
    headline: { value: 0.7, unit: "metresPerSecond" as const },
  });
  expect(headlineOf(played(pass(false), pass(false)))).toEqual({ name: "Passages réussis", value: "0 sur 2" });
  expect(headlineOf(played(pass(true), pass(false)))).toEqual({ name: "Vitesse limite", value: "0,7\u00a0m/s" });
  expect(limitOf({ limit, passes: [pass(false)] })).toBeNull();
  expect(limitOf({ limit, passes: [pass(true)] })).toBe(limit);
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

it("un résultat partiel, ou d'un bot qui savait où étaient les cibles, n'entre pas au classement", () => {
  const { rules } = GAME.settings;
  expect(counts(run())).toBe(true);
  expect(counts(run({ interrupted: true }))).toBe(false);
  expect(counts(run({ rules: { ...rules, truth: true } }))).toBe(false);
  expect(counts(run({ rules: { ...rules, truth: true }, player: { kind: "human" } }))).toBe(true);
});
