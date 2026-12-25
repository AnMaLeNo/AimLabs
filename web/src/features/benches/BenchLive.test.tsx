import { act, screen } from "@testing-library/react";
import { expect, it } from "vitest";

import type { BenchSnapshot } from "../../api/types";
import { DEFAULTS } from "../../domain/bench";
import { BOT, fakeLive, GAME, LAB, serve, show } from "../../test/world";
import { BenchLive } from "./BenchLive";

const bench: BenchSnapshot = { bench: DEFAULTS.aim, player: "human", progress: 0, remainingSeconds: 60, step: { kind: "settling" }, done: 0, succeeded: 0 };

function open() {
  serve({ "GET /api/lab": LAB });
  const world = fakeLive();
  show(<BenchLive />, world.live);
  return world;
}

it("dit qui passe l'épreuve : un bot connecté n'est pas forcément celui qu'on mesure", () => {
  const { say } = open();
  act(() => say({ ...GAME, playing: true, bot: BOT, bench: { ...bench, player: "bot" } }));
  expect(screen.getByRole("heading", { level: 1 })).toHaveTextContent("ViséeTireur");
  act(() => say({ ...GAME, playing: true, bot: BOT, bench: { ...bench, player: "oracle" } }));
  expect(screen.getByRole("heading", { level: 1 })).toHaveTextContent("ViséeLe jeu (plafond)");
});

it("en pause, une épreuve qu'on passe à la souris attend la personne, qu'elle ait commencé ou non", () => {
  const { say } = open();
  act(() => say({ ...GAME, playing: false, bench }));
  expect(screen.getByText("En attente de toi")).toBeVisible();
  expect(screen.getByText(/l’épreuve commencera/)).toBeVisible();
  act(() => say({ ...GAME, playing: false, bench: { ...bench, done: 3, succeeded: 2 } }));
  expect(screen.getByText(/l’épreuve continuera/)).toBeVisible();
});

it("attend les vrais modèles avant de mesurer, et le dit", () => {
  const { say } = open();
  act(() => say({ ...GAME, playing: true, bot: BOT, bench: { ...bench, player: "bot", step: { kind: "loading" } } }));
  expect(screen.getByText("Chargement des modèles")).toBeVisible();
});
