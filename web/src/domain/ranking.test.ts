import { expect, it } from "vitest";

import type { PlayerSummary } from "../api/types";
import { GAME, run } from "../test/world";
import { DEFAULTS } from "./bench";
import { rankRuns } from "./ranking";

const bot = (name: string, version = "1"): PlayerSummary => ({ kind: "bot", name, version, remote: false });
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
