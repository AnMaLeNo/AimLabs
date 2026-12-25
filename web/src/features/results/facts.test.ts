import { expect, it } from "vitest";

import type { Run, RunConditions, RunPlayer } from "../../api/types";
import { DEFAULTS } from "../../domain/bench";
import { BOT, GAME } from "../../test/world";
import { decisionFields, paramFields } from "./facts";

function played(player: RunPlayer, conditions: Partial<RunConditions> = {}): Run {
  return {
    id: "a",
    startedAt: 0,
    seconds: 60,
    player,
    conditions: { gameVersion: "0.1.0", rules: GAME.settings.rules, view: [1920, 1080], gpu: "", fps: 400, region: null, image: null, latency: null, ...conditions },
    bench: DEFAULTS.aim,
    result: { kind: "aim", acquisitions: [], tracking: [] },
    headline: { value: 0, unit: "share" },
    interrupted: false,
  };
}

const bot: RunPlayer = { kind: "bot", name: "Tireur", version: "0.3.0", params: BOT.params, values: { anticipate: false, confidence: 0.75 }, remote: false };
const said = (run: Run, label: string) => decisionFields(run)?.find((field) => field.label === label)?.value;

it("les paramètres d'un résultat gardent le nom que le bot leur donnait", () => {
  expect(paramFields(played(bot))).toEqual([
    { label: "Anticiper", value: "non" },
    { label: "Confiance minimale", value: "0,75" },
  ]);
  expect(paramFields(played({ kind: "human" }))).toBeNull();
});

it("dit ce que le bot regardait, et si son image était réduite, par lui ou par la règle", () => {
  const square = (side: number): [number, number] => [side, side];
  expect(said(played(bot, { region: square(384), image: square(384) }), "Il regardait")).toBe("384 × 384\u00a0px, ± 15,3°");
  expect(said(played(bot, { region: square(384), image: square(384) }), "Son image")).toBe("intacte");
  expect(said(played(bot, { region: square(640), image: square(320) }), "Son image")).toBe("réduite à 320 × 320\u00a0px");
  const rules = { ...GAME.settings.rules, vision: "low" as const };
  expect(said(played(bot, { region: square(384), image: square(128), rules }), "Son image")).toBe("réduite à 128 × 128\u00a0px par la règle");
  expect(decisionFields(played({ kind: "oracle" }))).toBeNull();
});
