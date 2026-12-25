import { describe, expect, it } from "vitest";

import type { PlayerSummary, RunSummary } from "../api/types";
import { GAME, run } from "../test/world";
import { DEFAULTS } from "./bench";
import { rankRuns, remarksOf, sameRate, unlike, whyStopped } from "./ranking";

const bot = (name: string, version = "1", changed: string[] = [], remote = false): PlayerSummary => ({ kind: "bot", name, version, changed, remote });
const speed = (value: number) => ({ value, unit: "metresPerSecond" as const });

it("ne classe ensemble que des épreuves identiques, la dernière passée en premier", () => {
  const groups = rankRuns([
    run({ id: "vieux", startedAt: 1 }),
    run({ id: "autre", startedAt: 2, bench: { ...DEFAULTS.crossing, distances: [5] } }),
    run({ id: "neuf", startedAt: 3, bench: { ...DEFAULTS.crossing, distances: [30, 20, 10, 5] } }),
  ]);
  expect(groups.map(({ count }) => count)).toEqual([2, 1]);
});

it("classe sur la médiane : un coup de chance ne fait pas monter", () => {
  const [group] = rankRuns([
    run({ id: "1", player: bot("Régulier"), headline: speed(40) }),
    run({ id: "2", player: bot("Chanceux"), headline: speed(60) }),
    run({ id: "3", player: bot("Chanceux"), headline: speed(20) }),
    run({ id: "4", player: bot("Chanceux"), headline: speed(25) }),
  ]);
  expect(group?.standings.map(({ player, median }) => [player.kind === "bot" && player.name, median])).toEqual([
    ["Régulier", 40],
    ["Chanceux", 25],
  ]);
  expect(group?.standings[1]?.best.id).toBe("2");
});

it("sépare les versions d'un bot, et met à part le plafond et ce qui ne compte pas", () => {
  const [group] = rankRuns([
    run({ id: "1", player: bot("Tireur", "1") }),
    run({ id: "2", player: bot("Tireur", "2") }),
    run({ id: "3", player: { kind: "oracle" } }),
    run({ id: "4", interrupted: { kind: "stopped" } }),
    run({ id: "5", rules: { ...GAME.settings.rules, truth: true } }),
  ]);
  expect(group?.standings).toHaveLength(2);
  expect(group?.ceiling?.runs.map(({ id }) => id)).toEqual(["3"]);
  expect(group?.aside.map(({ id }) => id)).toEqual(["4", "5"]);
});

describe("ne met ensemble que ce qui a été obtenu dans les mêmes conditions", () => {
  /** Ce que dit chaque ligne du classement, avec ses résultats. */
  const lines = (...runs: Partial<RunSummary>[]) =>
    rankRuns(runs.map((change, index) => run({ id: String(index), startedAt: index, player: bot("Tireur"), ...change })))[0]?.standings.map((standing) => [standing.traits.join(", "), standing.runs.map(({ id }) => id).join("")]);
  const { rules } = GAME.settings;

  it("deux résultats du même bot, réglé pareil sur la même machine, font une ligne qui n'a rien à préciser", () => {
    expect(lines({}, {})).toEqual([["", "10"]]);
  });

  it("un réglage changé sépare, et dit lequel ; ce qui n'est pas dit est d'origine", () => {
    expect(lines({ headline: speed(50), player: bot("Tireur", "1", ["Marge : 0,3"]) }, {}, { headline: speed(30), player: bot("Tireur", "1", ["Marge : 0,8", "Anticiper : non"]) })).toEqual([
      ["Marge\u00a0: 0,3", "0"],
      ["réglages d’origine", "1"],
      ["Marge\u00a0: 0,8, Anticiper\u00a0: non", "2"],
    ]);
  });

  it("ne répète pas un réglage que toutes les lignes de ce bot partagent, et compte ceux qui seraient trop longs à lire", () => {
    const fire = "Tirer : oui";
    expect(lines({ headline: speed(50), player: bot("Tireur", "1", [fire]) }, { player: bot("Tireur", "1", [fire, "Marge : 0,3"]) })).toEqual([
      ["", "0"],
      ["Marge\u00a0: 0,3", "1"],
    ]);
    expect(lines({ headline: speed(50) }, { player: bot("Tireur", "1", ["A : 1", "B : 2", "C : 3", "D : 4"]) })).toEqual([
      ["réglages d’origine", "0"],
      ["4 réglages changés", "1"],
    ]);
    // Un autre bot n'a pas les mêmes réglages : les siens ne disent rien de celui-ci.
    expect(lines({ headline: speed(50), player: bot("Tireur", "1", [fire]) }, { player: bot("Viseur") })).toEqual([
      ["", "0"],
      ["", "1"],
    ]);
  });

  it("une autre machine, une image réduite, un autre écran ou une autre carte aussi ; seule la ligne à part le dit", () => {
    const apart = (change: Partial<RunSummary>, trait: string) => expect(lines({ headline: speed(50), ...change }, {})).toEqual([[trait, "0"], ["", "1"]]);
    apart({ player: bot("Tireur", "1", [], true) }, "autre machine");
    apart({ rules: { ...rules, vision: "low" } }, "image à 360 lignes");
    apart({ view: [2560, 1440] }, "2560 × 1440");
    // Une autre carte, c'est une autre machine : son écran et sa cadence vont avec.
    apart({ gpu: "Apple M5", view: [2560, 1664], fps: 231 }, "sur Apple M5");
  });

  it("une cadence un peu différente ne sépare pas, une tout autre si", () => {
    expect(lines({ fps: 412 }, { fps: 398 })).toEqual([["", "10"]]);
    expect(lines({ headline: speed(50), fps: 402 }, { fps: 58 })).toEqual([
      ["", "0"],
      ["58\u00a0i/s", "1"],
    ]);
  });

  it("le plafond ne dépend ni de la machine ni de la cadence", () => {
    const [group] = rankRuns([run({ id: "1", player: { kind: "oracle" } }), run({ id: "2", player: { kind: "oracle" }, gpu: "Apple M5", fps: 60 })]);
    expect(group?.ceiling?.runs).toHaveLength(2);
    expect(group?.standings).toEqual([]);
  });
});

it("deux cadences se valent quand un bot n'y perd pas plus d'une demi-milliseconde, ou d'un dixième", () => {
  expect(sameRate(400, 450)).toBe(true);
  expect(sameRate(2000, 1000)).toBe(true);
  expect(sameRate(400, 300)).toBe(false);
  expect(sameRate(60, 58)).toBe(true);
  expect(sameRate(60, 50)).toBe(false);
});

it("dit pourquoi une épreuve n'est pas allée au bout", () => {
  expect(whyStopped({ kind: "botLeft", name: "Tireur" })).toBe("L’épreuve s’est arrêtée avant la fin : «\u00a0Tireur\u00a0» s’est déconnecté.");
  expect(whyStopped({ kind: "gameFailed", why: "La carte graphique ne répond plus." })).toBe("L’épreuve s’est arrêtée : le jeu n’a pas pu continuer. La carte graphique ne répond plus.");
  expect(remarksOf(run({ interrupted: { kind: "botLeft", name: "Tireur" } }))).toEqual(["partiel, bot parti"]);
});

it("dans une liste, dit d'un bot le réglage changé, ou combien", () => {
  const remarks = (...changed: string[]) => remarksOf(run({ player: bot("Tireur", "1", changed) }));
  expect(remarks()).toEqual([]);
  expect(remarks("Marge : 0,3")).toEqual(["Marge\u00a0: 0,3"]);
  expect(remarks("Marge : 0,3", "Anticiper : non")).toEqual(["2 réglages changés"]);
});

it("entre deux résultats, dit en deux mots ce qui n'était pas pareil", () => {
  const own = run({ player: bot("Tireur", "1") });
  const other = (change: Partial<RunSummary>) => unlike(run({ player: bot("Tireur", "1"), ...change }), own);
  expect(other({ fps: 412 })).toEqual([]);
  expect(other({ player: bot("Tireur", "1", ["Marge : 0,3"], true) })).toEqual(["autres réglages", "autre machine"]);
  expect(other({ gpu: "NVIDIA GeForce RTX 4090", fps: 900 })).toEqual(["sur RTX 4090"]);
  expect(other({ view: [2560, 1440], fps: 240 })).toEqual(["2560 × 1440", "240\u00a0i/s"]);
  // D'un autre bot, ou d'une autre version, les réglages ne se comparent pas.
  expect(other({ player: bot("Viseur", "1", ["Douceur : 0,5"]) })).toEqual([]);
});
