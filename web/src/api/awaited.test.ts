import { expect, it } from "vitest";

import { DEFAULTS } from "../domain/bench";
import { BOT, GAME } from "../test/world";
import { playerIn } from "./awaited";
import type { BenchConfig, BenchStep, GameSnapshot } from "./types";

it("déduit de l'état du jeu qui passe l'épreuve, et se tait quand rien ne le dit", () => {
  const during = (bench: BenchConfig, step: BenchStep["kind"], change: Partial<GameSnapshot> = {}) =>
    playerIn({ ...GAME, playing: true, bench: { bench, progress: 0, remainingSeconds: null, step: { kind: step } as BenchStep, done: 0, succeeded: 0 }, ...change });
  const { crossing, aim } = DEFAULTS;
  expect(playerIn(GAME)).toBeNull();
  expect(during(crossing, "waitingForBot")).toBe("bot");
  expect(during(aim, "settling", { bot: BOT })).toBe("bot");
  // Pendant l'épreuve d'un autre, le jeu désarme le bot connecté.
  expect(during(crossing, "settling", { bot: { ...BOT, armed: false } })).toBe("oracle");
  expect(during(aim, "settling", { playing: false })).toBe("human");
  expect(during(aim, "settling")).toBeNull();
});
